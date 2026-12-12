//! Diagnostics: who in the title writes the GPU memory we track, and who
//! binds root views, by call chain, to find the engine code that knows what
//! it writes and how big its buffers are (hooks there could replace finding
//! out after the fact: guards, write watching, snapshots and compares).
//!
//! A guard fault (`crate::watch`) is the first write to a guarded block of
//! view memory since it was copied: its chain is unwound from the faulting
//! context. Memory the kernel write-watches takes no fault, so its writers
//! are unknown; with `LARP_WRITERS=1` ([`observing`]) its blocks are made
//! read-only too after each refresh, only to take that fault and name the
//! writer (`crate::watch::observe`). Chains are kept per reservation
//! (`crate::regions`), and each is logged at least once. A fault names the
//! byte written exactly (the fault's address), so each chain's faults are
//! counted by the creation holding that byte (`crate::bufobj::seen`, either
//! heap), with the buffer object there and what the title's events say of
//! the byte at the fault (inside an open write lock, final, ended by a
//! write of ours, outside any lock, or memory whose locks are not
//! followed); and, since only a block's first write faults, how many
//! faults fell in blocks other creations meet too (their later writers go
//! unseen until a refresh marks the block again). A chain whose nearest
//! frame in the title's image or the layer's module is the layer's is
//! marked: a write of the layer's that tells the write watch nothing.
//! A root view is bound by the title calling the command list
//! (`crate::list`): its chain is the title's frames above our method, taken
//! with `LARP_WRITERS=1` only (a stack walk at each of some thousands of
//! binds a frame, on the recording threads).
//! Addresses are raw; the log's "image mapped base=..." lines turn them into
//! offsets in the title's image.

use std::collections::HashMap;
use std::sync::Mutex;

use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, RtlCaptureStackBackTrace, RtlLookupFunctionEntry, RtlVirtualUnwind, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
    GetModuleHandleW,
};

/// Frames kept per chain.
pub(crate) const DEPTH: usize = 6;

#[derive(Default, Clone, Copy)]
struct Seen {
    count: u64,
    lowest: u64,
    highest: u64,
}

impl Seen {
    fn note(&mut self, address: u64) {
        if self.count == 0 {
            (self.lowest, self.highest) = (address, address);
        }
        self.count += 1;
        self.lowest = self.lowest.min(address);
        self.highest = self.highest.max(address);
    }
}

/// What the written byte was in at a fault, as the title's events say.
const ATS: usize = 5;
const AT_OPEN: usize = 0;
const AT_FINAL: usize = 1;
const AT_OURS: usize = 2;
const AT_OUTSIDE: usize = 3;
const AT_UNTRACKED: usize = 4;
const AT_WORDS: [&str; ATS] = [
    "inside an open write lock",
    "in a final range",
    "in bytes a write of ours ended",
    "outside any open lock",
    "where locks are not followed",
];

/// The block [`crate::watch::observe`] marks read-only.
const BLOCK: usize = 64 * 1024;

/// The faults of one chain into one creation (or into none).
#[derive(Clone, Copy)]
struct Hit {
    count: u64,
    lowest: u64,
    highest: u64,
    at: [u64; ATS],
    /// Of them, into a 64 KiB block that another creation meets too.
    shared: u64,
    /// The buffer object of `crate::bufobj` there at the last fault:
    /// `Some(None)` in the class, `Some(Some(why))` left it.
    object: Option<Option<&'static str>>,
}

/// The faults of one chain into one reservation.
#[derive(Default)]
struct Writes {
    seen: Seen,
    at: [u64; ATS],
    /// Faults into a 64 KiB block that another creation meets too.
    shared: u64,
    /// By the innermost creation holding the written address
    /// (`crate::bufobj::seen`; `None`: in none).
    hits: HashMap<Option<crate::bufobj::seen::Desc>, Hit>,
}

/// By chain and the base of the reservation written (0: in none).
static FAULTS: Mutex<Option<HashMap<([u64; DEPTH], usize), Writes>>> = Mutex::new(None);
/// The chains a report has shown.
static SHOWN: Mutex<Option<std::collections::HashSet<([u64; DEPTH], usize)>>> = Mutex::new(None);

/// `LARP_WRITERS=1`: the first write to each 64 KiB block of
/// write-watched title memory after a refresh took it is named too, as the
/// writes to view memory are. The kernel's write watch stays what the
/// copies go by; the read-only blocks only tell who writes. Each such write
/// costs a fault and each refresh a protection change per block opened
/// since, so a run with it says nothing about frame time. The binders of
/// root views are named with it too ([`view`]).
pub(crate) fn observing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_WRITERS").is_some_and(|v| v == "1"))
}
static VIEWS: Mutex<Option<HashMap<([u64; DEPTH], u8), Seen>>> = Mutex::new(None);
/// Those of them the engine's setters gave no size for (`crate::rootsize`).
static SIZELESS: Mutex<Option<HashMap<([u64; DEPTH], u8), Seen>>> = Mutex::new(None);

