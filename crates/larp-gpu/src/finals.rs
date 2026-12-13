//! Final ranges of title memory: bytes the title said, through one of its
//! own calls, it will not write until a later call of its own says
//! otherwise. Host copies take them once per generation and then neither
//! ask the write watch or the guards about them nor copy them again.
//!
//! Each class of final range has its own title events (the front end's
//! detours) and its own counts; the mechanism is this one:
//!
//! - [`Class::Streamed`] (`crate::streamed`): a streamed resource's
//!   physical chunks, from their placement to their release.
//! - [`Class::WcHeap`] (`crate::wcheap`): a buffer of the title's
//!   write-combined heap, from the end of a write lock (or
//!   its creation with initial data) to the next lock, its release, or a
//!   fresh allocation over it.
//!
//! A final range has a generation no other range has had. A new event over
//! a final range replaces it; the class's own ends end it. A host copy of
//! title memory (`crate::shadow::Shadow`) takes the bytes of a final range
//! from title memory once per generation, and from then on neither asks the
//! write watch or the guards about them nor copies them again
//! ([`refresh`]). Outside final ranges, and for a range that stopped being
//! final, everything is as before.
//!
//! **The layer's own writes.** The title's statements are about its CPU.
//! The layer writes title memory too: a storage read it performs, a title
//! copy it carries out in title memory, what shaders wrote put back after a
//! submission. A final range such a write touches stops being final before
//! the write ([`written`]), and the write watch and the guards cover it as
//! before.
//!
//! Diagnostics builds count all of it per class in the frame lines
//! ([`report`]) and, with the class's check switch, check the title's
//! statement: a checksum of each final range's title bytes is taken at its
//! first copy, and each time a copy of it is passed over (once a frame per
//! range), and when a lock of the title's opens over it, the title's bytes
//! are checksummed again; a difference is counted and said once per range,
//! with the title's callers of the event that made the range final.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}, fence};
use std::sync::{Arc, Mutex, RwLock};

/// The classes of final ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Class {
    /// A streamed resource's physical chunk (`crate::streamed`).
    Streamed = 0,
    /// A buffer of the write-combined heap (`crate::wcheap`).
    WcHeap = 1,
}

#[cfg(feature = "diagnostics")]
pub(crate) const CLASSES: usize = 2;

/// A final range: title addresses `[start, end)` (for a streamed chunk the
/// address the GPU is given).
pub(crate) struct Final {
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// No other range has had it.
    pub(crate) generation: u64,
    pub(crate) class: Class,
    /// Where the class's title calls name it: a streamed chunk's address in
    /// window A; a write-combined buffer's memory (its allocation, which a
    /// release names).
    pub(crate) origin: usize,
    /// Which title event made it final (diagnostics: the check says it).
    #[cfg(feature = "diagnostics")]
    pub(crate) how: &'static str,
    /// The title's frames above that event (diagnostics, with the class's
    /// check switch: the check says them).
    #[cfg(feature = "diagnostics")]
    chain: [u64; crate::writers::DEPTH],
    #[cfg(feature = "diagnostics")]
    check: check::State,
}

#[derive(Clone, Copy, Debug)]
struct ClassBounds {
    count: usize,
    min: usize,
    max: usize,
}

impl ClassBounds {
    const EMPTY: Self = Self {
        count: 0,
        min: usize::MAX,
        max: 0,
    };
}

/// Final ranges by start (they never overlap), paired with per-class live
/// `[min, max)` bounds maintained in O(1) amortized.
struct FinalsTable {
    map: BTreeMap<usize, Arc<Final>>,
    classes: [ClassBounds; 2],
}

impl FinalsTable {
    const fn new() -> Self {
        Self {
            map: BTreeMap::new(),
            classes: [ClassBounds::EMPTY; 2],
        }
    }

    fn recompute_bounds(&mut self) {
        self.classes = [ClassBounds::EMPTY; 2];
        for f in self.map.values() {
            let c = &mut self.classes[f.class as usize];
            c.count += 1;
            c.min = c.min.min(f.start);
            c.max = c.max.max(f.end);
        }
    }

    /// Incrementally updates per-class bounds after removing `gone` from
    /// `self.map`. Uses range-limited `BTreeMap` searches anchored at the
    /// removed boundary so updating one class never walks past entries of the
    /// other class sitting outside its address span, for both single- and
    /// multi-range removals.
    fn note_removed(&mut self, gone: &[Arc<Final>]) {
        let mut removed_count = [0usize; 2];
        let mut min_removed_start = [None::<usize>; 2];
        let mut max_removed_start = [None::<usize>; 2];

        for f in gone {
            let idx = f.class as usize;
            let c = self.classes[idx];
            removed_count[idx] += 1;
            if f.start == c.min {
                min_removed_start[idx] = Some(f.start);
            }
            if f.end == c.max {
                max_removed_start[idx] = Some(f.start);
            }
        }

        for class in [Class::Streamed, Class::WcHeap] {
            let idx = class as usize;
            let n = removed_count[idx];
            if n == 0 {
                continue;
            }
            let c = &mut self.classes[idx];
            c.count -= n;
            if c.count == 0 {
                *c = ClassBounds::EMPTY;
                continue;
            }
            // Ranges do not overlap, so starts and ends are monotonically
            // non-decreasing in key order: nothing of `class` lies below
            // `old_min` or above `old_max_start`.
            if let Some(old_min) = min_removed_start[idx] {
                c.min = self
                    .map
                    .range(old_min..)
                    .find(|(_, r)| r.class == class)
                    .map_or(usize::MAX, |(_, r)| r.start);
            }
            if let Some(old_max_start) = max_removed_start[idx] {
                c.max = self
                    .map
                    .range(..old_max_start)
                    .rev()
                    .find(|(_, r)| r.class == class)
                    .map_or(0, |(_, r)| r.end);
            }
        }
    }

    /// Removes all final ranges overlapping `[from, to)` and updates bounds.
    fn remove_overlapping(&mut self, from: usize, to: usize) -> Vec<Arc<Final>> {
        let gone = overlapping(&self.map, from, to);
        if gone.is_empty() {
            return gone;
        }
        for f in &gone {
            self.map.remove(&f.start);
        }
        self.note_removed(&gone);
        gone
    }

    /// Inserts `entry`, replacing any overlapping ranges, and updates bounds.
    fn insert_replacing(&mut self, entry: Arc<Final>) -> Vec<Arc<Final>> {
        let gone = self.remove_overlapping(entry.start, entry.end);
        let class = entry.class;
        let (start, end) = (entry.start, entry.end);
        let prev = self.map.insert(start, entry);
        if prev.is_some() {
            self.recompute_bounds();
        } else {
            let c = &mut self.classes[class as usize];
            c.count += 1;
            c.min = c.min.min(start);
            c.max = c.max.max(end);
        }
        gone
    }

    /// Removes all ranges of `class` with `origin` starting at or above `origin`.
    fn remove_origin(&mut self, class: Class, origin: usize) -> Vec<Arc<Final>> {
        let starts: Vec<usize> = self
            .map
            .range(origin..)
            .take_while(|(_, f)| f.class == class && f.origin == origin)
            .map(|(&start, _)| start)
            .collect();
        if starts.is_empty() {
            return Vec::new();
        }
        let gone: Vec<Arc<Final>> = starts.iter().filter_map(|s| self.map.remove(s)).collect();
        if !gone.is_empty() {
            self.note_removed(&gone);
        }
        gone
    }
}

/// Cache-line-aligned seqlock summary of per-class live bounds in [`FinalsTable`].
///
/// `Class::Streamed` (streaming arena) and `Class::WcHeap` (write-combined
/// heap) occupy separate regions of virtual memory; tracking each class's live
/// `[min, max)` separately lets `touches()` reject graphics-heap, coherent-heap,
/// alias-pool, and inter-heap queries without taking `FINALS.read()`.
#[repr(align(64))]
struct FinalsFast {
    seq: AtomicU64,
    streamed_count: AtomicUsize,
    streamed_min: AtomicUsize,
    streamed_max: AtomicUsize,
    wc_count: AtomicUsize,
    wc_min: AtomicUsize,
    wc_max: AtomicUsize,
}

