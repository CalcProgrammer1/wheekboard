/*! Uinput backend implementation.

This module provides a backend that communicates directly with the kernel
input subsystem via uinput.
*/

use crate::action::{ KeySym, Modifier };
use crate::input_backend::{ BackendError, InputBackend };
use crate::input_backend::MODIFIER_KEYS;
use crate::keyboard::{ KeyCode, KeyStateId };

extern "C" {
    fn uinput_create_device() -> i32;
    fn uinput_send_key(fd: i32, code: u32, state: u32);
    fn uinput_destroy(fd: i32);
}

/// Convert an XKB keysym value to an evdev keycode plus any required modifier.
/// Returns `Some((keycode, modifier_mask))` where `modifier_mask` indicates
/// which modifier keys (e.g. Shift) must be held to produce this keysym.
/// Returns `None` if the keysym has no direct evdev keycode mapping.
fn keysym_to_evdev_keycode_and_modifier(sym: u32) -> Option<(u32, u32)> {
    use crate::input_backend::MODIFIER_SHIFT;

    // Evdev keycodes for lowercase letters in QWERTY order (a=0, b=1, ..., z=25).
    const LOWERCASE_KEYCODES: [u32; 26] = [
        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44
    ];

    // Evdev keycodes for digits 0-9.
    const DIGIT_KEYCODES: [u32; 10] = [11, 2, 3, 4, 5, 6, 7, 8, 9, 10];

    if (0x61..=0x7A).contains(&sym) {
        let idx = (sym - 0x61) as usize;
        return Some((LOWERCASE_KEYCODES[idx], 0));
    }
    if (0x41..=0x5A).contains(&sym) {
        let idx = (sym - 0x41) as usize;
        return Some((LOWERCASE_KEYCODES[idx], MODIFIER_SHIFT));
    }
    if (0x30..=0x39).contains(&sym) {
        let idx = (sym - 0x30) as usize;
        return Some((DIGIT_KEYCODES[idx], 0));
    }
    match sym {
        0x21 => Some((DIGIT_KEYCODES[1], MODIFIER_SHIFT)),
        0x40 => Some((DIGIT_KEYCODES[2], MODIFIER_SHIFT)),
        0x23 => Some((DIGIT_KEYCODES[3], MODIFIER_SHIFT)),
        0x24 => Some((DIGIT_KEYCODES[4], MODIFIER_SHIFT)),
        0x25 => Some((DIGIT_KEYCODES[5], MODIFIER_SHIFT)),
        0x5E => Some((DIGIT_KEYCODES[6], MODIFIER_SHIFT)),
        0x26 => Some((DIGIT_KEYCODES[7], MODIFIER_SHIFT)),
        0x2A => Some((DIGIT_KEYCODES[8], MODIFIER_SHIFT)),
        0x28 => Some((DIGIT_KEYCODES[9], MODIFIER_SHIFT)),
        0x29 => Some((DIGIT_KEYCODES[0], MODIFIER_SHIFT)),
        0x5F => Some((12, MODIFIER_SHIFT)),
        0x2B => Some((13, MODIFIER_SHIFT)),
        0x7B => Some((26, MODIFIER_SHIFT)),
        0x7D => Some((27, MODIFIER_SHIFT)),
        0x7C => Some((43, MODIFIER_SHIFT)),
        0x3A => Some((39, MODIFIER_SHIFT)),
        0x22 => Some((40, MODIFIER_SHIFT)),
        0x7E => Some((41, MODIFIER_SHIFT)),
        0x3C => Some((51, MODIFIER_SHIFT)),
        0x3E => Some((52, MODIFIER_SHIFT)),
        0x3F => Some((53, MODIFIER_SHIFT)),
        0x2D => Some((12, 0)), 0x3D => Some((13, 0)), 0x5B => Some((26, 0)),
        0x5D => Some((27, 0)), 0x5C => Some((43, 0)), 0x3B => Some((39, 0)),
        0x27 => Some((40, 0)), 0x60 => Some((41, 0)), 0x2C => Some((51, 0)),
        0x2E => Some((52, 0)), 0x2F => Some((53, 0)), 0x20 => Some((57, 0)),
        0x000D | 0xFF0D => Some((28, 0)), 0xFF08 => Some((14, 0)), 0xFF09 => Some((15, 0)),
        0xFF1B => Some((1, 0)), 0xFF51 => Some((105, 0)), 0xFF53 => Some((106, 0)),
        0xFF52 => Some((103, 0)), 0xFF54 => Some((108, 0)), 0xFF50 => Some((102, 0)),
        0xFF57 => Some((107, 0)), 0xFF55 => Some((104, 0)), 0xFF56 => Some((109, 0)),
        0xFFFF => Some((111, 0)),
        _ => None,
    }
}

