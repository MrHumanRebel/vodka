//! Counts of input's way through the layer, two debug lines per report
//! (`larp_gpu::on_every_report`): the title's reading calls per
//! device and frame, what the gamepad readings it got were (age, how far
//! behind the newest), the poll thread's interval and its host calls, the
//! title's rumble calls, and the time from a change of pad state, as the
//! poll thread reads it, to the title's first read of it and to the
//! presents after.
//!
//! The title reads each pad device's
//! current reading once per input update and walks no pad history, so a
//! pad reading's age is the time since the pad last changed: it measures
//! staleness only while the pad moves. The time since the poll thread last
//! finished (`since poll`) is how old the host state behind any current
//! reading is.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::Duration;

use super::{DEVICES, PADS, PadState, now};

/// Samples kept per measure and report (the rest are only counted).
const CAP: usize = 1 << 14;
/// Changes followed to their pickup and presents, per device not yet read
/// by the title (a device the title does not read must not push out
/// another's).
const UNREAD: usize = 128;
/// States kept per host slot for matching another slot's (`trails`).
const KEPT: usize = 128;
/// How far back another slot's state is matched (microseconds).
const TRAIL_WINDOW_US: u64 = 10_000_000;
/// Pad devices of the title's: the one (`super::PAD`).
const PAD_DEVICES: usize = 1;

/// Values (microseconds or counts) since the last report.
#[derive(Default)]
struct Samples {
    values: Vec<u32>,
    count: u64,
    worst: u64,
}

impl Samples {
    fn add(&mut self, value: u64) {
        self.count += 1;
        self.worst = self.worst.max(value);
        if self.values.len() < CAP {
            self.values.push(value.min(u64::from(u32::MAX)) as u32);
        }
    }

    fn add_duration(&mut self, d: Duration) {
        self.add(d.as_micros() as u64);
    }

    /// Count, median and worst, and empties it.
    fn take(&mut self) -> (u64, u64, u64) {
        let mut values = std::mem::take(&mut self.values);
        let median = if values.is_empty() {
            0
        } else {
            let mid = values.len() / 2;
            *values.select_nth_unstable(mid).1 as u64
        };
        let out = (self.count, median, self.worst);
        self.count = 0;
        self.worst = 0;
        out
    }

    /// "median/worst ms" of microsecond samples, or "-" with none.
    fn ms(&mut self) -> String {
        match self.take() {
            (0, ..) => "-".into(),
            (_, median, worst) => format!("{:.1}/{:.1}", median as f64 / 1e3, worst as f64 / 1e3),
        }
    }

    /// "median/worst" of plain counts, or "-" with none.
    fn plain(&mut self) -> String {
        match self.take() {
            (0, ..) => "-".into(),
            (_, median, worst) => format!("{median}/{worst}"),
        }
    }
}

/// The reading functions the title may call, by the table's order.
#[derive(Clone, Copy)]
pub(super) enum Call {
    Current = 0,
    Next = 1,
    Previous = 2,
    Temporal = 3,
}
const CALLS: usize = 4;
const CALL_NAMES: [&str; CALLS] = ["current", "next", "previous", "temporal"];

/// One device's calls (slot `DEVICES`: calls naming no device).
#[derive(Default, Clone, Copy)]
struct Calls {
    total: [u64; CALLS],
    /// The frame the counts below are for.
    frame: u64,
    in_frame: [u32; CALLS],
    /// The most in one frame.
    most: [u32; CALLS],
    /// Answers other than a reading: not found, reference too old.
    not_found: u64,
    too_old: u64,
}

impl Calls {
    fn count(&mut self, call: Call, frame: u64) {
        if frame != self.frame {
            self.frame = frame;
            self.in_frame = [0; CALLS];
        }
        let i = call as usize;
        self.total[i] += 1;
        self.in_frame[i] += 1;
        self.most[i] = self.most[i].max(self.in_frame[i]);
    }
}