/// A guard fault at `at`, from the faulting thread's `context`: unwinds the
/// title's frames from it.
pub(crate) fn fault(context: *const CONTEXT, at: usize) {
    let mut chain = [0u64; DEPTH];
    // SAFETY: the system's context of the faulting thread, copied before use.
    let mut ctx = unsafe { *context };
    for slot in chain.iter_mut() {
        let pc = ctx.Rip;
        if pc == 0 {
            break;
        }
        *slot = pc;
        let mut base = 0u64;
        // SAFETY: plain lookups and an unwind of a copied context; the
        // stack it reads is the faulting thread's own, which is live.
        unsafe {
            let entry = RtlLookupFunctionEntry(pc, &mut base, std::ptr::null_mut());
            if entry.is_null() {
                // A leaf: its return address is on top of the stack.
                ctx.Rip = *(ctx.Rsp as *const u64);
                ctx.Rsp += 8;
            } else {
                let mut data = std::ptr::null_mut();
                let mut frame = 0u64;
                RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, pc, entry, &mut ctx, &mut data, &mut frame, std::ptr::null_mut());
            }
        }
    }
    // What the written byte is in now: the creation holding it, the buffer
    // object there, whether a write lock is open over it. Each lock is
    // taken alone (the guards' is not held: `crate::watch`'s handler lets
    // it go first), as the hooks take them.
    let desc = crate::bufobj::seen::holding(at);
    let object = crate::bufobj::holding(at);
    // An object in the class counts its own write locks; one that left it
    // is a mirrored buffer again, whose locks only the write-combined
    // heap's hooks follow (`crate::wcheap::locked`).
    let class = match &object {
        Some(o) if o.in_class() && o.lock_open() => AT_OPEN,
        Some(o) if o.in_class() => AT_OUTSIDE,
        _ if crate::regions::in_wc_heap(at, 1) => match crate::wcheap::states(&[(at, at + 1)]).first() {
            Some([_, open, _]) if *open > 0 => AT_OPEN,
            Some([fin, _, _]) if *fin > 0 => AT_FINAL,
            Some([_, _, ours]) if *ours > 0 => AT_OURS,
            _ => AT_OUTSIDE,
        },
        _ => AT_UNTRACKED,
    };
    let block = at & !(BLOCK - 1);
    let shared = crate::bufobj::seen::meeting(block, block + BLOCK, 0).1 > 1;
    let state = object.as_ref().map(|o| o.left_words());
    let key = (chain, crate::regions::base_of(at));
    let mut map = FAULTS.lock().unwrap_or_else(|e| e.into_inner());
    let w = map.get_or_insert_with(HashMap::new).entry(key).or_default();
    w.seen.note(at as u64);
    w.at[class] += 1;
    w.shared += u64::from(shared);
    let hit = w
        .hits
        .entry(desc)
        .or_insert(Hit { count: 0, lowest: at as u64, highest: at as u64, at: [0; ATS], shared: 0, object: None });
    hit.count += 1;
    hit.lowest = hit.lowest.min(at as u64);
    hit.highest = hit.highest.max(at as u64);
    hit.at[class] += 1;
    hit.shared += u64::from(shared);
    hit.object = state;
}

/// The layer's frame that made a write, if the chain's nearest frame in
/// the title's image or the layer's module is the layer's (frames in
/// other modules, such as the runtime's copy routines, are passed over):
/// its offset in the layer's module.
fn layers_frame(chain: &[u64; DEPTH]) -> Option<u64> {
    let ours = ours() as u64;
    for &f in chain.iter().take_while(|&&f| f != 0) {
        if module_of(f as usize) as u64 == ours {
            return Some(f - ours);
        }
        if crate::bufobj::rings::in_title(f) != Some(false) {
            return None;
        }
    }
    None
}

/// Counts by what the written byte was in, as the lines print them.
fn at_words(at: &[u64; ATS]) -> String {
    let parts: Vec<String> =
        AT_WORDS.iter().zip(at).filter(|(_, n)| **n > 0).map(|(w, n)| format!("{w} {n}")).collect();
    if parts.is_empty() { "none".to_owned() } else { parts.join(", ") }
}

/// A buffer object's state at the last fault, as the lines print it.
fn object_words(object: Option<Option<&'static str>>) -> String {
    match object {
        None => String::new(),
        Some(None) => " (a buffer object in the class)".to_owned(),
        Some(Some(why)) => format!(" (a buffer object that left the class: {why})"),
    }
}

