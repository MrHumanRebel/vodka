//! The submit path's zones in the profiler (builds that are its client,
//! `larp_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use larp_tracy::Zone;

/// A place or stage that has a zone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// A list's `fold_barriers`.
    Fold,
    /// A list's `flush_prelude`.
    FlushPrelude,
    /// The rest of a list's turn after its prelude went.
    ListTail,
    /// `copyback::behind`.
    Copyback,
    /// The lists' uses of buffer objects under open write locks.
    OpenUses,
    /// `heap_send`.
    HeapSend,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
    /// With `LARP_CARD_TIMES`: the place or stage this thread is in, since when.
    static TIMED: Cell<Option<(Place, Instant)>> = const { Cell::new(None) };
}

/// How many [`Place`]s there are.
const PLACES: usize = Place::FrameWait as usize + 1;
/// With `LARP_CARD_TIMES`: per place, microseconds in it and times entered,
/// all threads added up, since the last [`report`].
static IN_PLACE: [[AtomicU64; 2]; PLACES] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; PLACES];

/// The time in this thread's place so far, added to its sum; the place it was.
fn time_out(now: Instant) -> Option<Place> {
    let (place, since) = TIMED.take()?;
    let [us, n] = &IN_PLACE[place as usize];
    us.fetch_add(now.duration_since(since).as_micros() as u64, Relaxed);
    n.fetch_add(1, Relaxed);
    Some(place)
}

/// The places' and stages' time per frame, heaviest first (`LARP_CARD_TIMES`):
/// where the title's `ExecuteCommandLists` and present spend it in the layer.
pub(crate) fn report(frames: f64) {
    let mut parts: Vec<(u64, u64, &str)> = IN_PLACE
        .iter()
        .enumerate()
        .map(|(i, [us, n])| (us.swap(0, Relaxed), n.swap(0, Relaxed), NAMES[i]))
        .filter(|&(us, ..)| us > 0)
        .collect();
    if parts.is_empty() {
        return;
    }
    parts.sort_by_key(|&(us, ..)| std::cmp::Reverse(us));
    let said: Vec<String> =
        parts.iter().map(|&(us, n, name)| format!("{name} {:.3} ({:.1})", us as f64 / 1e3 / frames, n as f64 / frames)).collect();
    tracing::info!(
        "the layer's submit path by stage (LARP_CARD_TIMES), per frame over {frames:.0} frames, all threads: ms (times a          frame): {}",
        said.join("; ")
    );
}

/// [`Place`]s' names, in their order.
const NAMES: [&str; PLACES] = [
    "submission lock",
    "plan_card_order",
    "late_blocked",
    "sweep",
    "make_waiting",
    "write-watch asking",
    "steps (copies, refreshes, fills)",
    "preludes",
    "flushes",
    "fold_barriers",
    "flush_prelude",
    "list tail",
    "copyback",
    "open uses",
    "heap_send",
    "snapshots",
    "pieces_send",
    "texture_send",
    "small_send",
    "card_before",
    "execute and signal",
    "after the send",
    "waited-for submission",
    "title ExecuteCommandLists (rest)",
    "execute_late join",
    "execute_late wait under 256 lists",
    "land: lists reset",
    "release_held",
    "title present (rest)",
    "title queue Signal",
    "title queue Wait",
    "frame event wait",
];

fn of(place: Place) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Fold => at!("submit: fold_barriers"),
        Place::FlushPrelude => at!("submit: flush_prelude"),
        Place::ListTail => at!("submit: list tail"),
        Place::Copyback => at!("submit: copyback"),
        Place::OpenUses => at!("submit: open uses"),
        Place::HeapSend => at!("submit: heap_send"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    /// With `LARP_CARD_TIMES`: timed, and the place it interrupted.
    timed: Option<Option<Place>>,
}

/// With `LARP_CARD_TIMES`: `place` timed from now, the one it interrupts
/// paused.
fn time_in(place: Place) -> Option<Option<Place>> {
    if !crate::cardzones::times() {
        return None;
    }
    let now = Instant::now();
    let outer = time_out(now);
    TIMED.set(Some((place, now)));
    Some(outer)
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    let timed = time_in(place);
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None, timed };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, timed }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    let timed = time_in(Place::Lock);
    if !larp_tracy::ON {
        return Opened { zone: None, outer: None, timed };
    }
    let zone = larp_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, timed }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Some(outer) = self.timed.take() {
            let now = Instant::now();
            time_out(now);
            TIMED.set(outer.map(|place| (place, now)));
        }
        if !larp_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    if crate::cardzones::times() && TIMED.get().is_some() {
        let now = Instant::now();
        time_out(now);
        TIMED.set(Some((place, now)));
    }
    if !larp_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}