/// A change of a pad's state the poll thread read, followed to the title's
/// first read of it (or of a newer one) and to the presents after.
struct Change {
    device: usize,
    sequence: u64,
    at: u64,
    frame: u64,
    /// Presents since the change.
    presents: u32,
    /// When the title first read it (or a newer reading): time, frame, and
    /// the presents since.
    picked: Option<(u64, u64, u32)>,
}

#[derive(Default)]
struct Stats {
    calls: [Calls; DEVICES + 1],
    timestamps: u64,
    /// Gamepad readings handed out: now minus their timestamp, and how many
    /// readings the device has had since.
    age: Samples,
    behind: Samples,
    /// At each current gamepad reading handed out: time since the poll
    /// thread last finished.
    since_poll: Samples,
    threads: Vec<ThreadId>,
    /// The poll thread: start to start; its wait for the host lock; the
    /// keyboard's query; XInputGetState on a connected slot, and on an
    /// empty one.
    interval: Samples,
    poll_wait: Samples,
    keys: Samples,
    get_state: Samples,
    get_state_empty: Samples,
    /// Rumble: XInputSetState, and the title's wait for the host lock.
    set_state: Samples,
    rumble_wait: Samples,
    rumbles: u64,
    /// Changes: to the title's first read (time, frames begun), to the next
    /// present (time, frames begun), from the first read to the first and
    /// second present after it.
    followed: VecDeque<Change>,
    to_pickup: Samples,
    to_pickup_frames: Samples,
    to_present: Samples,
    to_present_frames: Samples,
    pickup_to_first: Samples,
    pickup_to_second: Samples,
    /// Pad readings made per pad device, and those no longer followed
    /// because `UNREAD` newer ones of the device were not read yet.
    made: [u64; PAD_DEVICES],
    dropped: [u64; PAD_DEVICES],
    /// Per host slot: its state at the last poll; its recent active states
    /// (a button held or a stick or trigger past a quarter) and when; and
    /// for each ordered pair of slots, how long after one had a state the
    /// other reached the same: one controller the host lists twice, one
    /// copy late. Joined into the title's pad, the late copy holds a
    /// button or a stick that much longer.
    last: [Option<PadState>; PADS],
    recent: [VecDeque<(PadState, u64)>; PADS],
    trails: [[Samples; PADS]; PADS],
    last_poll_start: u64,
    last_frame: u64,
}

static STATS: LazyLock<Mutex<Stats>> = LazyLock::new(Mutex::default);
/// When the poll thread last finished reading the host, by `now`.
static POLLED: AtomicU64 = AtomicU64::new(0);

fn stats() -> MutexGuard<'static, Stats> {
    STATS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn frame() -> u64 {
    larp_gpu::frame::current()
}

/// Whether debug logging is enabled, so input statistics will ever be reported.
#[inline]
fn collecting() -> bool {
    tracing::enabled!(tracing::Level::DEBUG)
}

/// A reading call of the title's on `device` (`None`: none named).
pub(super) fn call(call: Call, device: Option<usize>) {
    if !collecting() {
        return;
    }
    let frame = frame();
    stats().calls[device.unwrap_or(DEVICES).min(DEVICES)].count(call, frame);
}

/// What a reading call answered instead of a reading.
pub(super) fn failed(device: Option<usize>, too_old: bool) {
    if !collecting() {
        return;
    }
    let mut s = stats();
    let c = &mut s.calls[device.unwrap_or(DEVICES).min(DEVICES)];
    if too_old {
        c.too_old += 1;
    } else {
        c.not_found += 1;
    }
}

pub(super) fn timestamp() {
    if !collecting() {
        return;
    }
    stats().timestamps += 1;
}

/// A gamepad reading handed out: its device, sequence and timestamp, the
/// device's newest sequence, and whether it was the current reading.
pub(super) fn pad_reading(device: usize, sequence: u64, timestamp: u64, newest: u64, current: bool) {
    if !collecting() {
        return;
    }
    let at = now();
    let frame = frame();
    let me = std::thread::current().id();
    let mut s = stats();
    s.age.add(at.saturating_sub(timestamp));
    s.behind.add(newest.saturating_sub(sequence));
    if !current {
        return;
    }
    s.since_poll.add(at.saturating_sub(POLLED.load(Ordering::Relaxed)));
    if s.threads.len() < 16 && !s.threads.contains(&me) {
        s.threads.push(me);
    }
    let s = &mut *s;
    for c in s.followed.iter_mut() {
        if c.device == device && c.sequence <= sequence && c.picked.is_none() {
            c.picked = Some((at, frame, 0));
            s.to_pickup.add(at.saturating_sub(c.at));
            s.to_pickup_frames.add(frame.saturating_sub(c.frame));
        }
    }
}