/// The title bound a root view at `address` (`compute`, root `slot`): the
/// title's frames above ours. `sizeless`: the hooks in the engine's setters
/// are in and none of them stored a size for this address, so the chain
/// leads to a setter not hooked yet. With [`observing`] only: the walk
/// up the stack is made at every bind.
pub(crate) fn view(compute: bool, slot: u32, address: u64, sizeless: bool) {
    if !observing() {
        return;
    }
    let chain = title_chain();
    let key = (chain, (slot as u8) | if compute { 0x80 } else { 0 });
    let mut map = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
    map.get_or_insert_with(HashMap::new).entry(key).or_default().note(address);
    drop(map);
    if sizeless {
        let mut map = SIZELESS.lock().unwrap_or_else(|e| e.into_inner());
        map.get_or_insert_with(HashMap::new).entry(key).or_default().note(address);
    }
}

/// The calling thread's frames outside our module, nearest first: the
/// title's above a method or a detour of ours.
pub(crate) fn title_chain() -> [u64; DEPTH] {
    title_chain_within::<16>()
}

/// [`title_chain`] from the nearest `FRAMES` frames of the stack, ours
/// among them: for asks made deep in the layer.
pub(crate) fn title_chain_within<const FRAMES: usize>() -> [u64; DEPTH] {
    let mut frames = [std::ptr::null_mut(); FRAMES];
    // SAFETY: room for the frames asked for.
    let n = unsafe { RtlCaptureStackBackTrace(1, frames.len() as u32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    let ours = ours();
    let mut chain = [0u64; DEPTH];
    for (slot, &f) in chain.iter_mut().zip(frames[..n as usize].iter().filter(|&&f| module_of(f as usize) != ours)) {
        *slot = f as u64;
    }
    chain
}

/// A chain as the reports print it.
pub(crate) fn chain_text(chain: &[u64; DEPTH]) -> String {
    chain.iter().take_while(|&&f| f != 0).map(|f| format!("{f:#x}")).collect::<Vec<_>>().join(" < ")
}

pub(crate) fn module_of(address: usize) -> usize {
    let mut module = std::ptr::null_mut();
    // SAFETY: a lookup by address that takes no reference.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            address as *const u16,
            &mut module,
        )
    };
    module as usize
}

fn ours() -> usize {
    static OURS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: our own executable's handle.
    *OURS.get_or_init(|| unsafe { GetModuleHandleW(std::ptr::null()) } as usize)
}

