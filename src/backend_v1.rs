/*! Wayland input-method v1 backend. */

use crate::action::{ KeySym, Modifier };
use crate::input_backend::{BackendError, InputBackend, SubmittedAction, SubmitData};
use crate::input_backend::keysym_to_evdev;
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
    fn needs_client_repeat(&self) -> bool { !self.has_virtual_keyboard }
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
            if depressed != 0 {
                // KWin's grab_keyboard needs modifier state set via modifiers() event
                // BEFORE processing key events. XKB rules then translate keycode+modifiers
                // into the correct keysym for the focused app. We also simulate physical
                // modifier key presses (like a real keyboard) to ensure KWin applies them.
                let _ = self.set_modifiers(depressed);

                // Simulate physical modifier key presses so KWin's grab_keyboard recognizes
                // the modifiers as physically held during character key events.
                let ctrl = if depressed & 4 != 0 { Some(crate::keycodes::KEY_LEFTCTRL) } else { None };
                let alt = if depressed & 8 != 0 { Some(crate::keycodes::KEY_LEFTALT) } else { None };
                let meta = if depressed & 64 != 0 { Some(crate::keycodes::KEY_LEFTMETA) } else { None };
                let shift = if depressed & 1 != 0 { Some(crate::keycodes::KEY_LEFTSHIFT) } else { None };

                for kc in [ctrl, alt, meta, shift].into_iter().flatten() {
                    let _ = self.send_key(kc, true, time);
                }

                // Send the actual character keycodes with modifier state active
                for ks in keysyms.iter() {
                    if let Some(evdev) = keysym_to_evdev(&ks.0) {
                        let _ = self.send_key(evdev, true, time);
                        let _ = self.send_key(evdev, false, time);
                    } else {
                        // Non-keycode keysyms (Escape, Tab, etc.) — send via keysym with
                        // modifier bitmask so KWin can translate them.
                        let sym = xkbcommon::xkb::keysym_from_name(
                            &ks.0,
                            xkbcommon::xkb::KEYSYM_CASE_INSENSITIVE,
                        ).raw();
                        if sym != 0 {
                            let _ = self.send_keysym(sym, true, depressed, time);
                            let _ = self.send_keysym(sym, false, depressed, time);
                        }
                    }
                }

                // Release simulated modifier keycodes (in reverse order)
                for kc in [shift, meta, alt, ctrl].into_iter().flatten() {
                    let _ = self.send_key(kc, false, time);
                }

                SubmittedAction::IMService
            } else {
                // No modifiers — safe to use raw keycode path for simple keys.
                // KWin's grab_keyboard maps these keycodes via its XKB rules.
                let mut sent_as_key = false;
                for ks in keysyms.iter() {
                    if let Some(evdev) = keysym_to_evdev(&ks.0) {
                        sent_as_key = true;
                        let _ = self.send_key(evdev, true, time);
                        let _ = self.send_key(evdev, false, time);
                    }
                }
                if !sent_as_key {
                    for ks in keysyms.iter() {
                        let sym = xkbcommon::xkb::keysym_from_name(
                            &ks.0,
                            xkbcommon::xkb::KEYSYM_CASE_INSENSITIVE,
                        ).raw();
                        if sym != 0 {
                            let _ = self.send_keysym(sym, true, 0, time);
                            let _ = self.send_keysym(sym, false, 0, time);
                        }
                    }
                }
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