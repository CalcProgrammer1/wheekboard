/*! Backend input abstraction. */

use crate::action::{ KeySym, Modifier };
use crate::keycodes;
use crate::keyboard::{ KeyCode, KeyStateId };
use std::ffi::CString;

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
    Text(&'a CString),
    Erase,
    Keycodes,
}

pub trait KeyboardInputBackend {
    fn name(&self) -> &'static str;
    fn is_available(&self) -> bool;
    fn is_active(&self) -> bool;
    fn has_virtual_keyboard(&self) -> bool { false }
    /// Backend-specific handling for backends without a virtual keyboard
    /// (e.g. KDE Plasma input-method without virtual keyboard).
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

extern "C" {
    fn uinput_create_device() -> i32;
    fn uinput_send_key(fd: i32, code: u32, state: u32);
    fn uinput_destroy(fd: i32);
}

/// Squeekboard internally works with XKB keycodes, which are offset from
/// Linux evdev keycodes (as defined in `<linux/input-event-codes.h>`) by 8.
/// Backends that communicate directly with the kernel input subsystem (uinput)
/// must convert back to the raw evdev keycode.
const XKB_KEYCODE_OFFSET: u32 = 8;

/// Maps each XKB modifier bit to its corresponding evdev keycode.
/// These are already evdev keycodes; **no** XKB offset conversion is needed.
/// The bit definitions follow the XKB modifier convention used by the
/// submission system (see `submission.rs::update_modifiers`):
///   0x01 = Shift, 0x04 = Control, 0x08 = Mod1 (Alt), 0x40 = Mod4 (Meta)
const MODIFIER_KEYS: [(u32, u32); 4] = [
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

/// Modifier bit for Shift (matches submission.rs convention: 0x01 = Shift).
const MODIFIER_SHIFT: u32 = 0x01;

/// Convert an XKB keysym value to an evdev keycode plus any required modifier.
/// Returns `Some((keycode, modifier_mask))` where `modifier_mask` indicates
/// which modifier keys (e.g. Shift) must be held to produce this keysym.
/// Returns `None` if the keysym has no direct evdev keycode mapping.
fn keysym_to_evdev_keycode_and_modifier(sym: u32) -> Option<(u32, u32)> {
    // Lowercase letters: no modifier needed
    if (0x61..=0x7A).contains(&sym) {
        let idx = (sym - 0x61) as usize;
        return Some((LOWERCASE_KEYCODES[idx], 0));
    }
    // Uppercase letters: Shift needed
    if (0x41..=0x5A).contains(&sym) {
        let idx = (sym - 0x41) as usize;
        return Some((LOWERCASE_KEYCODES[idx], MODIFIER_SHIFT));
    }
    // Digits: no modifier needed
    if (0x30..=0x39).contains(&sym) {
        let idx = (sym - 0x30) as usize;
        return Some((DIGIT_KEYCODES[idx], 0));
    }
    // Shifted number-row symbols: Shift + corresponding digit key
    match sym {
        0x21 => Some((DIGIT_KEYCODES[1], MODIFIER_SHIFT)),   // ! → KEY_1 + Shift
        0x40 => Some((DIGIT_KEYCODES[2], MODIFIER_SHIFT)),   // @ → KEY_2 + Shift
        0x23 => Some((DIGIT_KEYCODES[3], MODIFIER_SHIFT)),   // # → KEY_3 + Shift
        0x24 => Some((DIGIT_KEYCODES[4], MODIFIER_SHIFT)),   // $ → KEY_4 + Shift
        0x25 => Some((DIGIT_KEYCODES[5], MODIFIER_SHIFT)),   // % → KEY_5 + Shift
        0x5E => Some((DIGIT_KEYCODES[6], MODIFIER_SHIFT)),   // ^ → KEY_6 + Shift
        0x26 => Some((DIGIT_KEYCODES[7], MODIFIER_SHIFT)),   // & → KEY_7 + Shift
        0x2A => Some((DIGIT_KEYCODES[8], MODIFIER_SHIFT)),   // * → KEY_8 + Shift
        0x28 => Some((DIGIT_KEYCODES[9], MODIFIER_SHIFT)),   // ( → KEY_9 + Shift
        0x29 => Some((DIGIT_KEYCODES[0], MODIFIER_SHIFT)),   // ) → KEY_0 + Shift
        // Other shifted symbols
        0x5F => Some((12, MODIFIER_SHIFT)),   // _ → KEY_MINUS + Shift
        0x2B => Some((13, MODIFIER_SHIFT)),   // + → KEY_EQUAL + Shift
        0x7B => Some((26, MODIFIER_SHIFT)),   // { → KEY_LEFTBRACE + Shift
        0x7D => Some((27, MODIFIER_SHIFT)),   // } → KEY_RIGHTBRACE + Shift
        0x7C => Some((43, MODIFIER_SHIFT)),   // | → KEY_BACKSLASH + Shift
        0x3A => Some((39, MODIFIER_SHIFT)),   // : → KEY_SEMICOLON + Shift
        0x22 => Some((40, MODIFIER_SHIFT)),   // " → KEY_APOSTROPHE + Shift
        0x7E => Some((41, MODIFIER_SHIFT)),   // ~ → KEY_GRAVE + Shift
        0x3C => Some((51, MODIFIER_SHIFT)),   // < → KEY_COMMA + Shift
        0x3E => Some((52, MODIFIER_SHIFT)),   // > → KEY_DOT + Shift
        0x3F => Some((53, MODIFIER_SHIFT)),   // ? → KEY_SLASH + Shift
        // Unshifted punctuation: no modifier needed
        0x2D => Some((12, 0)),    // - → KEY_MINUS
        0x3D => Some((13, 0)),    // = → KEY_EQUAL
        0x5B => Some((26, 0)),    // [ → KEY_LEFTBRACE
        0x5D => Some((27, 0)),    // ] → KEY_RIGHTBRACE
        0x5C => Some((43, 0)),    // \ → KEY_BACKSLASH
        0x3B => Some((39, 0)),    // ; → KEY_SEMICOLON
        0x27 => Some((40, 0)),    // ' → KEY_APOSTROPHE
        0x60 => Some((41, 0)),    // ` → KEY_GRAVE
        0x2C => Some((51, 0)),    // , → KEY_COMMA
        0x2E => Some((52, 0)),    // . → KEY_DOT
        0x2F => Some((53, 0)),    // / → KEY_SLASH
        0x20 => Some((57, 0)),    // space → KEY_SPACE
        // Special keys
        0x000D | 0xFF0D => Some((28, 0)),   // Return / Enter → KEY_ENTER
        0xFF08 => Some((14, 0)),            // BackSpace → KEY_BACKSPACE
        0xFF09 => Some((15, 0)),            // Tab → KEY_TAB
        0xFF1B => Some((1, 0)),             // Escape → KEY_ESC
        0xFF51 => Some((105, 0)),           // Left → KEY_LEFT
        0xFF53 => Some((106, 0)),           // Right → KEY_RIGHT
        0xFF52 => Some((103, 0)),           // Up → KEY_UP
        0xFF54 => Some((108, 0)),           // Down → KEY_DOWN
        0xFF50 => Some((102, 0)),           // Home → KEY_HOME
        0xFF57 => Some((107, 0)),           // End → KEY_END
        0xFF55 => Some((104, 0)),           // Page_Up → KEY_PAGEUP
        0xFF56 => Some((109, 0)),           // Page_Down → KEY_PAGEDOWN
        0xFFFF => Some((111, 0)),           // Delete → KEY_DELETE
        _ => None,
    }
}

pub struct UinputKeyboardBackend {
    fd: i32,
    /// Bitmask of currently depressed modifiers (XKB modifier bits).
    /// Used to only emit key events for modifiers whose state changed.
    modifier_bits: u32,
}

impl UinputKeyboardBackend {
    pub fn new() -> Self {
        let fd = unsafe { uinput_create_device() };
        Self {
            fd,
            modifier_bits: 0,
        }
    }
}

impl Drop for UinputKeyboardBackend {
    fn drop(&mut self) {
        // Release any held modifiers before destroying the device.
        if self.fd >= 0 {
            let _ = self.set_modifiers(0);
        }
        unsafe { uinput_destroy(self.fd) };
    }
}

impl KeyboardInputBackend for UinputKeyboardBackend {
    fn name(&self) -> &'static str { "uinput" }
    fn is_available(&self) -> bool { self.fd >= 0 }
    fn is_active(&self) -> bool { self.fd >= 0 }
    fn has_virtual_keyboard(&self) -> bool { true }

    fn commit_string(&mut self, _text: &str) -> Result<(), BackendError> {
        Err(BackendError::NotActive)
    }

    fn send_key(&mut self, keycode: u32, pressed: bool, _time: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        // Squeekboard uses XKB keycodes (evdev + 8); convert back to evdev
        // so the virtual input device receives the correct Linux keycode.
        let keycode = keycode.saturating_sub(XKB_KEYCODE_OFFSET);
        unsafe { uinput_send_key(self.fd, keycode, if pressed { 1 } else { 0 }); }
        Ok(())
    }

    fn send_keysym(&mut self, sym: u32, pressed: bool, modifiers: u32, _time: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        // Determine the base keycode and any modifier required by the keysym itself.
        // (E.g. uppercase 'A' requires Shift, '!' requires Shift + KEY_1.)
        let (keycode, needed_modifier) = match keysym_to_evdev_keycode_and_modifier(sym) {
            Some(mapping) => mapping,
            None => return Err(BackendError::NotAvailable),
        };
        // On key press, ensure any required modifier (e.g. Shift) is held
        // before sending the base key. On key release, sync only to the
        // explicitly-held modifiers so auto-added modifiers are released.
        let target_modifiers = if pressed {
            modifiers | needed_modifier
        } else {
            modifiers
        };
        self.set_modifiers(target_modifiers)?;
        // uinput_send_key expects raw evdev keycodes (no XKB offset).
        unsafe { uinput_send_key(self.fd, keycode, if pressed { 1 } else { 0 }); }
        Ok(())
    }

    fn set_modifiers(&mut self, depressed: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        // Only emit key events for modifiers whose state changed.
        let changed = depressed ^ self.modifier_bits;
        if changed == 0 {
            return Ok(());
        }
        self.modifier_bits = depressed;
        for (bit, keycode) in MODIFIER_KEYS.iter() {
            if changed & bit != 0 {
                let pressed = (depressed & bit) != 0;
                unsafe {
                    uinput_send_key(self.fd, *keycode, if pressed { 1 } else { 0 });
                }
            }
        }
        Ok(())
    }

    fn try_send_keysym(
        &mut self,
        keysyms: &[KeySym],
        modifiers: &[(KeyStateId, Modifier)],
        time: u32,
    ) -> bool {
        if keysyms.is_empty() { return false; }
        let depressed = modifiers.iter()
            .map(|(_id, m)| match m {
                Modifier::Shift => 1u32,
                Modifier::Control => 4,
                Modifier::Alt => 8,
                Modifier::Mod4 => 64,
            })
            .fold(0u32, |a, b| a | b);
        let sym = xkbcommon::xkb::keysym_from_name(&keysyms[0].0, xkbcommon::xkb::KEYSYM_NO_FLAGS).raw();
        let _ = self.set_modifiers(depressed);
        self.send_keysym(sym, true, depressed, time).is_ok()
    }

    fn release_virtual_keyboard(&mut self, keycodes: &[KeyCode], time: u32) {
        if keycodes.len() == 1 {
            if let Some(keycode) = keycodes.get(0) {
                let _ = self.send_key(keycode.code, false, time);
            }
        }
    }

    fn deactivate(&mut self) {}
}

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