impl FinalsFast {
    const fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            streamed_count: AtomicUsize::new(0),
            streamed_min: AtomicUsize::new(usize::MAX),
            streamed_max: AtomicUsize::new(0),
            wc_count: AtomicUsize::new(0),
            wc_min: AtomicUsize::new(usize::MAX),
            wc_max: AtomicUsize::new(0),
        }
    }

    /// Marks a write in progress (odd `seq` + `fence(Release)`) *before* any
    /// `FinalsTable` mutation so lock-free readers cannot accept the stale
    /// pre-mutation bounds snapshot while bounds are expanding or shrinking.
    /// Caller MUST hold `FinalsIndex::table.write()`.
    fn begin_publish(&self) -> u64 {
        let s = self.seq.load(Relaxed);
        debug_assert_eq!(s & 1, 0);
        self.seq.store(s.wrapping_add(1), Relaxed);
        fence(Release);
        s
    }

    /// Publishes the updated bounds and restores an even `seq` (`Release`).
    fn end_publish(&self, s: u64, table: &FinalsTable) {
        let [streamed, wc] = table.classes;
        self.streamed_count.store(streamed.count, Relaxed);
        self.streamed_min.store(streamed.min, Relaxed);
        self.streamed_max.store(streamed.max, Relaxed);
        self.wc_count.store(wc.count, Relaxed);
        self.wc_min.store(wc.min, Relaxed);
        self.wc_max.store(wc.max, Relaxed);
        self.seq.store(s.wrapping_add(2), Release);
    }

    #[inline]
    fn snapshot(&self) -> Option<[ClassBounds; 2]> {
        let s1 = self.seq.load(Acquire);
        if s1 & 1 != 0 {
            return None;
        }
        // Payload loads stay `Relaxed` so hot probes avoid 6 acquire loads on
        // weak architectures; the trailing `fence(Acquire)` pairs with
        // `begin_publish`'s `fence(Release)` (Boehm 2012 §4 / C++11
        // `[atomics.fences]`) before the final `seq.load(Acquire)` re-check.
        let streamed = ClassBounds {
            count: self.streamed_count.load(Relaxed),
            min: self.streamed_min.load(Relaxed),
            max: self.streamed_max.load(Relaxed),
        };
        let wc = ClassBounds {
            count: self.wc_count.load(Relaxed),
            min: self.wc_min.load(Relaxed),
            max: self.wc_max.load(Relaxed),
        };
        fence(Acquire);
        if self.seq.load(Acquire) != s1 {
            return None;
        }
        Some([streamed, wc])
    }
}

struct FinalsIndex {
    table: RwLock<FinalsTable>,
    fast: FinalsFast,
}

impl FinalsIndex {
    const fn new() -> Self {
        Self {
            table: RwLock::new(FinalsTable::new()),
            fast: FinalsFast::new(),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, FinalsTable> {
        self.table.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, FinalsTable> {
        self.table.write().unwrap_or_else(|e| e.into_inner())
    }

    #[inline]
    fn may_meet(&self, from: usize, to: usize) -> bool {
        if from >= to {
            return false;
        }
        let Some([streamed, wc]) = self.fast.snapshot() else {
            return true;
        };
        (streamed.count > 0 && from < streamed.max && to > streamed.min)
            || (wc.count > 0 && from < wc.max && to > wc.min)
    }

    #[inline]
    fn may_meet_class(&self, class: Class, from: usize, to: usize) -> bool {
        if from >= to {
            return false;
        }
        let Some(classes) = self.fast.snapshot() else {
            return true;
        };
        let c = classes[class as usize];
        c.count > 0 && from < c.max && to > c.min
    }

    #[inline]
    fn may_have_origin_at_or_after(&self, class: Class, origin: usize) -> bool {
        let Some(classes) = self.fast.snapshot() else {
            return true;
        };
        let c = classes[class as usize];
        c.count > 0 && origin <= c.max
    }

    #[inline]
    fn in_class(&self, class: Class, at: usize) -> bool {
        let to = at.saturating_add(1);
        if !self.may_meet_class(class, at, to) {
            return false;
        }
        self.read()
            .map
            .range(..=at)
            .next_back()
            .is_some_and(|(_, f)| at < f.end && f.class == class)
    }

    fn insert_replacing(&self, entry: Arc<Final>) -> Vec<Arc<Final>> {
        let mut table = self.write();
        let s = self.fast.begin_publish();
        let gone = table.insert_replacing(entry);
        self.fast.end_publish(s, &table);
        gone
    }

    fn remove_overlapping(&self, from: usize, to: usize) -> Vec<Arc<Final>> {
        let mut table = self.write();
        if !has_overlapping(&table.map, from, to) {
            return Vec::new();
        }
        let s = self.fast.begin_publish();
        let gone = table.remove_overlapping(from, to);
        self.fast.end_publish(s, &table);
        gone
    }

    fn remove_origin(&self, class: Class, origin: usize) -> Vec<Arc<Final>> {
        if !self.may_have_origin_at_or_after(class, origin) {
            return Vec::new();
        }
        // Allocator/contiguity invariant (unchanged from original `end_origin`):
        // each `(class, origin)` owns a disjoint chunk `[origin, origin + len)`,
        // and the two classes occupy disjoint address spaces (`Streamed` arena
        // vs `WcHeap`), so all live entries belonging to `(class, origin)` are
        // strictly contiguous in `map` beginning at the first key `>= origin`.
        if !self
            .read()
            .map
            .range(origin..)
            .next()
            .is_some_and(|(_, f)| f.class == class && f.origin == origin)
        {
            return Vec::new();
        }
        let mut table = self.write();
        if !table
            .map
            .range(origin..)
            .next()
            .is_some_and(|(_, f)| f.class == class && f.origin == origin)
        {
            return Vec::new();
        }
        let s = self.fast.begin_publish();
        let gone = table.remove_origin(class, origin);
        self.fast.end_publish(s, &table);
        gone
    }
}

/// Final ranges by start; they never overlap.
static FINALS: FinalsIndex = FinalsIndex::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);

fn finals() -> std::sync::RwLockReadGuard<'static, FinalsTable> {
    FINALS.read()
}

/// Whether `[from, to)` may share a byte with a final range. No lock.
#[inline]
pub(crate) fn touches(from: usize, to: usize) -> bool {
    FINALS.may_meet(from, to)
}

/// Whether `map` contains any final range sharing a byte with `[from, to)`.
#[inline]
fn has_overlapping(map: &BTreeMap<usize, Arc<Final>>, from: usize, to: usize) -> bool {
    map.range(..to).next_back().is_some_and(|(_, f)| f.end > from)
}

/// The final ranges sharing a byte with `[from, to)`, in address order.
fn overlapping(map: &BTreeMap<usize, Arc<Final>>, from: usize, to: usize) -> Vec<Arc<Final>> {
    // Ranges do not overlap, so their ends rise with their starts.
    let mut v: Vec<Arc<Final>> =
        map.range(..to).rev().take_while(|(_, f)| f.end > from).map(|(_, f)| f.clone()).collect();
    v.reverse();
    v
}

/// Whether the byte at `at` lies in a final range of `class`.
#[inline]
pub(crate) fn in_class(class: Class, at: usize) -> bool {
    FINALS.in_class(class, at)
}

/// The final ranges sharing a byte with `[from, to)`, in address order
/// (diagnostics: the write-combined heap's refreshes are classified by
/// them).
#[cfg(feature = "diagnostics")]
pub(crate) fn meeting(from: usize, to: usize) -> Vec<Arc<Final>> {
    if !touches(from, to) {
        return Vec::new();
    }
    overlapping(&finals().map, from, to)
}

/// Why final ranges stopped being final.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Ended {
    /// An event of the title's over them (counted only).
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    Replaced,
    /// `xmem_stream_free_single_chunk_q`.
    Released,
    /// `xmem_resource_map_release_q`: a tiny chunk, or a map going back
    /// whole.
    ReleasedInMap,
    /// A write of ours that puts what shaders wrote back into title memory.
    CopiedBack,
    /// Any other write of ours: a storage read, a title copy carried out
    /// in title memory.
    Written,
    /// A write lock of the title's opened over them (`tex_lock`).
    LockOpened,
    /// The buffer's memory went back to the heap (`gbuf_release_parts`).
    BufferReleased,
    /// A buffer's fresh allocation over them (`gbuf_create_resource`
    /// without initial data).
    Allocated,
}