pub struct UinputBackend {
    fd: i32,
    modifier_bits: u32,
}

impl UinputBackend {
    pub fn new() -> Self {
        let fd = unsafe { uinput_create_device() };
        Self { fd, modifier_bits: 0 }
    }
}

impl Drop for UinputBackend {
    fn drop(&mut self) {
        if self.fd >= 0 {
            let _ = self.set_modifiers(0);
        }
        unsafe { uinput_destroy(self.fd) };
    }
}

impl InputBackend for UinputBackend {
    fn name(&self) -> &'static str { "uinput" }
    fn is_available(&self) -> bool { self.fd >= 0 }
    fn is_active(&self) -> bool { self.fd >= 0 }
    fn has_virtual_keyboard(&self) -> bool { true }

    fn commit_string(&mut self, _text: &str) -> Result<(), BackendError> {
        Err(BackendError::NotActive)
    }

    fn send_key(&mut self, keycode: u32, pressed: bool, _time: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        let keycode = keycode.saturating_sub(crate::input_backend::XKB_KEYCODE_OFFSET);
        unsafe { uinput_send_key(self.fd, keycode, if pressed { 1 } else { 0 }); }
        Ok(())
    }

    fn send_keysym(&mut self, sym: u32, pressed: bool, modifiers: u32, _time: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        let (keycode, needed_modifier) = match keysym_to_evdev_keycode_and_modifier(sym) {
            Some(m) => m,
            None => return Err(BackendError::NotAvailable),
        };
        let target_modifiers = if pressed { modifiers | needed_modifier } else { modifiers };
        self.set_modifiers(target_modifiers)?;
        unsafe { uinput_send_key(self.fd, keycode, if pressed { 1 } else { 0 }); }
        Ok(())
    }

    fn set_modifiers(&mut self, depressed: u32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        let changed = depressed ^ self.modifier_bits;
        if changed == 0 { return Ok(()); }
        self.modifier_bits = depressed;
        for (bit, keycode) in MODIFIER_KEYS.iter() {
            if changed & bit != 0 {
                let pressed = (depressed & bit) != 0;
                unsafe { uinput_send_key(self.fd, *keycode, if pressed { 1 } else { 0 }); }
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
                Modifier::Shift => 1u32, Modifier::Control => 4,
                Modifier::Alt => 8, Modifier::Mod4 => 64,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_xkb_to_evdev_conversion() {
        let xkb_keycode = crate::keycodes::KEY_A + crate::input_backend::XKB_KEYCODE_OFFSET;
        let evdev_keycode = xkb_keycode.saturating_sub(crate::input_backend::XKB_KEYCODE_OFFSET);
        assert_eq!(evdev_keycode, crate::keycodes::KEY_A);
        assert_eq!(evdev_keycode, 30);
    }

    #[test]
    fn test_keysym_to_evdev() {
        assert_eq!(crate::input_backend::keysym_to_evdev("a"), Some(30));
        assert_eq!(crate::input_backend::keysym_to_evdev("Return"), Some(28));
    }
}