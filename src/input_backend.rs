/*! Backend input abstraction.

This module defines the common API for all input backends.
*/

use crate::action::{ KeySym, Modifier };
use crate::keyboard::{ KeyCode, KeyStateId };
use crate::keycodes;

#[derive(Debug)]
pub enum BackendError {
    NotAvailable,
    NotActive,
    Io(std::io::Error),
}

#[derive(Clone)]
pub enum SubmittedAction {
    /// A collection of keycodes that were pressed
    VirtualKeyboard(Vec<KeyCode>),
    IMService,
    Keysym(Vec<KeySym>),
}

pub enum SubmitData<'a> {
    Text(&'a std::ffi::CString),
    Erase,
    Keycodes,
}

pub trait InputBackend {
    fn name(&self) -> &'static str;
    fn is_available(&self) -> bool;
    fn is_active(&self) -> bool;
    fn has_virtual_keyboard(&self) -> bool { false }
    /// Backend-specific handling for backends without a virtual keyboard
    /// (e.g. KDE Plasma input-method without virtual keyboard).
    fn needs_client_repeat(&self) -> bool { false }
    fn press_without_virtual_keyboard(
        &mut self,
        _data: SubmitData,
        _keycodes: &[KeyCode],
        _keysyms: &[KeySym],
        _modifiers: &[(KeyStateId, Modifier)],
        _time: u32,
    ) -> SubmittedAction {
        SubmittedAction::IMService
    }
    /// Attempt to send a keysym directly (uinput backend).
    /// Returns true if the keysym was sent successfully.
    fn try_send_keysym(
        &mut self,
        _keysyms: &[KeySym],
        _modifiers: &[(KeyStateId, Modifier)],
        _time: u32,
    ) -> bool {
        false
    }
    /// Release handling for a virtual-keyboard-style submission.
    fn release_virtual_keyboard(&mut self, _keycodes: &[KeyCode], _time: u32) {}
    fn commit_string(&mut self, text: &str) -> Result<(), BackendError>;
    fn send_key(&mut self, keycode: u32, pressed: bool, time: u32) -> Result<(), BackendError>;
    fn send_keysym(&mut self, sym: u32, pressed: bool, modifiers: u32, time: u32) -> Result<(), BackendError>;
    fn set_modifiers(&mut self, depressed: u32) -> Result<(), BackendError>;
    fn update_keymap(&mut self, _keymap: &crate::vkeyboard::c::KeyMap) {}
    fn deactivate(&mut self);
}

/// Squeekboard internally works with XKB keycodes, which are offset from
/// Linux evdev keycodes (as defined in `<linux/input-event-codes.h>`) by 8.
/// Backends that communicate directly with the kernel input subsystem (uinput)
/// must convert back to the raw evdev keycode.
pub const XKB_KEYCODE_OFFSET: u32 = 8;

/// Modifier bit for Shift (matches submission.rs convention: 0x01 = Shift).
pub const MODIFIER_SHIFT: u32 = 0x01;

/// Maps each XKB modifier bit to its corresponding evdev keycode.
/// These are already evdev keycodes; **no** XKB offset conversion is needed.
/// The bit definitions follow the XKB modifier convention used by the
/// submission system (see `submission.rs::update_modifiers`):
///   0x01 = Shift, 0x04 = Control, 0x08 = Mod1 (Alt), 0x40 = Mod4 (Meta)
pub const MODIFIER_KEYS: [(u32, u32); 4] = [
    (0x01, keycodes::KEY_LEFTSHIFT), // Shift
    (0x04, keycodes::KEY_LEFTCTRL),  // Control
    (0x08, keycodes::KEY_LEFTALT),   // Alt / Mod1
    (0x40, keycodes::KEY_LEFTMETA),  // Meta / Mod4
];

/// Evdev keycodes for lowercase letters in QWERTY order (a=0, b=1, ..., z=25).
/// These are raw evdev keycodes from `<linux/input-event-codes.h>`.
const LOWERCASE_KEYCODES: [u32; 26] = [
    30,  // a → KEY_A
    48,  // b → KEY_B
    46,  // c → KEY_C
    32,  // d → KEY_D
    18,  // e → KEY_E
    33,  // f → KEY_F
    34,  // g → KEY_G
    35,  // h → KEY_H
    23,  // i → KEY_I
    36,  // j → KEY_J
    37,  // k → KEY_K
    38,  // l → KEY_L
    50,  // m → KEY_M
    49,  // n → KEY_N
    24,  // o → KEY_O
    25,  // p → KEY_P
    16,  // q → KEY_Q
    19,  // r → KEY_R
    31,  // s → KEY_S
    20,  // t → KEY_T
    22,  // u → KEY_U
    47,  // v → KEY_V
    17,  // w → KEY_W
    45,  // x → KEY_X
    21,  // y → KEY_Y
    44,  // z → KEY_Z
];

