use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

const FIRST_VK: u8 = 0x08;
const LAST_VK: u8 = 0xFE;
const WORD_COUNT: usize = 4;

// Windows/system and multimedia keys may be intercepted by the shell
// or delivered through WM_APPCOMMAND rather than ordinary key messages.
// Ordinary key presses are tracked by window messages. Recheck only cached
// held ordinary keys when polling, so a swallowed key-up cannot leave a
// key stuck indefinitely. A swallowed key-down still relies on focus sync.
const POLLED_SYSTEM_KEYS: [u8; 25] = [
    0x13, 0x2C, 0x5B, 0x5C, 0x5D, 0x5F, 0x7B, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE,
    0xAF, 0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7,
];

static KEY_STATE: [AtomicU64; WORD_COUNT] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

static ACTIVE: AtomicBool = AtomicBool::new(false);
static KEYBOARD_LOCK: Mutex<()> = Mutex::new(());

fn key_bit(vk: u8) -> Option<(usize, u64)> {
    if !(FIRST_VK..=LAST_VK).contains(&vk) || (0x10..=0x12).contains(&vk) {
        return None;
    }

    Some((usize::from(vk) / 64, 1u64 << (vk % 64)))
}

fn load_words(words: &[AtomicU64; WORD_COUNT]) -> [u64; WORD_COUNT] {
    std::array::from_fn(|index| words[index].load(Ordering::Relaxed))
}

// The OS query stays in update_key; this transition is deliberately free of
// Win32 calls so the exact atomic state mutation can be tested without a key
// physically held on the test machine. Callers sharing KEY_STATE hold the lock.
fn apply(words: &[AtomicU64; WORD_COUNT], vk: u8, down: bool, physical_down: bool) -> bool {
    if physical_down != down {
        return false;
    }

    let Some((index, mask)) = key_bit(vk) else {
        return false;
    };

    if down {
        words[index].fetch_or(mask, Ordering::Relaxed);
    } else {
        words[index].fetch_and(!mask, Ordering::Relaxed);
    }

    true
}

fn set_word(words: &mut [u64; WORD_COUNT], vk: u8, down: bool) {
    if let Some((index, mask)) = key_bit(vk) {
        if down {
            words[index] |= mask;
        } else {
            words[index] &= !mask;
        }
    }
}

pub(super) fn held_vks(words: [u64; WORD_COUNT]) -> impl Iterator<Item = u8> {
    (FIRST_VK..=LAST_VK)
        .filter(move |vk| key_bit(*vk).is_some_and(|(index, mask)| words[index] & mask != 0))
}

fn process_is_foreground() -> bool {
    let hwnd = unsafe { wm::GetForegroundWindow() };

    if hwnd.is_null() {
        return false;
    }

    let mut process = 0u32;

    unsafe {
        wm::GetWindowThreadProcessId(hwnd, &mut process);
        process == GetCurrentProcessId()
    }
}

fn window_belongs_to_process(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }

    let mut process = 0u32;

    unsafe {
        wm::GetWindowThreadProcessId(hwnd, &mut process);
        process == GetCurrentProcessId()
    }
}

fn clear_locked() {
    ACTIVE.store(false, Ordering::Release);

    for word in &KEY_STATE {
        word.store(0, Ordering::Relaxed);
    }
}

pub(super) fn focus_lost_if_active() {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }

    let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    clear_locked();
}

fn focus_lost() {
    let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    clear_locked();
}

fn ensure_synced() {
    if ACTIVE.load(Ordering::Acquire) {
        return;
    }

    let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    if ACTIVE.load(Ordering::Acquire) {
        return;
    }

    if !process_is_foreground() {
        clear_locked();
        return;
    }

    // One complete snapshot on startup/focus regain.
    let mut words = [0u64; WORD_COUNT];

    for vk in FIRST_VK..=LAST_VK {
        if key_bit(vk).is_some_and(|_| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0) {
            set_word(&mut words, vk, true);
        }
    }

    for (state, value) in KEY_STATE.iter().zip(words) {
        state.store(value, Ordering::Relaxed);
    }

    ACTIVE.store(true, Ordering::Release);
}

// Reconcile only the cached held ordinary keys. The system keys already
// have their own physical-state polling path.
fn reconcile_released(words: &mut [u64; WORD_COUNT], mut released: impl FnMut(u8) -> bool) {
    for vk in held_vks(*words) {
        if !POLLED_SYSTEM_KEYS.contains(&vk) && released(vk) {
            set_word(words, vk, false);
        }
    }
}

pub(super) fn snapshot() -> [u64; WORD_COUNT] {
    ensure_synced();

    let mut words = load_words(&KEY_STATE);

    reconcile_released(&mut words, |vk| {
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            return false;
        }
        // Only a possible stale release needs the writer lock. Recheck
        // physical state under that lock so a concurrent keydown is not
        // overwritten by an older observation.
        let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if unsafe { GetAsyncKeyState(i32::from(vk)) } < 0 {
            return false;
        }
        apply(&KEY_STATE, vk, false, false);
        true
    });

    // Preserve current state for keys that Windows may consume itself.
    for vk in POLLED_SYSTEM_KEYS {
        let down = unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        set_word(&mut words, vk, down);
    }

    words
}