/// The poll thread begins a poll.
pub(super) fn poll_begins() {
    if !collecting() {
        return;
    }
    let at = now();
    let mut s = stats();
    if s.last_poll_start != 0 {
        let interval = at.saturating_sub(s.last_poll_start);
        s.interval.add(interval);
    }
    s.last_poll_start = at;
}

/// The poll thread waited `wait` for the host lock and the keyboard's query
/// took `keys`.
pub(super) fn poll_host(wait: Duration, keys: Duration) {
    if !collecting() {
        return;
    }
    let mut s = stats();
    s.poll_wait.add_duration(wait);
    s.keys.add_duration(keys);
}

/// The poll thread has read the host and recorded what changed.
pub(super) fn polled() {
    if !collecting() {
        return;
    }
    POLLED.store(now(), Ordering::Relaxed);
}

/// One XInputGetState: how long, and whether the slot had a pad.
pub(super) fn get_state(took: Duration, connected: bool) {
    if !collecting() {
        return;
    }
    let mut s = stats();
    if connected {
        s.get_state.add_duration(took);
    } else {
        s.get_state_empty.add_duration(took);
    }
}

/// One XInputSetState.
pub(super) fn set_state(took: Duration) {
    if !collecting() {
        return;
    }
    stats().set_state.add_duration(took);
}

/// The title's rumble call took `wait` (it leaves the levels for the rumble thread).
pub(super) fn rumble(wait: Duration) {
    if !collecting() {
        return;
    }
    let mut s = stats();
    s.rumbles += 1;
    s.rumble_wait.add_duration(wait);
}

/// A state worth matching across devices: not at rest.
fn active(p: &PadState) -> bool {
    p.buttons != 0
        || [p.left_trigger, p.right_trigger, p.left_x, p.left_y, p.right_x, p.right_y]
            .iter()
            .any(|v| v.abs() > 0.25)
}

/// The same state, to a few hundredths on each axis.
fn same(a: &PadState, b: &PadState) -> bool {
    let axes = |p: &PadState| [p.left_trigger, p.right_trigger, p.left_x, p.left_y, p.right_x, p.right_y];
    a.buttons == b.buttons && axes(a).iter().zip(axes(b)).all(|(x, y)| (x - y).abs() < 0.03)
}

/// The poll thread read the host's pads: a slot's state that changed and
/// is active is matched against the other slots' recent ones (`trails`).
pub(super) fn host_pads(pads: &[Option<PadState>; PADS], at: u64) {
    if !collecting() {
        return;
    }
    let mut s = stats();
    let s = &mut *s;
    for (slot, pad) in pads.iter().enumerate() {
        if s.last[slot] == *pad {
            continue;
        }
        s.last[slot] = *pad;
        let Some(state) = pad.as_ref().filter(|p| active(p)) else {
            continue;
        };
        for other in (0..PADS).filter(|&o| o != slot) {
            let found = s.recent[other]
                .iter()
                .rev()
                .take_while(|(_, then)| at.saturating_sub(*then) <= TRAIL_WINDOW_US)
                .find(|(p, _)| same(p, state));
            if let Some((_, then)) = found {
                s.trails[slot][other].add(at.saturating_sub(*then));
            }
        }
        let recent = &mut s.recent[slot];
        if recent.len() == KEPT {
            recent.pop_front();
        }
        recent.push_back((*state, at));
    }
}

