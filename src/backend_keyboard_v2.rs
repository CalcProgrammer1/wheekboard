/*! Wayland keyboard input-method v2 backend. */

use crate::action::{ KeySym, Modifier };
use crate::backend_keyboard_input::{BackendError, KeyboardInputBackend, SubmittedAction, SubmitData};
use crate::backend_keyboard_input::keysym_to_evdev;
use crate::imservice_v2::IMService;
use crate::keyboard::{ KeyCode, KeyStateId };
use crate::vkeyboard::c::ZwpVirtualKeyboardV1;

pub struct WaylandV2KeyboardBackend {
    pub imservice: Option<Box<IMService>>,
    pub virtual_keyboard: crate::vkeyboard::VirtualKeyboard,
    pub has_virtual_keyboard: bool,
}

impl WaylandV2KeyboardBackend {
    pub fn new(vk: ZwpVirtualKeyboardV1, imservice: Option<Box<IMService>>) -> Self {
        let has_vk = !vk.is_null();
        Self { imservice, virtual_keyboard: crate::vkeyboard::VirtualKeyboard(vk), has_virtual_keyboard: has_vk }
    }
}

impl KeyboardInputBackend for WaylandV2KeyboardBackend {
    fn name(&self) -> &'static str { "wayland-v2" }
    fn is_available(&self) -> bool { self.imservice.is_some() || self.has_virtual_keyboard }
    fn is_active(&self) -> bool { self.imservice.as_ref().map(|i| i.is_active()).unwrap_or(false) }
    fn has_virtual_keyboard(&self) -> bool { self.has_virtual_keyboard }

    fn commit_string(&mut self, text: &str) -> Result<(), BackendError> {
        if let Some(imservice) = &self.imservice {
            let cstr = std::ffi::CString::new(text).map_err(|_| BackendError::NotActive)?;
            imservice.commit_string(&cstr).map_err(|_| BackendError::NotActive)?;
            let _ = imservice.commit();
            Ok(())
        } else {
            Err(BackendError::NotAvailable)
        }
    }

    fn send_key(&mut self, keycode: u32, pressed: bool, time: u32) -> Result<(), BackendError> {
        if self.has_virtual_keyboard {
            unsafe {
                crate::vkeyboard::c::eek_virtual_keyboard_v1_key(
                    self.virtual_keyboard.0, time, keycode.saturating_sub(8), if pressed { 1 } else { 0 }
                );
            }
            Ok(())
        } else {
            Err(BackendError::NotAvailable)
        }
    }

    fn send_keysym(&mut self, _sym: u32, _pressed: bool, _modifiers: u32, _time: u32) -> Result<(), BackendError> {
        // The zwp_input_method_v2 protocol does not support sending keysym events.
        Err(BackendError::NotAvailable)
    }

    fn set_modifiers(&mut self, depressed: u32) -> Result<(), BackendError> {
        if self.has_virtual_keyboard {
            use crate::keyboard::Modifiers;
            self.virtual_keyboard.set_modifiers_state(Modifiers::from_bits_truncate(depressed as u8));
        }
        Ok(())
    }

    fn update_keymap(&mut self, keymap: &crate::vkeyboard::c::KeyMap) {
        if self.has_virtual_keyboard {
            self.virtual_keyboard.update_keymap(keymap);
        }
    }

    fn press_without_virtual_keyboard(
        &mut self,
        data: SubmitData,
        keycodes: &[KeyCode],
        keysyms: &[KeySym],
        modifiers: &[(KeyStateId, Modifier)],
        time: u32,
    ) -> SubmittedAction {
        if matches!(data, SubmitData::Erase) {
            let depressed = modifiers.iter()
                .map(|(_id, m)| match m {
                    Modifier::Shift => 1u32,
                    Modifier::Control => 4,
                    Modifier::Alt => 8,
                    Modifier::Mod4 => 64,
                })
                .fold(0u32, |a, b| a | b);
            let _ = self.set_modifiers(depressed);
            let sym = xkbcommon::xkb::keysym_from_name("BackSpace", xkbcommon::xkb::KEYSYM_NO_FLAGS).raw();
            let _ = self.send_keysym(sym, true, depressed, time);
            let _ = self.send_keysym(sym, false, depressed, time);
            SubmittedAction::IMService
        } else if !keysyms.is_empty() {
            let depressed = modifiers.iter()
                .map(|(_id, m)| match m {
                    Modifier::Shift => 1u32,
                    Modifier::Control => 4,
                    Modifier::Alt => 8,
                    Modifier::Mod4 => 64,
                })
                .fold(0u32, |a, b| a | b);
            let _ = self.set_modifiers(depressed);
            let mut sent_as_key = false;
            if depressed != 0 {
                for ks in keysyms.iter() {
                    if let Some(evdev) = keysym_to_evdev(&ks.0) {
                        sent_as_key = true;
                        let _ = self.send_key(evdev, true, time);
                        let _ = self.send_key(evdev, false, time);
                    }
                }
            }
            if !sent_as_key {
                let mut committed = false;
                if keysyms.len() == 1 {
                    let ks = &keysyms[0];
                    if ks.0.len() == 1 {
                        let c = ks.0.chars().next().unwrap();
                        if depressed & 4 != 0 && c.is_ascii_alphabetic() {
                            let ctrl_char = ((c.to_ascii_lowercase() as u8) - b'a' + 1) as char;
                            let _ = self.commit_string(&ctrl_char.to_string());
                            committed = true;
                        } else if depressed & 1 != 0 && c.is_ascii_lowercase() {
                            let _ = self.commit_string(&c.to_ascii_uppercase().to_string());
                            committed = true;
                        }
                    }
                }
                if !committed {
                    for ks in keysyms.iter() {
                        let sym = xkbcommon::xkb::keysym_from_name(&ks.0, xkbcommon::xkb::KEYSYM_NO_FLAGS).raw();
                        let _ = self.send_keysym(sym, true, depressed, time);
                    }
                }
                if committed {
                    SubmittedAction::IMService
                } else {
                    SubmittedAction::Keysym(keysyms.to_vec())
                }
            } else {
                SubmittedAction::IMService
            }
        } else {
            for keycode in keycodes.iter() {
                let _ = self.send_key(keycode.code, true, time);
                if keycodes.len() > 1 {
                    let _ = self.send_key(keycode.code, false, time);
                }
            }
            SubmittedAction::VirtualKeyboard(keycodes.to_vec())
        }
    }

    fn release_virtual_keyboard(&mut self, keycodes: &[KeyCode], time: u32) {
        if !self.has_virtual_keyboard() {
            if let Some(keycode) = keycodes.get(0) {
                let _ = self.send_key(keycode.code, false, time);
            }
        } else {
            if keycodes.len() == 1 {
                if let Some(keycode) = keycodes.get(0) {
                    let _ = self.send_key(keycode.code, false, time);
                }
            }
        }
    }

    fn deactivate(&mut self) {}
}
