/*! Wayland input-method v1 backend. */

use crate::action::{ KeySym, Modifier };
use crate::backend_input::{BackendError, InputBackend, SubmittedAction, SubmitData};
use crate::backend_input::keysym_to_evdev;
use crate::imservice_v1::IMService;
use crate::keyboard::{ KeyCode, KeyStateId };

pub struct WaylandV1Backend {
    pub imservice: Option<Box<IMService>>,
    pub virtual_keyboard: crate::vkeyboard::VirtualKeyboard,
    pub has_virtual_keyboard: bool,
}

impl WaylandV1Backend {
    pub fn new(vk: crate::vkeyboard::c::ZwpVirtualKeyboardV1, imservice: Option<Box<IMService>>) -> Self {
        let has_vk = !vk.is_null();
        Self { imservice, virtual_keyboard: crate::vkeyboard::VirtualKeyboard(vk), has_virtual_keyboard: has_vk }
    }
}

impl InputBackend for WaylandV1Backend {
    fn name(&self) -> &'static str { "wayland-v1" }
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
        } else if let Some(imservice) = &self.imservice {
            imservice.key(keycode, pressed, time).map_err(|_| BackendError::NotActive)
        } else {
            Err(BackendError::NotAvailable)
        }
    }

    fn send_keysym(&mut self, sym: u32, pressed: bool, modifiers: u32, time: u32) -> Result<(), BackendError> {
        if let Some(imservice) = &self.imservice {
            imservice.keysym(sym, pressed, time, modifiers).map_err(|_| BackendError::NotActive)
        } else {
            Err(BackendError::NotAvailable)
        }
    }

    fn set_modifiers(&mut self, depressed: u32) -> Result<(), BackendError> {
        if self.has_virtual_keyboard {
            use crate::keyboard::Modifiers;
            self.virtual_keyboard.set_modifiers_state(Modifiers::from_bits_truncate(depressed as u8));
        }
        if let Some(imservice) = &self.imservice {
            imservice.modifiers(depressed).map_err(|_| BackendError::NotActive)?;
        }
        Ok(())
    }

    fn update_keymap(&mut self, keymap: &crate::vkeyboard::c::KeyMap) {
        if self.has_virtual_keyboard {
            // virtual_keyboard is stored in backend; update it.
            // (field access)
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
        // No virtual keyboard available (e.g. KDE Plasma):
        // submit special keys through the input-method context.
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
            // Ensure the compositor's modifier state is up to date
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
                // For modifier combinations, KWin's keysym handling
                // ignores modifiers for most keys, so fall back to
                // committing the resulting control/shifted character.
                let mut committed = false;
                if keysyms.len() == 1 {
                    let ks = &keysyms[0];
                    if ks.0.len() == 1 {
                        let c = ks.0.chars().next().unwrap();
                        if depressed & 4 != 0 && c.is_ascii_alphabetic() {
                            // Ctrl+letter -> control character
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

    fn deactivate(&mut self) {
        if let Some(imservice) = &mut self.imservice {
            let _ = imservice;
        }
    }
}