/// Evdev keycodes for digits 0-9.
const DIGIT_KEYCODES: [u32; 10] = [
    11,  // 0 → KEY_0
    2,   // 1 → KEY_1
    3,   // 2 → KEY_2
    4,   // 3 → KEY_3
    5,   // 4 → KEY_4
    6,   // 5 → KEY_5
    7,   // 6 → KEY_6
    8,   // 7 → KEY_7
    9,   // 8 → KEY_8
    10,  // 9 → KEY_9
];

/// Map common keysyms to evdev keycodes (Linux input event codes).
/// Used as a fallback for modifier combinations, where the keysym
/// request's modifiers are ignored by some compositors (e.g. KWin).
pub fn keysym_to_evdev(sym: &str) -> Option<u32> {
    if sym.len() == 1 {
        let c = sym.chars().next().unwrap();
        if c.is_ascii_lowercase() {
            // Use correct QWERTY evdev keycodes from LOWERCASE_KEYCODES (not contiguous math)
            return Some(LOWERCASE_KEYCODES[(c as usize) - ('a' as usize)]);
        }
        if c.is_ascii_uppercase() {
            return Some(LOWERCASE_KEYCODES[(c.to_ascii_lowercase() as usize) - ('a' as usize)]);
        }
        if c.is_ascii_digit() {
            // KEY_1..KEY_9, KEY_0 (use correct DIGIT_KEYCODES array)
            let d = (c as usize) - ('0' as usize);
            return Some(DIGIT_KEYCODES[d]);
        }
    }
    match sym {
        "Return" | "Enter" => Some(28),
        "BackSpace" => Some(14),
        "Tab" => Some(15),
        "Escape" | "Esc" => Some(1),
        "space" | "Space" => Some(57),
        "Left" => Some(105),
        "Right" => Some(106),
        "Up" => Some(103),
        "Down" => Some(108),
        "Home" => Some(102),
        "End" => Some(107),
        "Page_Up" | "Prior" => Some(104),
        "Page_Down" | "Next" => Some(109),
        "Delete" => Some(111),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_xkb_to_evdev_conversion() {
        // KEY_A in evdev is 30; the corresponding XKB keycode is 38.
        let xkb_keycode = keycodes::KEY_A + XKB_KEYCODE_OFFSET;
        let evdev_keycode = xkb_keycode.saturating_sub(XKB_KEYCODE_OFFSET);
        assert_eq!(evdev_keycode, keycodes::KEY_A);
        assert_eq!(evdev_keycode, 30);
    }

    #[test]
    fn test_xkb_to_evdev_saturate_at_zero() {
        // An XKB keycode smaller than the offset should saturate to 0.
        let evdev_keycode = XKB_KEYCODE_OFFSET.saturating_sub(8);
        assert_eq!(evdev_keycode, 0);
    }

    #[test]
    fn test_xkb_to_evdev_for_other_keys() {
        // KEY_ENTER = 28 (evdev); XKB keycode = 36.
        let xkb = keycodes::KEY_ENTER + XKB_KEYCODE_OFFSET;
        assert_eq!(xkb.saturating_sub(XKB_KEYCODE_OFFSET), keycodes::KEY_ENTER);
        // KEY_LEFTSHIFT = 42 (evdev); XKB keycode = 50.
        let xkb = keycodes::KEY_LEFTSHIFT + XKB_KEYCODE_OFFSET;
        assert_eq!(xkb.saturating_sub(XKB_KEYCODE_OFFSET), keycodes::KEY_LEFTSHIFT);
    }

    #[test]
    fn test_modifier_keycode_values() {
        // Verify that the modifier keycodes are the correct evdev values,
        // matching <linux/input-event-codes.h>.
        assert_eq!(keycodes::KEY_LEFTSHIFT, 42);
        assert_eq!(keycodes::KEY_LEFTCTRL, 29);
        assert_eq!(keycodes::KEY_LEFTALT, 56);
        assert_eq!(keycodes::KEY_LEFTMETA, 125);
    }

    #[test]
    fn test_modifier_bits_mapping() {
        // Verify that the XKB modifier bits match the submission system's
        // expectations (see submission.rs::update_modifiers).
        assert_eq!(MODIFIER_KEYS[0].0, 0x01); // Shift
        assert_eq!(MODIFIER_KEYS[1].0, 0x04); // Control
        assert_eq!(MODIFIER_KEYS[2].0, 0x08); // Alt / Mod1
        assert_eq!(MODIFIER_KEYS[3].0, 0x40); // Meta / Mod4
    }
}