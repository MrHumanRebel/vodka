//! Bounded per-thread lookup adapted from Bud-Open (LarpCity #1279,
//! 1b3a83d589b9) via ka1qux/clancy-larp 072268e50d1a. Opt in with
//! `LARP_TEXTURE_AT_CACHE=1`.
//!
//! Only [`super::PLACED_TEXTURES`] qualifies. Its first reference stays in
//! the append-only table for the run. We borrow that same identity, without
//! keeping a host texture, a view, an alias decision or a new reference.
//! If the table ever evicts entries this cache must be invalidated too.

use std::cell::RefCell;
use std::sync::OnceLock;

use super::This;
use crate::host::FastMap;

fn requested(raw: Option<&str>) -> bool {
    raw.is_some_and(|raw| {
        let s = raw.trim();
        s == "1" || s.eq_ignore_ascii_case("on") || s.eq_ignore_ascii_case("true")
    })
}

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| requested(std::env::var("LARP_TEXTURE_AT_CACHE").ok().as_deref()))
}

type Entries = FastMap<(u64, [u32; 14]), This>;
const LIMIT: usize = 16_384;

thread_local! {
    static LOCAL: RefCell<Entries> = RefCell::new(Entries::default());
}

pub(super) fn lookup(
    address: u64,
    key: &[u32; 14],
    table: impl FnOnce(u64, &[u32; 14]) -> Option<This>,
) -> Option<This> {
    // If thread-local storage is being torn down, use the shared table alone.
    if let Ok(Some(found)) = LOCAL.try_with(|map| map.borrow().get(&(address, *key)).copied()) {
        return Some(found);
    }
    // Drop the borrow before going through the driver and creation callbacks.
    // Publish only once all initialization under the table lock has finished.
    let found = table(address, key)?;
    if !found.is_null() {
        let _ = LOCAL.try_with(|map| {
            let mut map = map.borrow_mut();
            if map.len() >= LIMIT {
                map.clear();
            }
            map.insert((address, *key), found);
        });
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource::placed_desc_key;

    #[test]
    fn explicit_opt_in_only() {
        for off in [
            None,
            Some(""),
            Some("off"),
            Some("0"),
            Some("false"),
            Some("typo"),
        ] {
            assert!(!requested(off));
        }
        for on in [" 1 ", "ON", "True"] {
            assert!(requested(Some(on)));
        }
    }

    #[test]
    fn canonical_hits_retry_failures_and_distinguish_address_and_description() {
        // Use a fresh TLS lifetime for synthetic identities that must never
        // escape into another test. No pointer in these tests is dereferenced.
        std::thread::spawn(|| {
            let first: This = std::ptr::without_provenance(0x1000);
            let other: This = std::ptr::without_provenance(0x2000);
            let mut desc = [3; 14];
            let key = placed_desc_key(&desc);
            assert_eq!(lookup(7, &key, |_, _| None), None);
            assert_eq!(
                lookup(7, &key, |_, _| Some(std::ptr::null())),
                Some(std::ptr::null())
            );
            assert_eq!(lookup(7, &key, |_, _| Some(first)), Some(first));
            desc[1] = 8;
            desc[13] = 9;
            assert_eq!(
                lookup(7, &placed_desc_key(&desc), |_, _| unreachable!()),
                Some(first)
            );
            assert_eq!(lookup(8, &key, |_, _| Some(other)), Some(other));
            desc[2] += 1;
            assert_eq!(
                lookup(7, &placed_desc_key(&desc), |_, _| Some(other)),
                Some(other)
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn misses_allow_nested_lookup_and_remain_bounded() {
        std::thread::spawn(|| {
            let key = [0; 14];
            let id: This = std::ptr::without_provenance(0x1000);
            let nested = lookup(1, &key, |_, _| lookup(2, &key, |_, _| Some(id)));
            assert_eq!(nested, Some(id));
            for addr in 3..=LIMIT as u64 {
                assert_eq!(lookup(addr, &key, |_, _| Some(id)), Some(id));
            }
            LOCAL.with(|map| assert_eq!(map.borrow().len(), LIMIT));
            assert_eq!(lookup(0, &key, |_, _| Some(id)), Some(id));
            LOCAL.with(|map| assert_eq!(map.borrow().len(), 1));
            assert_eq!(lookup(1, &key, |_, _| None), None);
        })
        .join()
        .unwrap();
    }
}