/// The poll thread made a gamepad reading: the pad's state changed.
pub(super) fn changed(device: usize, sequence: u64, at: u64) {
    if !collecting() {
        return;
    }
    if device >= PAD_DEVICES {
        return;
    }
    let frame = frame();
    let mut s = stats();
    s.made[device] += 1;
    let mut unread = s.followed.iter().filter(|c| c.device == device && c.picked.is_none());
    if unread.clone().count() >= UNREAD
        && let Some(oldest) = unread.next().map(|c| c.sequence)
    {
        s.followed.retain(|c| !(c.device == device && c.sequence == oldest));
        s.dropped[device] += 1;
    }
    s.followed.push_back(Change {
        device,
        sequence,
        at,
        frame,
        presents: 0,
        picked: None,
    });
}

/// After each present (`larp_gpu::queue::on_present`).
pub(super) fn presented() {
    if !collecting() {
        return;
    }
    let at = now();
    let frame = frame();
    let mut s = stats();
    let s = &mut *s;
    for c in s.followed.iter_mut() {
        c.presents += 1;
        if c.presents == 1 {
            s.to_present.add(at.saturating_sub(c.at));
            s.to_present_frames.add(frame.saturating_sub(c.frame));
        }
        if let Some((picked, _, n)) = &mut c.picked {
            *n += 1;
            match *n {
                1 => s.pickup_to_first.add(at.saturating_sub(*picked)),
                2 => s.pickup_to_second.add(at.saturating_sub(*picked)),
                _ => {}
            }
        }
    }
    // Done with: read, and its second present after.
    s.followed
        .retain(|c| !matches!(c.picked, Some((_, _, n)) if n >= 2));
}