fn normalize_vk(vk: u8, scan: u8, extended: bool, mapped: u8) -> Option<u8> {
    let normalized = match vk {
        0x10 => {
            if (0xA0..=0xA5).contains(&mapped) {
                mapped
            } else {
                match scan {
                    0x2A => 0xA0,
                    0x36 => 0xA1,
                    _ => return None,
                }
            }
        }
        // Win32's extended-key bit distinguishes right Ctrl/Alt from left.
        // Wine may return a left modifier for an extended scan code.
        0x11 => {
            if extended {
                0xA3
            } else {
                0xA2
            }
        }
        0x12 => {
            if extended {
                0xA5
            } else {
                0xA4
            }
        }
        _ => vk,
    };

    key_bit(normalized).map(|_| normalized)
}

fn message_vk(wparam: usize, lparam: isize) -> Option<u8> {
    let vk = u8::try_from(wparam).ok()?;
    let raw = lparam as u64;

    let scan = ((raw >> 16) & 0xFF) as u8;
    let extended = ((raw >> 24) & 1) != 0;

    let mapped = if vk == 0x10 {
        let scan_code = u32::from(scan) | (if extended { 0xE000 } else { 0 });

        (unsafe { MapVirtualKeyW(scan_code, MAPVK_VSC_TO_VK_EX) }) as u8
    } else {
        0
    };

    normalize_vk(vk, scan, extended, mapped)
}

fn update_key(wparam: usize, lparam: isize, down: bool) {
    let Some(vk) = message_vk(wparam, lparam) else {
        return;
    };

    let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }

    // Ignore synthetic PostMessage key events that do not reflect
    // the actual asynchronous keyboard state. The state transition itself
    // is in apply(), which is covered independently of physical hardware.
    let physical_down = unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
    apply(&KEY_STATE, vk, down, physical_down);
}

