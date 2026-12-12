//! Copies of small taken buffers (buffers of the title's write-combined heap
//! the GPU owns, `crate::regions::in_taken`) outside the alias pool, each a
//! slot of a buffer in the card's memory shared with other such copies.
//!
//! Each such copy was a buffer of 64 KiB at least, placed with others
//! (`crate::ownedslab`) or committed. On a 6 GB laptop 3,285 copies of
//! 27.7 MB of title buffers (most of them 4,096 and 1,040 bytes) held
//! 220 MB of the card's memory (LarpCity PR #5696, `2d383e4d`). A copy of
//! [`MOST`] bytes or less now takes a slot of its length on [`ALIGN`] bytes
//! in a buffer of [`CHUNK`] bytes; the copy names the slot's place in it
//! (`crate::shadow::Shadow`'s base), so its views, copies and addresses lie
//! in the slot.
//!
//! **Zeroed.** No CPU maps these buffers, so a slot is never given twice: a
//! buffer is made zeroed, as a copy's own buffer was, slots are cut from its
//! end, and a new buffer is made when one does not fit. Each copy holds its
//! buffer, so a buffer goes with the last copy in it, after the card is
//! done with that copy.
//!
//! **What buffers keep.** A copy that lives on keeps its whole buffer. So,
//! as `crate::ownedslab` does, the bytes of the slots alive and of the
//! buffers they keep are counted, and a buffer is made only while the
//! buffers kept, with it, stay within twice the slots alive and [`SLACK`]
//! ([`may_grow`]); past that a copy takes a buffer of its own as before.
//!
//! **Alignment.** [`ALIGN`] is a multiple of 256 (a constant view's
//! offset) and of 12 and 16 (typed views of three and four 32-bit
//! components, whose first element is the offset over the element's
//! bytes).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

/// The largest copy given a slot.
pub(crate) const MOST: u64 = 32 << 10;
/// A slot's place and width are multiples of this.
pub(crate) const ALIGN: u64 = 768;
/// The bytes of a shared buffer.
const CHUNK: u64 = 4 << 20;
/// What the buffers kept may hold past twice the slots alive.
const SLACK: u64 = 16 << 20;

/// The bytes of slots alive, and of the buffers that hold them (with the
/// one cut from now).
static LIVE: AtomicU64 = AtomicU64::new(0);
static KEPT: AtomicU64 = AtomicU64::new(0);

/// A slot's width for a copy of `len` bytes.
pub(crate) fn width(len: u64) -> u64 {
    len.max(1).next_multiple_of(ALIGN)
}

/// Whether another buffer may be made: the buffers kept, with it, within
/// twice the slots alive and [`SLACK`].
fn may_grow(live: u64, kept: u64) -> bool {
    kept + CHUNK <= live.saturating_mul(2) + SLACK
}

/// A buffer's share of [`KEPT`], given back when the last slot cut from it
/// and its turn as the one cut from are over.
struct Kept;

impl Drop for Kept {
    fn drop(&mut self) {
        KEPT.fetch_sub(CHUNK, Relaxed);
    }
}

struct Current {
    buffer: ID3D12Resource,
    /// The first byte not cut yet.
    next: u64,
    kept: Arc<Kept>,
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Current {}

static CURRENT: Mutex<Option<Current>> = Mutex::new(None);

/// A copy's slot: its place and width in its buffer; its bytes leave the
/// count of slots alive when it goes.
pub(crate) struct Slot {
    at: u64,
    width: u64,
    _kept: Arc<Kept>,
}

impl Slot {
    /// The slot's place in its buffer.
    pub(crate) fn at(&self) -> u64 {
        self.at
    }

    /// The slot's bytes.
    pub(crate) fn width(&self) -> u64 {
        self.width
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        LIVE.fetch_sub(self.width, Relaxed);
    }
}

/// A slot for a copy of `len` bytes ([`MOST`] at most), zeroed, and its
/// buffer. `None` where it does not fit and no buffer may or can be made
/// (`make`, given the bytes to make: a zeroed buffer in the card's memory
/// shaders may write).
pub(crate) fn take(len: u64, make: impl FnOnce(u64) -> Option<ID3D12Resource>) -> Option<(Slot, ID3D12Resource)> {
    if len > MOST {
        return None;
    }
    let width = width(len);
    let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if current.as_ref().is_none_or(|c| c.next + width > CHUNK) {
        if !may_grow(LIVE.load(Relaxed), KEPT.load(Relaxed)) {
            return None;
        }
        let buffer = make(CHUNK)?;
        KEPT.fetch_add(CHUNK, Relaxed);
        *current = Some(Current { buffer, next: 0, kept: Arc::new(Kept) });
    }
    let c = current.as_mut()?;
    let at = c.next;
    c.next += width;
    LIVE.fetch_add(width, Relaxed);
    Some((Slot { at, width, _kept: c.kept.clone() }, c.buffer.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slots_width_is_on_constant_and_typed_view_offsets() {
        for len in [1, 4, 32, 324, 1040, 4096, MOST] {
            let w = width(len);
            assert!(w >= len);
            assert!(w.is_multiple_of(256) && w.is_multiple_of(12) && w.is_multiple_of(16), "{len}: {w}");
        }
        assert_eq!(width(4096), 4608);
        assert_eq!(width(1040), 1536);
        assert_eq!(width(0), ALIGN);
        // Copies past the most are not given a slot.
        assert!(take(MOST + 1, |_| None).is_none());
    }

    #[test]
    fn buffers_kept_stay_within_twice_the_slots_alive_and_the_slack() {
        assert!(may_grow(0, 0));
        assert!(may_grow(0, SLACK - CHUNK));
        assert!(!may_grow(0, SLACK));
        assert!(may_grow(8 << 20, SLACK + (16 << 20) - CHUNK));
        assert!(!may_grow(8 << 20, SLACK + (16 << 20)));
    }
}