/// The report's line (`larp_gpu::on_every_report`).
pub(super) fn report() {
    if !collecting() {
        return;
    }
    let packets: Vec<u64> =
        super::HOST_PACKETS.iter().map(|n| n.swap(0, std::sync::atomic::Ordering::Relaxed)).collect();
    let steps: Vec<u64> =
        super::HOST_PACKET_STEPS.iter().map(|n| n.swap(0, std::sync::atomic::Ordering::Relaxed)).collect();
    tracing::debug!(
        "host pads since the last line: packet number changes per slot {packets:?}, its rise per slot {steps:?} \
         (a rise above the changes: several changes of the host's state between two polls); a host pad used since \
         the start: {}",
        super::HOST_PAD_USED.load(std::sync::atomic::Ordering::Relaxed),
    );
    let frame = frame();
    let mut s = stats();
    let s = &mut *s;
    let frames = frame.saturating_sub(s.last_frame).max(1);
    s.last_frame = frame;
    let mut devices = String::new();
    for (i, c) in s.calls.iter_mut().enumerate() {
        if c.total.iter().all(|&n| n == 0) && c.not_found == 0 && c.too_old == 0 {
            continue;
        }
        let name = if i == DEVICES {
            "none named".to_string()
        } else {
            format!("device {i}")
        };
        let per: Vec<String> = (0..CALLS)
            .filter(|&k| c.total[k] != 0)
            .map(|k| {
                format!(
                    "{} {:.2}/frame (most {})",
                    CALL_NAMES[k],
                    c.total[k] as f64 / frames as f64,
                    c.most[k]
                )
            })
            .collect();
        devices.push_str(&format!(
            "; {name}: {}, not found {}, reference too old {}",
            per.join(", "),
            c.not_found,
            c.too_old
        ));
        let frame = c.frame;
        *c = Calls {
            frame,
            ..Calls::default()
        };
    }
    let threads = std::mem::take(&mut s.threads).len();
    let mut made = Vec::new();
    for i in 0..PAD_DEVICES {
        let (n, dropped) = (std::mem::take(&mut s.made[i]), std::mem::take(&mut s.dropped[i]));
        if n != 0 || dropped != 0 {
            let unread = s.followed.iter().filter(|c| c.device == i && c.picked.is_none()).count();
            made.push(format!(
                "device {i} {n} ({unread} not read by the title yet, {dropped} no longer followed)"
            ));
        }
    }
    let mut trails = Vec::new();
    for (late, row) in s.trails.iter_mut().enumerate() {
        for (early, t) in row.iter_mut().enumerate() {
            let n = t.count;
            if n != 0 {
                trails.push(format!("host slot {late} after host slot {early} {} ms ({n})", t.ms()));
            }
        }
    }
    let empty_calls = s.get_state_empty.count;
    tracing::debug!(
        "input over {frames} frames: reading calls{devices}{}; GetCurrentTimestamp {}; gamepad readings \
         handed out: age {} ms, readings behind the newest {}, since the poll thread last read the host {} ms \
         (median/worst; current readings from {threads} threads); poll thread: interval {} ms, its wait for \
         the host lock {} ms, keyboard query {} ms, XInputGetState {} ms on a pad, {} on an empty slot on a thread of its own ({} calls); \
         rumble: {:.2} calls/frame, XInputSetState {} ms on the rumble thread, the call itself {} ms; pad changes by device: \
         {}; the same active state reached by another host slot later: {}; from a change: to the title's first read {} ms ({} frames \
         begun), to the next present {} ms ({} frames begun), the first read to the first present after it {} ms, \
         to the second {} ms",
        if devices.is_empty() { ": none" } else { "" },
        std::mem::take(&mut s.timestamps),
        s.age.ms(),
        s.behind.plain(),
        s.since_poll.ms(),
        s.interval.ms(),
        s.poll_wait.ms(),
        s.keys.ms(),
        s.get_state.ms(),
        s.get_state_empty.ms(),
        empty_calls,
        std::mem::take(&mut s.rumbles) as f64 / frames as f64,
        s.set_state.ms(),
        s.rumble_wait.ms(),
        if made.is_empty() { "none".into() } else { made.join(", ") },
        if trails.is_empty() { "none".into() } else { trails.join(", ") },
        s.to_pickup.ms(),
        s.to_pickup_frames.plain(),
        s.to_present.ms(),
        s.to_present_frames.plain(),
        s.pickup_to_first.ms(),
        s.pickup_to_second.ms(),
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tracing::span::{Attributes, Id, Record};

    use super::*;

    struct Lines(Arc<Mutex<Vec<String>>>, tracing::Level);

    impl tracing::Subscriber for Lines {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= self.1
        }

        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }

        fn record(&self, _: &Id, _: &Record<'_>) {}

        fn record_follows_from(&self, _: &Id, _: &Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            struct Text(String);
            impl tracing::field::Visit for Text {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut text = Text(String::new());
            event.record(&mut text);
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(text.0);
        }

        fn enter(&self, _: &Id) {}

        fn exit(&self, _: &Id) {}
    }

    fn serial() -> MutexGuard<'static, ()> {
        static SERIAL: Mutex<()> = Mutex::new(());
        SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[derive(Debug, PartialEq)]
    struct Snapshot {
        calls: [([u64; CALLS], u64, [u32; CALLS], [u32; CALLS], u64, u64); DEVICES + 1],
        timestamps: u64,
        age: u64,
        behind: u64,
        since_poll: u64,
        threads: usize,
        interval: u64,
        poll_wait: u64,
        keys: u64,
        get_state: u64,
        get_state_empty: u64,
        set_state: u64,
        rumble_wait: u64,
        rumbles: u64,
        followed: usize,
        to_pickup: u64,
        to_pickup_frames: u64,
        to_present: u64,
        to_present_frames: u64,
        pickup_to_first: u64,
        pickup_to_second: u64,
        made: [u64; PAD_DEVICES],
        dropped: [u64; PAD_DEVICES],
        recent: [usize; PAD_DEVICES],
        trails: [[u64; PAD_DEVICES]; PAD_DEVICES],
        last_poll_start: u64,
        last_frame: u64,
        polled: u64,
        host_packets: [u64; PADS],
        host_packet_steps: [u64; PADS],
    }

    impl Snapshot {
        fn capture() -> Self {
            let s = stats();
            Self {
                calls: std::array::from_fn(|i| {
                    let c = s.calls[i];
                    (c.total, c.frame, c.in_frame, c.most, c.not_found, c.too_old)
                }),
                timestamps: s.timestamps,
                age: s.age.count,
                behind: s.behind.count,
                since_poll: s.since_poll.count,
                threads: s.threads.len(),
                interval: s.interval.count,
                poll_wait: s.poll_wait.count,
                keys: s.keys.count,
                get_state: s.get_state.count,
                get_state_empty: s.get_state_empty.count,
                set_state: s.set_state.count,
                rumble_wait: s.rumble_wait.count,
                rumbles: s.rumbles,
                followed: s.followed.len(),
                to_pickup: s.to_pickup.count,
                to_pickup_frames: s.to_pickup_frames.count,
                to_present: s.to_present.count,
                to_present_frames: s.to_present_frames.count,
                pickup_to_first: s.pickup_to_first.count,
                pickup_to_second: s.pickup_to_second.count,
                made: s.made,
                dropped: s.dropped,
                recent: std::array::from_fn(|i| s.recent[i].len()),
                trails: std::array::from_fn(|i| std::array::from_fn(|j| s.trails[i][j].count)),
                last_poll_start: s.last_poll_start,
                last_frame: s.last_frame,
                polled: POLLED.load(Ordering::Relaxed),
                host_packets: std::array::from_fn(|i| {
                    super::super::HOST_PACKETS[i].load(Ordering::Relaxed)
                }),
                host_packet_steps: std::array::from_fn(|i| {
                    super::super::HOST_PACKET_STEPS[i].load(Ordering::Relaxed)
                }),
            }
        }
    }

    #[test]
    fn info_level_skips_stats_collection_and_report_without_panicking() {
        let _serial = serial();
        let before = Snapshot::capture();
        let lines = Arc::new(Mutex::new(Vec::new()));

        tracing::subscriber::with_default(Lines(lines.clone(), tracing::Level::INFO), || {
            assert!(!collecting());
            poll_begins();
            poll_begins();
            poll_host(Duration::from_millis(1), Duration::from_millis(2));
            polled();
            get_state(Duration::from_millis(3), true);
            get_state(Duration::from_millis(4), false);
            set_state(Duration::from_millis(5));
            rumble(Duration::from_millis(6));
            call(Call::Current, Some(0));
            failed(Some(0), false);
            failed(Some(0), true);
            timestamp();
            changed(0, 900, 100);
            pad_reading(0, 900, 50, 900, true);
            presented();
            report();
        });

        assert!(lines.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
        assert_eq!(Snapshot::capture(), before);
    }

    #[test]
    fn debug_level_collects_stats_and_emits_report_lines() {
        let _serial = serial();
        let lines = Arc::new(Mutex::new(Vec::new()));

        tracing::subscriber::with_default(Lines(lines.clone(), tracing::Level::DEBUG), || {
            assert!(collecting());
            poll_begins();
            poll_begins();
            poll_host(Duration::from_millis(1), Duration::from_millis(2));
            polled();
            get_state(Duration::from_millis(3), true);
            get_state(Duration::from_millis(4), false);
            set_state(Duration::from_millis(5));
            rumble(Duration::from_millis(6));
            call(Call::Current, Some(0));
            failed(Some(0), false);
            timestamp();
            let change_at = now().saturating_sub(1_000);
            changed(0, 1, change_at);
            pad_reading(0, 1, change_at, 1, true);
            presented();
            presented();
            report();
        });

        let lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(lines.len(), 2, "{lines:#?}");
        assert!(
            lines[0].starts_with("host pads since the last line: "),
            "{}",
            lines[0]
        );
        assert!(lines[1].starts_with("input over "), "{}", lines[1]);
        assert!(
            lines[1].contains("device 0: current 1.00/frame (most 1), not found 1, reference too old 0"),
            "{}",
            lines[1]
        );
        assert!(lines[1].contains("GetCurrentTimestamp 1;"), "{}", lines[1]);
        assert!(
            lines[1].contains("pad changes by device: device 0 1 (0 not read by the title yet, 0 no longer followed);"),
            "{}",
            lines[1]
        );
        assert!(
            lines[1].contains("from a change: to the title's first read "),
            "{}",
            lines[1]
        );
    }
}