pub(super) fn handle_window_message(message: u32, wparam: usize, lparam: isize) {
    match message {
        wm::WM_KEYDOWN | wm::WM_SYSKEYDOWN => {
            update_key(wparam, lparam, true);
        }
        wm::WM_KEYUP | wm::WM_SYSKEYUP => {
            update_key(wparam, lparam, false);
        }
        wm::WM_KILLFOCUS => {
            if !window_belongs_to_process(wparam as HWND) {
                focus_lost();
            }
        }
        wm::WM_ACTIVATE => {
            if (wparam & 0xFFFF) == 0 {
                if !window_belongs_to_process(lparam as HWND) {
                    focus_lost();
                }
            } else {
                ensure_synced();
            }
        }
        wm::WM_ACTIVATEAPP => {
            if wparam == 0 {
                focus_lost();
            } else {
                ensure_synced();
            }
        }
        wm::WM_SETFOCUS => ensure_synced(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_domain_matches_legacy_poll() {
        assert!(key_bit(0x08).is_some());
        assert!(key_bit(0xFE).is_some());
        assert!(key_bit(0x07).is_none());
        assert!(key_bit(0xFF).is_none());

        for vk in 0x10..=0x12 {
            assert!(key_bit(vk).is_none());
        }

        for vk in 0xA0..=0xA5 {
            assert!(key_bit(vk).is_some());
        }
    }

    #[test]
    fn bitset_updates_are_idempotent_and_ordered() {
        let mut words = [0u64; WORD_COUNT];

        set_word(&mut words, 0x5A, true);
        set_word(&mut words, 0x41, true);
        set_word(&mut words, 0xA2, true);
        set_word(&mut words, 0x5A, true);

        assert_eq!(held_vks(words).collect::<Vec<_>>(), vec![0x41, 0x5A, 0xA2]);

        set_word(&mut words, 0x5A, false);

        assert_eq!(held_vks(words).collect::<Vec<_>>(), vec![0x41, 0xA2]);
    }

    #[test]
    fn generic_modifiers_resolve_to_left_and_right_keys() {
        assert_eq!(normalize_vk(0x10, 0x2A, false, 0), Some(0xA0));
        assert_eq!(normalize_vk(0x10, 0x36, false, 0), Some(0xA1));
        assert_eq!(normalize_vk(0x11, 0x1D, false, 0), Some(0xA2));
        assert_eq!(normalize_vk(0x11, 0x1D, true, 0), Some(0xA3));
        assert_eq!(normalize_vk(0x12, 0x38, false, 0), Some(0xA4));
        assert_eq!(normalize_vk(0x12, 0x38, true, 0), Some(0xA5));
    }

    #[test]
    fn extended_flag_overrides_inconsistent_ctrl_alt_mapping() {
        for (vk, scan, left, right) in [(0x11, 0x1D, 0xA2, 0xA3), (0x12, 0x38, 0xA4, 0xA5)] {
            for mapped in [0, left, right, 0xA0, 0xA5, 0xFF] {
                assert_eq!(normalize_vk(vk, scan, false, mapped), Some(left));
                assert_eq!(normalize_vk(vk, scan, true, mapped), Some(right));
            }
        }
    }

    #[test]
    fn message_vk_resolves_extended_right_control_and_alt() {
        let right_control = ((0x1Du64 << 16) | (1 << 24)) as isize;
        let right_alt = ((0x38u64 << 16) | (1 << 24)) as isize;

        assert_eq!(message_vk(0x11, right_control), Some(0xA3));
        assert_eq!(message_vk(0x12, right_alt), Some(0xA5));
    }

    #[test]
    fn apply_tracks_keydown_then_keyup_in_the_atomic_bitset() {
        let words: [AtomicU64; WORD_COUNT] = std::array::from_fn(|_| AtomicU64::new(0));

        assert!(apply(&words, 0x41, true, true));
        assert_eq!(held_vks(load_words(&words)).collect::<Vec<_>>(), vec![0x41]);

        assert!(apply(&words, 0x41, false, false));
        assert_eq!(held_vks(load_words(&words)).count(), 0);
    }

    #[test]
    fn apply_rejects_events_that_disagree_with_physical_key_state() {
        let words: [AtomicU64; WORD_COUNT] = std::array::from_fn(|_| AtomicU64::new(0));

        assert!(!apply(&words, 0x41, true, false));
        assert!(!apply(&words, 0x41, false, true));
        assert_eq!(held_vks(load_words(&words)).count(), 0);
    }

    #[test]
    fn all_virtual_key_transitions_preserve_other_keys() {
        let words: [AtomicU64; WORD_COUNT] = std::array::from_fn(|_| AtomicU64::new(0));
        let expected: Vec<u8> = (0x08..=0xFE)
            .filter(|vk| !(0x10..=0x12).contains(vk))
            .collect();
        assert_eq!(expected.len(), 244);
        for vk in 0..=u8::MAX {
            assert_eq!(apply(&words, vk, true, true), expected.contains(&vk));
        }
        assert_eq!(held_vks(load_words(&words)).collect::<Vec<_>>(), expected);
        for &vk in &expected {
            assert!(!apply(&words, vk, false, true));
        }
        assert_eq!(held_vks(load_words(&words)).collect::<Vec<_>>(), expected);
        for (index, &vk) in expected.iter().enumerate() {
            assert!(apply(&words, vk, false, false));
            assert_eq!(
                held_vks(load_words(&words)).collect::<Vec<_>>(),
                expected[index + 1..]
            );
        }
    }

    #[test]
    fn mismatched_events_do_not_change_a_held_key_or_its_neighbors() {
        let words: [AtomicU64; WORD_COUNT] = std::array::from_fn(|_| AtomicU64::new(0));
        for vk in [0x3F, 0x40, 0x7F, 0x80, 0xBF, 0xC0, 0xFE] {
            assert!(apply(&words, vk, true, true));
        }
        let before = load_words(&words);
        for vk in [0x3F, 0x40, 0x7F, 0x80, 0xBF, 0xC0, 0xFE] {
            assert!(!apply(&words, vk, false, true));
            assert_eq!(load_words(&words), before);
        }
        for vk in [0x3E, 0x41, 0x7E, 0x81, 0xBE, 0xC1, 0xFD] {
            assert!(!apply(&words, vk, true, false));
            assert_eq!(load_words(&words), before);
        }
    }

    #[test]
    fn reconcile_only_queries_cached_ordinary_keys_and_removes_released_ones() {
        let mut words = [0; WORD_COUNT];
        for vk in [0x41, 0x42, 0x5B, 0x87] {
            set_word(&mut words, vk, true);
        }
        let mut queried = Vec::new();
        reconcile_released(&mut words, |vk| {
            queried.push(vk);
            vk == 0x42 || vk == 0x87
        });
        assert_eq!(queried, [0x41, 0x42, 0x87]);
        assert_eq!(held_vks(words).collect::<Vec<_>>(), [0x41, 0x5B]);
        reconcile_released(&mut [0; WORD_COUNT], |_| {
            panic!("empty cache must not query")
        });
    }

    #[test]
    fn focus_lost_if_active_clears_held_state() {
        {
            let _guard = KEYBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            clear_locked();
            let (index, mask) = key_bit(0x41).expect("A is in the polled key domain");
            KEY_STATE[index].store(mask, Ordering::Relaxed);
            ACTIVE.store(true, Ordering::Release);
        }

        focus_lost_if_active();

        assert!(!ACTIVE.load(Ordering::Acquire));
        assert_eq!(load_words(&KEY_STATE), [0; WORD_COUNT]);
    }

    #[test]
    fn system_fallback_keys_are_supported() {
        assert!(POLLED_SYSTEM_KEYS.iter().all(|vk| key_bit(*vk).is_some()));
    }

    #[test]
    fn cleared_bitset_has_no_held_keys() {
        let mut words = [u64::MAX; WORD_COUNT];
        words.fill(0);

        assert_eq!(held_vks(words).count(), 0);
    }
}