#[cfg(feature = "diagnostics")]
pub(crate) const ENDS: usize = 8;

/// Diagnostics: `gone` stopped being final for `why`.
fn gone_for(gone: &[Arc<Final>], why: Ended) {
    #[cfg(feature = "diagnostics")]
    for f in gone {
        counts::gone(f.class, f.end - f.start);
        counts::ended(f.class, why);
        if f.class == Class::WcHeap && matches!(why, Ended::CopiedBack | Ended::Written) {
            crate::wcheap::ended_by_us(f);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (gone, why);
}

/// Ends the final ranges sharing a byte with `[from, to)`, counted under
/// `why`; the write lock only if there are any.
pub(crate) fn end(from: usize, to: usize, why: Ended) {
    if !touches(from, to) {
        return;
    }
    let map = finals();
    if !has_overlapping(&map.map, from, to) {
        return;
    }
    // A lock of the title's is open and its pointer not yet back with the
    // title: the last moment the range's bytes are as its event left them.
    #[cfg(feature = "diagnostics")]
    let checked = matches!(why, Ended::LockOpened).then(|| overlapping(&map.map, from, to));
    drop(map);
    #[cfg(feature = "diagnostics")]
    if let Some(checked) = checked {
        for f in &checked {
            check::again(f, "the next lock");
        }
    }
    gone_for(&FINALS.remove_overlapping(from, to), why);
}

/// Ends the final ranges of `class` whose origin is `origin`, from `origin`
/// on in address order (a buffer's: they lie in its allocation, which
/// starts at its origin and holds no other buffer's).
pub(crate) fn end_origin(class: Class, origin: usize, why: Ended) {
    gone_for(&FINALS.remove_origin(class, origin), why);
}

/// `[start, end)` is final from now on, of `class`, with a new generation,
/// in place of any final range it overlaps. `how` names the title event
/// (diagnostics). Returns the range's generation.
pub(crate) fn make(class: Class, start: usize, end: usize, origin: usize, how: &'static str) -> u64 {
    let generation = GENERATION.fetch_add(1, Relaxed);
    #[cfg(feature = "diagnostics")]
    let chain = if check::on(class) { crate::writers::title_chain() } else { Default::default() };
    #[cfg(not(feature = "diagnostics"))]
    let _ = how;
    let entry = Arc::new(Final {
        start,
        end,
        generation,
        class,
        origin,
        #[cfg(feature = "diagnostics")]
        how,
        #[cfg(feature = "diagnostics")]
        chain,
        #[cfg(feature = "diagnostics")]
        check: Default::default(),
    });
    let gone = FINALS.insert_replacing(entry);
    gone_for(&gone, Ended::Replaced);
    #[cfg(feature = "diagnostics")]
    counts::made(class, end - start);
    generation
}

/// A write of ours into title memory `[at, at + len)` is about to be made
/// (`crate::watch`: `writing`, `our_write`, `opening`; `crate::host`'s
/// title copies); `copy_back`: it puts what shaders wrote back. What is
/// final there stops being so: the write watch and the guards see the
/// write, as everywhere else. Addresses in the streaming pager's window A
/// are found at their window-B address too.
pub(crate) fn written(at: usize, len: usize, copy_back: bool) {
    if len == 0 {
        return;
    }
    let why = if copy_back { Ended::CopiedBack } else { Ended::Written };
    let to = at.saturating_add(len);
    end(at, to, why);
    if let Some(bound) = crate::streamed::alias(at) {
        end(bound, bound.saturating_add(len), why);
    }
}

/// The runtime changed what title memory `[at, at + len)` shows. The pager
/// unmaps a chunk's pages only after its release, and the runtime's own
/// remapping of a view maps the same pages again at the same addresses:
/// nothing final changes. Counted where it meets a final range (the
/// premise is that no new bytes come of it; the check would see them).
pub(crate) fn remapped(at: usize, len: usize) {
    #[cfg(feature = "diagnostics")]
    if touches(at, at.saturating_add(len)) {
        for f in overlapping(&finals().map, at, at.saturating_add(len)) {
            counts::add(f.class, counts::REMAPS, 1);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (at, len);
}

/// What a host copy holds of final ranges: per range (by start), its
/// generation and the parts of it copied at that generation, in order and
/// apart.
#[derive(Default)]
pub(crate) struct Held(Mutex<BTreeMap<usize, (u64, Vec<(usize, usize)>)>>);

impl Held {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<usize, (u64, Vec<(usize, usize)>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Each `[a, b)` of its `f` is in the copy now, at `f`'s generation:
    /// all marked under one lock.
    fn mark_batch(&self, uploaded: &[(usize, usize, &Arc<Final>)]) {
        let mut held = self.lock();
        for &(a, b, f) in uploaded {
            let entry = held.entry(f.start).or_insert_with(|| (f.generation, Vec::new()));
            // Another generation took the entry meanwhile: what was copied
            // here is not its bytes.
            if entry.0 == f.generation {
                merge_interval(&mut entry.1, a, b);
            }
        }
    }

    /// `[a, b)` of `f` is in the copy now, at `f`'s generation.
    #[cfg(test)]
    fn mark(&self, f: &Final, a: usize, b: usize) {
        let mut held = self.lock();
        let entry = held.entry(f.start).or_insert_with(|| (f.generation, Vec::new()));
        if entry.0 != f.generation {
            // Another generation took the entry meanwhile: what was copied
            // here is not its bytes.
            return;
        }
        merge_interval(&mut entry.1, a, b);
    }

    /// Diagnostics: how many bytes of `[a, b)` of `f` the copy holds at
    /// `f`'s generation.
    #[cfg(feature = "diagnostics")]
    pub(crate) fn holds(&self, f: &Final, a: usize, b: usize) -> usize {
        let held = self.lock();
        match held.get(&f.start) {
            Some((generation, parts)) if *generation == f.generation => {
                let mut bytes = b - a;
                missing(parts, a, b, |x, y| bytes -= y - x);
                bytes
            }
            _ => 0,
        }
    }
}

/// Inserts a range into the sorted intervals, merging touching runs in place.
fn merge_interval(parts: &mut Vec<(usize, usize)>, a: usize, b: usize) {
    let first = parts.partition_point(|&(_, end)| end < a);
    let end = first + parts[first..].partition_point(|&(start, _)| start <= b);
    if first == end {
        parts.insert(first, (a, b));
    } else {
        parts[first] = (a.min(parts[first].0), b.max(parts[end - 1].1));
        drop(parts.drain(first + 1..end));
    }
}

/// Visits the gaps of `parts` in `[a, b)`, in order.
fn missing(parts: &[(usize, usize)], a: usize, b: usize, mut visit: impl FnMut(usize, usize)) {
    let mut at = a;
    let first = parts.partition_point(|&(_, end)| end <= a);
    for &(x, y) in &parts[first..] {
        if x >= b {
            break;
        }
        if x > at {
            visit(at, x);
        }
        at = at.max(y);
        if at >= b {
            break;
        }
    }
    if at < b {
        visit(at, b);
    }
}

#[cfg(test)]
mod held_tests {
    use super::{Class, Final, Held, missing};

    #[test]
    fn held_ranges_merge_adjacent_parts_and_keep_gaps() {
        let held = Held::default();
        let f = Final {
            start: 0,
            end: 80,
            generation: 1,
            class: Class::Streamed,
            origin: 0,
            #[cfg(feature = "diagnostics")]
            how: "test",
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
            #[cfg(feature = "diagnostics")]
            check: Default::default(),
        };
        for (a, b) in [(40, 50), (10, 20), (60, 70), (20, 41), (12, 16), (5, 10)] {
            held.mark(&f, a, b);
        }
        let kept = held.lock();
        let parts = &kept[&f.start].1;
        assert_eq!(parts.as_slice(), &[(5, 50), (60, 70)]);
        let mut gaps = Vec::new();
        missing(parts, 30, 75, |a, b| gaps.push((a, b)));
        assert_eq!(gaps, [(50, 60), (70, 75)]);
    }
}

/// Which reader brings a host copy up to date ([`refresh`]).
#[derive(Clone, Copy)]
pub(crate) enum Path {
    /// A refresh of a buffer's host copy at submission
    /// (`crate::shadow::Shadow::update`).
    Refresh,
    /// A root view taken by the engine's size
    /// (`crate::shadow::Shadow::take_exact`).
    BySize,
}

/// Brings `[from, to)` of a host copy up to date as far as final ranges
/// go: the parts of final ranges the copy does not hold at their current
/// generation are copied with `copy` (from title memory into the copy,
/// returning the bytes it counts) and noted in `held`; the parts it holds
/// are left alone, nothing asked. Returns the parts outside final ranges,
/// in order, for the caller to bring up to date as before, and what `copy`
/// returned in all. `None` if no final range meets `[from, to)`: nothing
/// was done.
pub(crate) fn refresh(
    held: &Held,
    from: usize,
    to: usize,
    path: Path,
    mut copy: impl FnMut(usize, usize) -> usize,
) -> Option<(Vec<(usize, usize)>, usize)> {
    if !touches(from, to) {
        return None;
    }
    let finals = overlapping(&finals().map, from, to);
    if finals.is_empty() {
        return None;
    }
    let mut plain = Vec::new();
    let mut upload: Vec<(usize, usize, &Arc<Final>)> = Vec::new();
    #[cfg(feature = "diagnostics")]
    let mut passed: Vec<&Arc<Final>> = Vec::new();
    #[cfg(feature = "diagnostics")]
    let mut skipped = [0usize; CLASSES];
    {
        let mut h = held.lock();
        // Entries of ranges no longer final, inside what is asked: gone.
        // Only the entries starting in `[from, to)` are looked at, each found
        // by binary search in `finals` (address order), not the whole map
        // against every final range (larpcity/larp#1025: 9.89 -> 0.44 ms).
        let stale: Vec<usize> = h
            .range(from..to)
            .filter(|&(&start, &(generation, _))| {
                !finals
                    .binary_search_by_key(&start, |f| f.start)
                    .is_ok_and(|i| finals[i].generation == generation)
            })
            .map(|(&start, _)| start)
            .collect();
        for start in stale {
            h.remove(&start);
        }
        let mut at = from;
        for f in &finals {
            let (a, b) = (f.start.max(from), f.end.min(to));
            if at < a {
                plain.push((at, a));
            }
            let entry = h.entry(f.start).or_insert_with(|| (f.generation, Vec::new()));
            if entry.0 != f.generation {
                entry.0 = f.generation;
                entry.1.clear();
            }
            #[cfg(feature = "diagnostics")]
            let mut taking = 0;
            missing(&entry.1, a, b, |x, y| {
                upload.push((x, y, f));
                #[cfg(feature = "diagnostics")]
                {
                    taking += y - x;
                }
            });
            #[cfg(feature = "diagnostics")]
            {
                if taking < b - a {
                    skipped[f.class as usize] += b - a - taking;
                    passed.push(f);
                }
            }
            at = b;
        }
        if at < to {
            plain.push((at, to));
        }
    }
    let mut copied = 0;
    for &(a, b, f) in &upload {
        copied += copy(a, b);
        #[cfg(feature = "diagnostics")]
        {
            counts::uploaded(f.class, path, b - a);
            check::taken(f);
        }
        #[cfg(not(feature = "diagnostics"))]
        let _ = f;
    }
    // One lock for every part copied, not one per part (larpcity/larp#1025).
    if !upload.is_empty() {
        held.mark_batch(&upload);
    }
    #[cfg(feature = "diagnostics")]
    {
        let nothing_else = upload.is_empty() && plain.is_empty();
        let mut met = [false; CLASSES];
        for f in &finals {
            met[f.class as usize] = true;
        }
        for class in [Class::Streamed, Class::WcHeap] {
            if met[class as usize] {
                counts::skipped(class, path, skipped[class as usize], nothing_else);
            }
        }
        for f in passed {
            check::passed(f);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = path;
    Some((plain, copied))
}

/// Diagnostics: a root view bound with the engine's size, `[at, at +
/// len)`: counted as lying in one streamed chunk's final range, partly in
/// such ranges, or in none.
#[cfg(feature = "diagnostics")]
pub(crate) fn view_bound(at: usize, len: usize) {
    let end = at.saturating_add(len.max(1));
    let over: Vec<Arc<Final>> = if touches(at, end) {
        overlapping(&finals().map, at, end).into_iter().filter(|f| f.class == Class::Streamed).collect()
    } else {
        Vec::new()
    };
    let which = match over.as_slice() {
        [] => counts::VIEWS_OUTSIDE,
        [f] if f.start <= at && end <= f.end => counts::VIEWS_INSIDE,
        _ => counts::VIEWS_PARTLY,
    };
    counts::add(Class::Streamed, which, 1);
}

/// Diagnostics: who reads title memory, as the reader says just before the
/// read ([`reading`]); the reads inside final ranges are counted by it
/// ([`read`]).
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Reader {
    /// Nothing said: fills of list memory, descriptors, compares and
    /// checks of ours.
    Other = 0,
    /// A buffer's refresh as before (pages never copied, said written, not
    /// watched).
    Refresh,
    /// A root view taken by the engine's size.
    BySize,
    /// A final range's one copy.
    Once,
    /// The check's checksums.
    Check,
}

#[cfg(feature = "diagnostics")]
pub(crate) const READERS: usize = 5;

#[cfg(feature = "diagnostics")]
thread_local! {
    static READING: std::cell::Cell<Reader> = const { std::cell::Cell::new(Reader::Other) };
}

/// Diagnostics: the next read of title memory on this thread is made by
/// `reader`.
#[cfg(feature = "diagnostics")]
pub(crate) fn reading(reader: Reader) {
    READING.set(reader);
}

/// Diagnostics: title memory `[from, from + len)` was read (the regions'
/// `read_any`, which every read goes through): the bytes of it inside
/// final ranges are counted by the reader, per class.
#[cfg(feature = "diagnostics")]
pub(crate) fn read(from: usize, len: usize) {
    let reader = READING.replace(Reader::Other);
    let to = from.saturating_add(len);
    if !touches(from, to) {
        return;
    }
    for f in overlapping(&finals().map, from, to) {
        counts::add(f.class, counts::READ_INSIDE + reader as usize, (f.end.min(to) - f.start.max(from)) as u64);
    }
}

/// The counts per class, taken by the classes' reports.
#[cfg(feature = "diagnostics")]
pub(crate) mod counts {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use super::{CLASSES, Class, ENDS, Ended, Path, READERS};

    /// Final ranges now and their bytes.
    static NOW: [[AtomicU64; 2]; CLASSES] = [const { [const { AtomicU64::new(0) }; 2] }; CLASSES];

    /// Ranges made final, and their bytes.
    pub(crate) const MADE: usize = 0;
    pub(crate) const MADE_BYTES: usize = 1;
    /// By [`Ended`] ([`ENDS`]).
    pub(crate) const ENDED: usize = 2;
    pub(crate) const REMAPS: usize = ENDED + ENDS;
    /// By [`Path`] (two): pieces passed over, their bytes, refreshes
    /// passed over whole (nothing asked, nothing copied); uploads and
    /// their bytes.
    pub(crate) const SKIPS: usize = REMAPS + 1;
    pub(crate) const SKIP_BYTES: usize = SKIPS + 2;
    pub(crate) const SKIPPED_WHOLE: usize = SKIP_BYTES + 2;
    pub(crate) const UPLOADS: usize = SKIPPED_WHOLE + 2;
    pub(crate) const UPLOAD_BYTES: usize = UPLOADS + 2;
    pub(crate) const VIEWS_INSIDE: usize = UPLOAD_BYTES + 2;
    pub(crate) const VIEWS_PARTLY: usize = VIEWS_INSIDE + 1;
    pub(crate) const VIEWS_OUTSIDE: usize = VIEWS_PARTLY + 1;
    /// Bytes read inside final ranges, by `Reader` ([`READERS`]).
    pub(crate) const READ_INSIDE: usize = VIEWS_OUTSIDE + 1;
    pub(crate) const CHECKS: usize = READ_INSIDE + READERS;
    pub(crate) const CHECK_BYTES: usize = CHECKS + 1;
    pub(crate) const N: usize = CHECK_BYTES + 1;

    /// Per frame (taken at each report).
    static FRAME: [[AtomicU64; N]; CLASSES] = [const { [const { AtomicU64::new(0) }; N] }; CLASSES];
    /// Since the start: ranges ended by copy-backs (final ranges shaders
    /// wrote), checked ranges whose title bytes differed, ranges whose
    /// bytes could not be read for a checksum.
    static EVER: [[AtomicU64; 3]; CLASSES] = [const { [const { AtomicU64::new(0) }; 3] }; CLASSES];
    pub(crate) const EVER_COPIED_BACK: usize = 0;
    pub(crate) const EVER_CHANGED: usize = 1;
    pub(crate) const EVER_UNREADABLE: usize = 2;

    pub(crate) fn add(class: Class, what: usize, n: u64) {
        FRAME[class as usize][what].fetch_add(n, Relaxed);
    }

    /// The counts since the last take.
    pub(crate) fn take(class: Class) -> [u64; N] {
        std::array::from_fn(|i| FRAME[class as usize][i].swap(0, Relaxed))
    }

    /// Final ranges now and their bytes.
    pub(crate) fn now(class: Class) -> (u64, u64) {
        (NOW[class as usize][0].load(Relaxed), NOW[class as usize][1].load(Relaxed))
    }

    pub(crate) fn ever(class: Class, what: usize) -> u64 {
        EVER[class as usize][what].load(Relaxed)
    }

    pub(super) fn ever_add(class: Class, what: usize) -> u64 {
        EVER[class as usize][what].fetch_add(1, Relaxed) + 1
    }

    pub(super) fn made(class: Class, size: usize) {
        add(class, MADE, 1);
        add(class, MADE_BYTES, size as u64);
        NOW[class as usize][0].fetch_add(1, Relaxed);
        NOW[class as usize][1].fetch_add(size as u64, Relaxed);
    }

    pub(super) fn gone(class: Class, size: usize) {
        NOW[class as usize][0].fetch_sub(1, Relaxed);
        NOW[class as usize][1].fetch_sub(size as u64, Relaxed);
    }

    pub(super) fn ended(class: Class, why: Ended) {
        add(class, ENDED + why as usize, 1);
        if matches!(why, Ended::CopiedBack) {
            ever_add(class, EVER_COPIED_BACK);
        }
    }

    pub(super) fn skipped(class: Class, path: Path, bytes: usize, whole: bool) {
        if bytes > 0 {
            add(class, SKIPS + path as usize, 1);
            add(class, SKIP_BYTES + path as usize, bytes as u64);
        }
        if whole {
            add(class, SKIPPED_WHOLE + path as usize, 1);
        }
    }

    pub(super) fn uploaded(class: Class, path: Path, bytes: usize) {
        add(class, UPLOADS + path as usize, 1);
        add(class, UPLOAD_BYTES + path as usize, bytes as u64);
    }
}

/// The class's check switch (`LARP_STREAMED_FINAL_CHECK=1`,
/// `LARP_WCHEAP_FINAL_CHECK=1`): whether the title's bytes of final
/// ranges stay what their first copy took.
#[cfg(feature = "diagnostics")]
pub(crate) mod check {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::sync::{Mutex, OnceLock};

    use super::{CLASSES, Class, Final, Reader, counts};

    pub(crate) fn on(class: Class) -> bool {
        static ON: [OnceLock<bool>; CLASSES] = [const { OnceLock::new() }; CLASSES];
        *ON[class as usize].get_or_init(|| {
            let (variable, words) = match class {
                Class::Streamed => (
                    "LARP_STREAMED_FINAL_CHECK",
                    "streamed chunks checked (LARP_STREAMED_FINAL_CHECK=1): each final range's title bytes are \
                     checksummed at its first copy and again, once a frame, whenever a copy of it is passed over",
                ),
                Class::WcHeap => (
                    "LARP_WCHEAP_FINAL_CHECK",
                    "write-combined heap checked (LARP_WCHEAP_FINAL_CHECK=1): each final range's title bytes are \
                     checksummed at its first copy and again, once a frame, whenever a copy of it is passed over; no \
                     lock of the title's is open on a final range, so a change is a write outside every lock seen",
                ),
            };
            let on = std::env::var_os(variable).is_some_and(|v| v == "1");
            if on {
                tracing::debug!("{words}");
            }
            on
        })
    }

    /// A final range's checksum and what the check did with it.
    #[derive(Default)]
    pub(super) struct State {
        /// Taken at the range's first copy: `None` not yet, `Some(None)` its
        /// bytes could not be read.
        sum: Mutex<Option<Option<u64>>>,
        /// The frame (plus one) it was last checksummed again in.
        frame: AtomicU64,
        /// Its difference was said.
        said: AtomicBool,
    }

    /// The checksum of title memory `[start, end)`, read as a copy reads
    /// it; `None` if a page of it cannot be read.
    fn sum(class: Class, start: usize, end: usize) -> Option<u64> {
        thread_local! {
            static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        SCRATCH.with(|s| {
            let mut s = s.borrow_mut();
            s.clear();
            s.resize(end - start, 0);
            super::reading(Reader::Check);
            if !crate::host::read_into(start as *const u8, &mut s) {
                return None;
            }
            counts::add(class, counts::CHECK_BYTES, (end - start) as u64);
            let hash = blake3::hash(&s);
            let mut first = [0u8; 8];
            first.copy_from_slice(&hash.as_bytes()[..8]);
            Some(u64::from_le_bytes(first))
        })
    }

    /// A copy took part of `f` from title memory: its checksum is taken
    /// if it has none.
    pub(super) fn taken(f: &Final) {
        if !on(f.class) {
            return;
        }
        let mut kept = f.check.sum.lock().unwrap_or_else(|e| e.into_inner());
        if kept.is_none() {
            let now = sum(f.class, f.start, f.end);
            if now.is_none() {
                counts::ever_add(f.class, counts::EVER_UNREADABLE);
            }
            *kept = Some(now);
        }
    }

    /// A copy passed over part of `f`: once a frame, its title bytes are
    /// checksummed again and held against the first.
    pub(super) fn passed(f: &Final) {
        if !on(f.class) {
            return;
        }
        let frame = crate::frame::current() + 1;
        if f.check.frame.swap(frame, Relaxed) == frame {
            return;
        }
        again(f, "a copy passing over it");
    }

    /// `f`'s title bytes are checksummed again and held against the first
    /// (`found`: at what).
    pub(super) fn again(f: &Final, found: &'static str) {
        if !on(f.class) {
            return;
        }
        let Some(Some(first)) = *f.check.sum.lock().unwrap_or_else(|e| e.into_inner()) else {
            return;
        };
        counts::add(f.class, counts::CHECKS, 1);
        let Some(now) = sum(f.class, f.start, f.end) else {
            return;
        };
        // The range ended while its bytes were read (a lock of the title's
        // opened, a release, a placement): what was read may be the next
        // write, which says nothing about this range.
        if now != first && !super::finals().map.get(&f.start).is_some_and(|g| g.generation == f.generation) {
            return;
        }
        // A write of ours ends the range before it is made
        // (`super::written`): a range still final whose bytes differ was
        // written by something else.
        if now != first && !f.check.said.swap(true, Relaxed) {
            let n = counts::ever_add(f.class, counts::EVER_CHANGED);
            match f.class {
                Class::Streamed => tracing::warn!(
                    address = format_args!("{:#x}", f.start),
                    title_address = format_args!("{:#x}", f.origin),
                    size = f.end - f.start,
                    generation = f.generation,
                    ranges_so_far = n,
                    "streamed chunks: a final range's title bytes changed after its placement \
                     (LARP_STREAMED_FINAL_CHECK; said once per range)"
                ),
                Class::WcHeap => tracing::warn!(
                    address = format_args!("{:#x}", f.start),
                    buffer = format_args!("{:#x}", f.origin),
                    size = f.end - f.start,
                    generation = f.generation,
                    made_final_by = f.how,
                    its_callers = crate::writers::chain_text(&f.chain),
                    found_at = found,
                    ranges_so_far = n,
                    "write-combined heap: a final range's title bytes changed with no lock of the title's open on it \
                     (LARP_WCHEAP_FINAL_CHECK; said once per range)"
                ),
            }
        }
    }
}

/// The frame lines of each class, with the regions' (diagnostics).
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    crate::streamed::report(frames);
    crate::wcheap::report(frames);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_final(class: Class, start: usize, end: usize, origin: usize, generation: u64) -> Arc<Final> {
        Arc::new(Final {
            start,
            end,
            generation,
            class,
            origin,
            #[cfg(feature = "diagnostics")]
            how: "test",
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
            #[cfg(feature = "diagnostics")]
            check: Default::default(),
        })
    }

    #[test]
    fn model_based_remove_overlapping_and_bounds_match_full_recomputation() {
        fn exact_bounds(map: &BTreeMap<usize, Arc<Final>>) -> [ClassBounds; 2] {
            let mut out = [ClassBounds::EMPTY; 2];
            for f in map.values() {
                let c = &mut out[f.class as usize];
                c.count += 1;
                c.min = c.min.min(f.start);
                c.max = c.max.max(f.end);
            }
            out
        }

        fn assert_bounds_exact(idx: &FinalsIndex, context: &str) {
            let snap = idx.fast.snapshot().expect("no concurrent writer");
            let table = idx.read();
            let expected = exact_bounds(&table.map);
            for class in [Class::Streamed, Class::WcHeap] {
                let a = snap[class as usize];
                let b = expected[class as usize];
                assert_eq!(
                    (a.count, a.min, a.max),
                    (b.count, b.min, b.max),
                    "class={class:?} mismatch after {context}: got={a:?} expected={b:?}"
                );
            }
            // Fast `may_meet` / `may_meet_class` must never return false whenever
            // the map-based overlap query finds any candidate.
            for f in table.map.values() {
                assert!(
                    idx.may_meet(f.start, f.end),
                    "false negative may_meet({:#x}..{:#x}) after {context}",
                    f.start,
                    f.end
                );
                assert!(
                    idx.may_meet_class(f.class, f.start, f.end),
                    "false negative may_meet_class({:?}, {:#x}..{:#x}) after {context}",
                    f.class,
                    f.start,
                    f.end
                );
                // Probe 1-byte boundaries just inside start and end as well.
                assert!(idx.may_meet(f.start, f.start + 1));
                assert!(idx.may_meet(f.end - 1, f.end));
            }
            for probe_base in [0x0800usize, 0x1_0000usize] {
                for slot in 0..16usize {
                    let from = probe_base + slot * 0x4000;
                    let to = from + 0x2800;
                    let hits = overlapping(&table.map, from, to);
                    if !hits.is_empty() {
                        assert!(
                            idx.may_meet(from, to),
                            "false negative may_meet({from:#x}..{to:#x}) with map candidate after {context}"
                        );
                        for f in &hits {
                            assert!(idx.may_meet_class(f.class, from, to));
                        }
                    }
                }
            }
        }

        let idx = FinalsIndex::new();
        let mut gen_id = 1u64;
        let mut next_gen = || {
            let g = gen_id;
            gen_id += 1;
            g
        };

        // 1. Sole range in a class -> remove -> returns to EMPTY (count=0, min=MAX, max=0).
        idx.insert_replacing(make_final(Class::WcHeap, 0x2000, 0x3000, 0x2000, next_gen()));
        assert_bounds_exact(&idx, "insert sole WcHeap");
        idx.remove_overlapping(0x2000, 0x3000);
        assert_bounds_exact(&idx, "remove sole WcHeap");
        assert_eq!(idx.fast.snapshot().unwrap()[Class::WcHeap as usize].count, 0);

        // 2. Remove first range, then last range of the same class.
        idx.insert_replacing(make_final(Class::Streamed, 0x1000, 0x2000, 0x1000, next_gen()));
        idx.insert_replacing(make_final(Class::Streamed, 0x3000, 0x4000, 0x3000, next_gen()));
        idx.insert_replacing(make_final(Class::Streamed, 0x5000, 0x6000, 0x5000, next_gen()));
        assert_bounds_exact(&idx, "insert 3 Streamed");
        idx.remove_overlapping(0x1000, 0x2000); // first
        assert_bounds_exact(&idx, "remove first Streamed");
        idx.remove_overlapping(0x5000, 0x6000); // last
        assert_bounds_exact(&idx, "remove last Streamed");
        idx.remove_overlapping(0x3000, 0x4000); // sole remaining
        assert_bounds_exact(&idx, "remove final remaining Streamed");

        // 3. Remove multiple ranges in ONE remove_overlapping where first & last belong to DIFFERENT classes.
        idx.insert_replacing(make_final(Class::WcHeap, 0x1000, 0x2000, 0x1000, next_gen()));
        idx.insert_replacing(make_final(Class::Streamed, 0x2000, 0x3000, 0x2000, next_gen()));
        idx.insert_replacing(make_final(Class::WcHeap, 0x3000, 0x4000, 0x3000, next_gen()));
        idx.insert_replacing(make_final(Class::Streamed, 0x4000, 0x5000, 0x4000, next_gen()));
        idx.insert_replacing(make_final(Class::WcHeap, 0x6000, 0x7000, 0x6000, next_gen()));
        idx.insert_replacing(make_final(Class::Streamed, 0x7000, 0x8000, 0x7000, next_gen()));
        assert_bounds_exact(&idx, "insert interleaved mixed-class ranges");
        // Removes [0x1000 WcHeap, 0x2000 Streamed, 0x3000 WcHeap, 0x4000 Streamed] (first=WcHeap, last=Streamed).
        let gone = idx.remove_overlapping(0x1000, 0x5000);
        assert_eq!(gone.len(), 4);
        assert_bounds_exact(&idx, "remove multi mixed-class (first=WcHeap, last=Streamed)");
        // Now reverse order: insert Streamed below WcHeap and remove spanning Streamed..WcHeap.
        idx.insert_replacing(make_final(Class::Streamed, 0x5000, 0x6000, 0x5000, next_gen()));
        let gone = idx.remove_overlapping(0x5000, 0x7000); // first=Streamed, last=WcHeap
        assert_eq!(gone.len(), 2);
        assert_bounds_exact(&idx, "remove multi mixed-class (first=Streamed, last=WcHeap)");
        idx.remove_overlapping(0x7000, 0x8000);
        assert_bounds_exact(&idx, "drain all");

        // 4. Randomized model-based test (1,000 steps) across both classes comparing
        // published seqlock bounds against full map recomputation after every mutation.
        let mut seed = 0xA1B2_C3D4_E5F6_0718u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };

        for step in 0..1_000usize {
            let op = next() % 10;
            let class = if next() & 1 == 0 { Class::Streamed } else { Class::WcHeap };
            if op < 5 {
                // Insert a non-overlapping (or occasionally replacing) range across interleaved addresses.
                let slot = (next() % 64) as usize;
                let width = 1 + (next() % 4) as usize;
                let start = 0x1_0000 + slot * 0x1000;
                let end = start + width * 0x1000;
                let origin = 0x1_0000 + ((next() % 8) as usize) * 0x1000;
                // Keep non-overlapping most of the time by skipping if occupied; allow replace 1/4 of the time.
                if step % 4 != 0 && has_overlapping(&idx.read().map, start, end) {
                    continue;
                }
                idx.insert_replacing(make_final(class, start, end, origin, next_gen()));
                assert_bounds_exact(&idx, &format!("step {step} insert {class:?} {start:#x}..{end:#x}"));
            } else if op < 8 {
                // Remove a range (single, first, last, or multi-class span).
                let slot = (next() % 64) as usize;
                let width = 1 + (next() % 12) as usize;
                let from = 0x1_0000 + slot * 0x1000;
                let to = from + width * 0x1000;
                idx.remove_overlapping(from, to);
                assert_bounds_exact(&idx, &format!("step {step} remove_overlapping {from:#x}..{to:#x}"));
            } else {
                // Remove by origin.
                let origin = 0x1_0000 + ((next() % 8) as usize) * 0x1000;
                idx.remove_origin(class, origin);
                assert_bounds_exact(&idx, &format!("step {step} remove_origin {class:?} {origin:#x}"));
            }
        }
    }

    #[test]
    fn finals_index_per_class_bounds_and_inter_heap_gap_exactness() {
        let idx = FinalsIndex::new();
        let mut reference: BTreeMap<usize, Arc<Final>> = BTreeMap::new();
        let mut gen_id = 1u64;

        let check = |idx: &FinalsIndex, reference: &BTreeMap<usize, Arc<Final>>| {
            let probes = [
                (0x1000usize, 0x1800usize),
                (0x2000, 0x3000),
                (0x2800, 0x3800),
                (0x3000, 0x4000),
                (0x5000, 0x6000), // gap between WcHeap and Streamed!
                (0x8000, 0x9000),
                (0x8800, 0x9800),
                (0xA000, 0xB000),
                (0xC000, 0xD000),
            ];
            for &(from, to) in &probes {
                let ref_over = overlapping(reference, from, to);
                let ref_any = !ref_over.is_empty();
                if ref_any {
                    assert!(idx.may_meet(from, to), "false negative may_meet({from:#x}..{to:#x})");
                }
                assert_eq!(has_overlapping(&idx.read().map, from, to), ref_any);
                for class in [Class::Streamed, Class::WcHeap] {
                    let ref_in = overlapping(reference, from, from + 1).iter().any(|f| f.class == class);
                    assert_eq!(idx.in_class(class, from), ref_in, "in_class({class:?}, {from:#x})");
                }
            }
            // Bounds must mirror reference exactly per class.
            let t = idx.read();
            for class in [Class::Streamed, Class::WcHeap] {
                let mut count = 0usize;
                let mut min = usize::MAX;
                let mut max = 0usize;
                for f in reference.values().filter(|f| f.class == class) {
                    count += 1;
                    min = min.min(f.start);
                    max = max.max(f.end);
                }
                let c = t.classes[class as usize];
                assert_eq!((c.count, c.min, c.max), (count, min, max), "bounds for {class:?}");
            }
        };

        // 1. Empty.
        check(&idx, &reference);
        assert!(!idx.may_meet(0x2000, 0x3000));
        assert!(!idx.may_meet(0x3000, 0x3000));

        // 2. WcHeap in [0x2000, 0x4000) and Streamed in [0x8000, 0xB000):
        //    gap [0x4000, 0x8000) must reject lock-free (unlike old monolithic SPAN).
        for (class, s, e, orig) in [
            (Class::WcHeap, 0x2000, 0x3000, 0x2000),
            (Class::WcHeap, 0x3000, 0x4000, 0x2000),
            (Class::Streamed, 0x8000, 0x9000, 0x8000),
            (Class::Streamed, 0xA000, 0xB000, 0xA000),
        ] {
            gen_id += 1;
            let f = make_final(class, s, e, orig, gen_id);
            assert!(idx.insert_replacing(f.clone()).is_empty());
            reference.insert(s, f);
            check(&idx, &reference);
        }
        assert!(!idx.may_meet(0x4000, 0x8000));
        assert!(!idx.may_meet_class(Class::Streamed, 0x2000, 0x4000));
        assert!(!idx.may_meet_class(Class::WcHeap, 0x8000, 0xB000));

        // 3. Replace overlapping Streamed range with a wider one.
        gen_id += 1;
        let wide = make_final(Class::Streamed, 0x8800, 0xA800, 0x8800, gen_id);
        let replaced = idx.insert_replacing(wide.clone());
        assert_eq!(replaced.len(), 2);
        reference.remove(&0x8000);
        reference.remove(&0xA000);
        reference.insert(0x8800, wide);
        check(&idx, &reference);

        // 4. remove_origin removes both WcHeap ranges sharing origin 0x2000 and resets WcHeap bounds.
        let gone_wc = idx.remove_origin(Class::WcHeap, 0x2000);
        assert_eq!(gone_wc.len(), 2);
        reference.remove(&0x2000);
        reference.remove(&0x3000);
        check(&idx, &reference);
        assert!(!idx.may_meet_class(Class::WcHeap, 0x2000, 0x4000));

        // 5. remove_overlapping empties Streamed and resets Streamed bounds.
        let gone_s = idx.remove_overlapping(0x8000, 0xB000);
        assert_eq!(gone_s.len(), 1);
        reference.remove(&0x8800);
        check(&idx, &reference);
        assert!(!idx.may_meet(0x0, usize::MAX));
    }

    #[test]
    fn merge_interval_matches_sort_and_coalesce_reference() {
        let ref_merge = |parts: &mut Vec<(usize, usize)>, a: usize, b: usize| {
            parts.push((a, b));
            parts.sort_unstable();
            let mut joined: Vec<(usize, usize)> = Vec::with_capacity(parts.len());
            for &(x, y) in parts.iter() {
                match joined.last_mut() {
                    Some(last) if x <= last.1 => last.1 = last.1.max(y),
                    _ => joined.push((x, y)),
                }
            }
            *parts = joined;
        };

        let mut rng = 0x51a7_3c91u32;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng as usize
        };

        for _ in 0..100 {
            let mut fast = Vec::new();
            let mut slow = Vec::new();
            for _ in 0..40 {
                let a = (next() % 64) * 16;
                let b = a + (1 + next() % 8) * 16;
                merge_interval(&mut fast, a, b);
                ref_merge(&mut slow, a, b);
                assert_eq!(fast, slow);
            }
        }
    }

    #[test]
    fn finals_index_concurrent_seqlock_stress() {
        use std::sync::Barrier;
        use std::sync::atomic::AtomicBool;

        const READERS: usize = 4;
        const ITERS: usize = 2_000;
        let idx = FinalsIndex::new();
        idx.insert_replacing(make_final(Class::WcHeap, 0x1000_0000, 0x1010_0000, 0x1000_0000, 1));
        idx.insert_replacing(make_final(Class::Streamed, 0x8000_0000, 0x8010_0000, 0x8000_0000, 2));

        let done = AtomicBool::new(false);
        let expanding_published = AtomicUsize::new(0);
        let start = Barrier::new(READERS + 1);
        let (idx_ref, done_ref, exp_ref, start_ref) = (&idx, &done, &expanding_published, &start);

        std::thread::scope(|s| {
            for r in 0..READERS {
                s.spawn(move || {
                    start_ref.wait();
                    let mut n = 0usize;
                    while !done_ref.load(Acquire) || n < 64 {
                        // Permanent sentinels in both classes remain visible.
                        assert!(idx_ref.in_class(Class::WcHeap, 0x1000_1000));
                        assert!(idx_ref.in_class(Class::Streamed, 0x8000_1000));
                        assert!(!idx_ref.in_class(Class::Streamed, 0x1000_1000));
                        // Inter-heap gap stays clear.
                        assert!(!idx_ref.in_class(Class::WcHeap, 0x7000_0000));
                        assert!(!idx_ref.in_class(Class::Streamed, 0x7000_0000));
                        // Every concurrently inserted range expanding bounds outside
                        // the previous span must never be rejected by `may_meet`.
                        let k = exp_ref.load(Acquire);
                        if k > 0 {
                            let latest = 0x5000_0000 + (k - 1) * 0x2000;
                            assert!(
                                idx_ref.may_meet(latest, latest + 0x1000),
                                "false negative may_meet on newly expanded range {latest:#x}"
                            );
                            assert!(
                                idx_ref.may_meet_class(Class::WcHeap, latest, latest + 0x1000),
                                "false negative may_meet_class on newly expanded range {latest:#x}"
                            );
                        }
                        let _ = idx_ref.may_meet(0x2000_0000 + ((n + r) & 31) * 0x1_0000, 0x2000_1000 + ((n + r) & 31) * 0x1_0000);
                        n += 1;
                    }
                });
            }
            s.spawn(move || {
                start_ref.wait();
                for step in 0..ITERS {
                    // Expand WcHeap upper bound outside the previous published span
                    // on every 4th step while leaving those ranges live.
                    if step % 4 == 0 {
                        let k = step / 4;
                        let base = 0x5000_0000 + k * 0x2000;
                        idx_ref.insert_replacing(make_final(
                            Class::WcHeap,
                            base,
                            base + 0x1000,
                            base,
                            10_000 + k as u64,
                        ));
                        exp_ref.store(k + 1, Release);
                    }
                    let slot = step & 31;
                    let base = 0x2000_0000 + slot * 0x1_0000;
                    if idx_ref.remove_overlapping(base, base + 0x4000).is_empty() {
                        idx_ref.insert_replacing(make_final(
                            Class::WcHeap,
                            base,
                            base + 0x4000,
                            base,
                            10 + step as u64,
                        ));
                    }
                }
                done_ref.store(true, Release);
            });
        });
    }

    #[test]
    fn remove_origin_handles_adjacent_origins_and_classes() {
        let idx = FinalsIndex::new();
        // Adjacent origins and both classes placed tightly in address order:
        // [0x1000..0x2000) Streamed origin=0x1000
        // [0x2000..0x3000), [0x3000..0x4000), [0x4000..0x5000) WcHeap origin=0x2000 (contiguous chunk)
        // [0x5000..0x6000) WcHeap origin=0x5000
        // [0x6000..0x7000) Streamed origin=0x6000
        idx.insert_replacing(make_final(Class::Streamed, 0x1000, 0x2000, 0x1000, 1));
        idx.insert_replacing(make_final(Class::WcHeap, 0x2000, 0x3000, 0x2000, 2));
        idx.insert_replacing(make_final(Class::WcHeap, 0x3000, 0x4000, 0x2000, 3));
        idx.insert_replacing(make_final(Class::WcHeap, 0x4000, 0x5000, 0x2000, 4));
        idx.insert_replacing(make_final(Class::WcHeap, 0x5000, 0x6000, 0x5000, 5));
        idx.insert_replacing(make_final(Class::Streamed, 0x6000, 0x7000, 0x6000, 6));

        // Wrong class at origin 0x2000 must remove nothing.
        assert!(idx.remove_origin(Class::Streamed, 0x2000).is_empty());
        // Absent origin below/between/above existing origins must remove nothing.
        assert!(idx.remove_origin(Class::WcHeap, 0x0800).is_empty());
        assert!(idx.remove_origin(Class::WcHeap, 0x9000).is_empty());

        // Removing (WcHeap, 0x2000) must remove all 3 contiguous entries and leave
        // both adjacent Streamed origins and the adjacent WcHeap origin 0x5000 intact.
        let gone = idx.remove_origin(Class::WcHeap, 0x2000);
        assert_eq!(gone.len(), 3);
        let snap = idx.fast.snapshot().unwrap();
        assert_eq!((snap[Class::WcHeap as usize].count, snap[Class::WcHeap as usize].min, snap[Class::WcHeap as usize].max), (1, 0x5000, 0x6000));
        assert_eq!((snap[Class::Streamed as usize].count, snap[Class::Streamed as usize].min, snap[Class::Streamed as usize].max), (2, 0x1000, 0x7000));
        assert!(!idx.may_meet_class(Class::WcHeap, 0x2000, 0x5000));
        assert!(idx.may_meet_class(Class::WcHeap, 0x5000, 0x6000));

        // Removing the last WcHeap origin resets WcHeap bounds to EMPTY without touching Streamed.
        assert_eq!(idx.remove_origin(Class::WcHeap, 0x5000).len(), 1);
        let snap = idx.fast.snapshot().unwrap();
        assert_eq!((snap[Class::WcHeap as usize].count, snap[Class::WcHeap as usize].min, snap[Class::WcHeap as usize].max), (0, usize::MAX, 0));
        assert_eq!((snap[Class::Streamed as usize].count, snap[Class::Streamed as usize].min, snap[Class::Streamed as usize].max), (2, 0x1000, 0x7000));
    }

    #[test]
    #[ignore = "benchmark"]
    fn benchmark_finals_per_class_vs_monolithic_span() {
        use std::time::Instant;

        let idx = FinalsIndex::new();
        let old: RwLock<BTreeMap<usize, Arc<Final>>> = RwLock::new(BTreeMap::new());
        for i in 0..128usize {
            let wc = make_final(Class::WcHeap, 0x2_0000_0000 + i * 0x20_0000, 0x2_0010_0000 + i * 0x20_0000, 0x2_0000_0000, i as u64 + 1);
            let st = make_final(Class::Streamed, 0x8_0000_0000 + i * 0x20_0000, 0x8_0010_0000 + i * 0x20_0000, 0x8_0000_0000, i as u64 + 200);
            idx.insert_replacing(wc.clone());
            idx.insert_replacing(st.clone());
            let mut g = old.write().unwrap();
            g.insert(wc.start, wc);
            g.insert(st.start, st);
        }
        // Monolithic SPAN covers [0x2_0000_0000, 0x8_0FF0_0000), so graphics/coherent probes in 0x3..0x7 hit FINALS.read().
        let old_span = [0x2_0000_0000usize, 0x8_1000_0000usize];
        let probes = [
            (0x3_1000_0000usize, 0x3_1000_4000usize),
            (0x4_2000_0000usize, 0x4_2000_4000usize),
            (0x5_3000_0000usize, 0x5_3000_4000usize),
            (0x6_4000_0000usize, 0x6_4000_4000usize),
        ];
        let threads = 8usize;
        let iters = 1_000_000usize;

        let t0 = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut hits = 0usize;
                    for i in 0..iters {
                        let (from, to) = probes[i & 3];
                        let ok = from < to
                            && from < old_span[1]
                            && to > old_span[0]
                            && !overlapping(&old.read().unwrap(), from, to).is_empty();
                        hits += usize::from(ok);
                    }
                    std::hint::black_box(hits);
                });
            }
        });
        let old_dt = t0.elapsed();

        let t1 = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    let mut hits = 0usize;
                    for i in 0..iters {
                        let (from, to) = probes[i & 3];
                        let ok = idx.may_meet(from, to) && has_overlapping(&idx.read().map, from, to);
                        hits += usize::from(ok);
                    }
                    std::hint::black_box(hits);
                });
            }
        });
        let new_dt = t1.elapsed();

        eprintln!(
            "8T x {iters} inter-heap finals probes (WcHeap + Streamed active): old(monolithic SPAN + RwLock)={:.2} ms -> new(FinalsIndex per-class seqlock)={:.2} ms, speedup={:.2}x",
            old_dt.as_secs_f64() * 1e3,
            new_dt.as_secs_f64() * 1e3,
            old_dt.as_secs_f64() / new_dt.as_secs_f64(),
        );
    }
}