/// Logs the chains seen since the last report, most frequent first, then
/// those no report has shown yet, and starts over.
pub(crate) fn report() {
    use crate::bufobj::seen::{Desc, Kind};
    let chain = chain_text;
    let faults = FAULTS.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let total: u64 = faults.values().map(|w| w.seen.count).sum();
    let mut faults: Vec<_> = faults.into_iter().collect();
    faults.sort_by_key(|(_, w)| std::cmp::Reverse(w.seen.count));
    let layers: u64 = faults.iter().filter(|(k, _)| layers_frame(&k.0).is_some()).map(|(_, w)| w.seen.count).sum();
    tracing::debug!(
        "  writers: {total} guard faults in {} chains ({layers} of them by chains whose writing frame is the layer's); \
         the most frequent follow, each with what the written bytes were in at the fault and the creations they lie in \
         (each fault's own address; only the first write to a 64 KiB block after a refresh marked it faults)",
        faults.len()
    );
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    let shown = shown.get_or_insert_with(Default::default);
    for (i, (key, w)) in faults.iter().enumerate() {
        let new = shown.insert(*key);
        if i < 25 || new {
            let s = &w.seen;
            let mut hits: Vec<(&Option<Desc>, &Hit)> = w.hits.iter().collect();
            hits.sort_by_key(|h| std::cmp::Reverse(h.1.count));
            let named: Vec<String> = hits
                .iter()
                .take(3)
                .map(|(d, h)| match d {
                    Some(d) => format!("{}x {}{}", h.count, d.words(), object_words(h.object)),
                    None => format!("{}x in no creation seen, at {:#x}..={:#x}", h.count, h.lowest, h.highest),
                })
                .collect();
            tracing::debug!(
                "  writer {}x in {:#x} at {:#x}..={:#x}: {}{}; at the fault: {}; {} in 64 KiB blocks other creations \
                 meet too; written in {} creations{}: {}{}",
                s.count,
                key.1,
                s.lowest,
                s.highest,
                chain(&key.0),
                match layers_frame(&key.0) {
                    Some(off) => format!(" (the layer's write, at vodka.exe+{off:#x})"),
                    None => String::new(),
                },
                at_words(&w.at),
                w.shared,
                w.hits.keys().filter(|d| d.is_some()).count(),
                if w.hits.contains_key(&None) { " and in none" } else { "" },
                named.join("; "),
                if hits.len() > 3 { format!("; and {} more", hits.len() - 3) } else { String::new() },
            );
        }
    }
    // By what was written: every kind of creation (all but start and size)
    // and the bytes in none, per reservation.
    #[derive(Default)]
    struct Group {
        faults: u64,
        creations: std::collections::HashSet<usize>,
        chains: std::collections::HashSet<[u64; DEPTH]>,
        layers: u64,
        at: [u64; ATS],
        shared: u64,
        len: (usize, usize),
        span: (u64, u64),
        left: std::collections::BTreeMap<&'static str, u64>,
        in_class: u64,
    }
    let mut groups: HashMap<(usize, Option<Kind>), Group> = HashMap::new();
    for ((c, base), w) in &faults {
        let layer = layers_frame(c).is_some();
        for (d, h) in &w.hits {
            let g = groups.entry((*base, d.map(|d| d.kind()))).or_default();
            if g.faults == 0 {
                g.len = (usize::MAX, 0);
                g.span = (u64::MAX, 0);
            }
            g.faults += h.count;
            g.chains.insert(*c);
            g.layers += if layer { h.count } else { 0 };
            for (a, n) in g.at.iter_mut().zip(h.at) {
                *a += n;
            }
            if let Some(d) = d {
                g.creations.insert(d.start);
                g.len = (g.len.0.min(d.len), g.len.1.max(d.len));
            }
            g.span = (g.span.0.min(h.lowest), g.span.1.max(h.highest));
            g.shared += h.shared;
            match h.object {
                Some(Some(why)) => *g.left.entry(why).or_default() += h.count,
                Some(None) => g.in_class += h.count,
                None => {}
            }
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, g)| std::cmp::Reverse(g.faults));
    tracing::debug!(
        "  writers by what they wrote: {} kinds of creation (alike but for start and size) and memory in none, by \
         reservation; each with its faults, creations, writer chains, what the bytes were in at the fault",
        groups.len()
    );
    for ((base, kind), g) in &groups {
        let objects = if g.in_class + g.left.values().sum::<u64>() == 0 {
            String::new()
        } else {
            let left: Vec<String> = g.left.iter().map(|(w, n)| format!("{n} in one that left it by {w}")).collect();
            format!(
                "; buffer objects: {} faults in one in the class{}{}",
                g.in_class,
                if left.is_empty() { "" } else { ", " },
                left.join(", ")
            )
        };
        let what = match kind {
            Some(kind) => format!(
                "{} creations of {}, {}",
                g.creations.len(),
                if g.len.0 == g.len.1 { format!("{} B", g.len.0) } else { format!("{} to {} B", g.len.0, g.len.1) },
                Desc::kind_words(kind)
            ),
            None => "in no creation seen".to_owned(),
        };
        tracing::debug!(
            "  written in {base:#x}: {}x at {:#x}..={:#x}, by {} chains ({} faults by the layer's writes); at the fault: \
             {}; {} in 64 KiB blocks other creations meet too{objects}; {what}",
            g.faults,
            g.span.0,
            g.span.1,
            g.chains.len(),
            g.layers,
            at_words(&g.at),
            g.shared,
        );
    }
    if !observing() {
        return;
    }
    let views = VIEWS.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    let total: u64 = views.values().map(|s| s.count).sum();
    let mut views: Vec<_> = views.into_iter().collect();
    views.sort_by_key(|(_, s)| std::cmp::Reverse(s.count));
    tracing::debug!("  root view binders: {total} binds in {} chains; the most frequent follow", views.len());
    for ((c, slot), s) in views.iter().take(25) {
        let kind = if slot & 0x80 != 0 { "compute" } else { "graphics" };
        tracing::debug!(
            "  binder {}x {kind} slot {} at {:#x}..={:#x}: {}",
            s.count,
            slot & 0x7f,
            s.lowest,
            s.highest,
            chain(c)
        );
    }
    // With the hooks in only: the binds they do not cover.
    let Some(sizeless) = SIZELESS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let total: u64 = sizeless.values().map(|s| s.count).sum();
    let mut sizeless: Vec<_> = sizeless.into_iter().collect();
    sizeless.sort_by_key(|(_, s)| std::cmp::Reverse(s.count));
    tracing::debug!(
        "  root view binders without an engine size: {total} binds in {} chains; the most frequent follow",
        sizeless.len()
    );
    for ((c, slot), s) in sizeless.iter().take(25) {
        let kind = if slot & 0x80 != 0 { "compute" } else { "graphics" };
        tracing::debug!(
            "  sizeless binder {}x {kind} slot {} at {:#x}..={:#x}: {}",
            s.count,
            slot & 0x7f,
            s.lowest,
            s.highest,
            chain(c)
        );
    }
}
