/*! Managing the state of text input in the application.
 * 
 * This is a library module.
 * 
 * It needs to combine text-input and virtual-keyboard protocols
 * to achieve a consistent view of the text-input state,
 * and to submit exactly what the user wanted.
 * 
 * It must also not get tripped up by sudden disappearances of interfaces.
 * 
 * The virtual-keyboard interface is always present.
 * 
 * The text-input interface may not be presented,
 * and, for simplicity, no further attempt to claim it is made.
 * 
 * The text-input interface may be enabled and disabled at arbitrary times,
 * and those events SHOULD NOT cause any lost events.
 * */

use std::collections::HashSet;

use crate::action::{ KeySym, Modifier };
use crate::backend_keyboard_input::{ KeyboardInputBackend, SubmitData, SubmittedAction };
use crate::mouse::{ MouseInputBackend, MouseButton };
use crate::keyboard::{ KeyCode, KeyStateId };
use crate::layout;
use crate::util::vec_remove;
use crate::vkeyboard;

// traits
use std::iter::FromIterator;

/// Gathers stuff defined in C or called by C
pub mod c {
    use super::*;

    use crate::util::c::Wrapped;

    pub type Submission = Wrapped<super::Submission>;
    

    #[no_mangle]
    pub extern "C"
    fn submission_use_layout(
        submission: Submission,
        layout: *const layout::Layout,
        time: u32,
    ) {
        let submission = submission.clone_ref();
        let mut submission = submission.borrow_mut();
        let layout = unsafe { &*layout };
        submission.use_layout(&layout.shape, Timestamp(time));
    }

    #[no_mangle]
    pub extern "C"
    fn submission_hint_available(submission: Submission) -> u8 {
        let submission = submission.clone_ref();
        let submission = submission.borrow();
        let active = submission.backend.is_active();
        (active) as u8
    }
}

#[derive(Clone, Copy)]
pub struct Timestamp(pub u32);

pub struct Submission {
    pub backend: Box<dyn KeyboardInputBackend>,
    pub mouse_backend: Option<Box<dyn MouseInputBackend>>,
    modifiers_active: Vec<(KeyStateId, Modifier)>,
    pressed: Vec<(KeyStateId, SubmittedAction)>,
    keymap_fds: Vec<vkeyboard::c::KeyMap>,
    keymap_idx: Option<usize>,
}

impl Submission {
    pub fn new(backend: Box<dyn KeyboardInputBackend>) -> Self {
        Submission {
            backend,
            mouse_backend: None,
            modifiers_active: Vec::new(),
            pressed: Vec::new(),
            keymap_fds: Vec::new(),
            keymap_idx: None,
        }
    }
    
    pub fn with_mouse_backend(
        keyboard: Box<dyn KeyboardInputBackend>,
        mouse: Box<dyn MouseInputBackend>
    ) -> Self {
        Submission {
            backend: keyboard,
            mouse_backend: Some(mouse),
            modifiers_active: Vec::new(),
            pressed: Vec::new(),
            keymap_fds: Vec::new(),
            keymap_idx: None,
        }
    }
    
    pub fn press_mouse(&mut self, button: MouseButton) {
        if let Some(ref mut mouse) = self.mouse_backend {
            let _ = mouse.press(button);
        }
    }
    
    pub fn release_mouse(&mut self, button: MouseButton) {
        if let Some(ref mut mouse) = self.mouse_backend {
            let _ = mouse.release(button);
        }
    }

    /// Sends a submit text event if possible;
    /// otherwise sends key press and makes a note of it
    pub fn handle_press(
        &mut self,
        key_id: KeyStateId,
        data: SubmitData,
        keycodes: &Vec<KeyCode>,
        keysyms: &Vec<KeySym>,
        time: Timestamp,
    ) {
        let mods_are_on = !self.modifiers_active.is_empty();

        let was_committed_as_text = if !mods_are_on {
            match data {
                SubmitData::Text(text) => self.backend.commit_string(text.to_str().unwrap_or("")).is_ok(),
                _ => false,
            }
        } else {
            false
        };

        let submit_action = match was_committed_as_text {
            true => SubmittedAction::IMService,
            false => {
                if !self.backend.has_virtual_keyboard() {
                    self.backend.press_without_virtual_keyboard(
                        data,
                        keycodes,
                        keysyms,
                        &self.modifiers_active,
                        time.0,
                    )
                } else if !keysyms.is_empty() && self.backend.try_send_keysym(
                    keysyms,
                    &self.modifiers_active,
                    time.0,
                ) {
                    SubmittedAction::Keysym(keysyms.clone())
                } else {
                    let keycodes_count = keycodes.len();
                    for keycode in keycodes.iter() {
                        self.select_keymap(keycode.keymap_idx, time);
                        let keycode = keycode.code;
                        match keycodes_count {
                            // Pressing a key made out of a single keycode is simple:
                            // press on press, release on release.
                            1 => {
                                let _ = self.backend.send_key(keycode, true, time.0);
                            },
                            // A key made of multiple keycodes
                            // has to submit them one after the other.
                            _ => {
                                let _ = self.backend.send_key(keycode.clone(), true, time.0);
                                let _ = self.backend.send_key(keycode.clone(), false, time.0);
                            },
                        };
                    }
                    SubmittedAction::VirtualKeyboard(keycodes.clone())
                }
            },
        };
        self.pressed.push((key_id, submit_action));
    }
    
    pub fn handle_release(&mut self, key_id: KeyStateId, time: Timestamp) {
        let index = self.pressed.iter().position(|(id, _)| *id == key_id);
        if let Some(index) = index {
            let (_id, action) = self.pressed.remove(index);
            match action {
                // string already sent, nothing to do
                SubmittedAction::IMService => {},
                SubmittedAction::Keysym(keysyms) => {
                    let depressed = self.modifiers_active.iter()
                        .map(|(_id, m)| match m {
                            Modifier::Shift => 1u32,
                            Modifier::Control => 4,
                            Modifier::Alt => 8,
                            Modifier::Mod4 => 64,
                        })
                        .fold(0u32, |a, b| a | b);
                    if let Some(ks) = keysyms.get(0) {
                        let sym = xkbcommon::xkb::keysym_from_name(&ks.0, xkbcommon::xkb::KEYSYM_NO_FLAGS).raw();
                        let _ = self.backend.send_keysym(sym, false, depressed, time.0);
                    }
                },
                // no matter if the imservice got activated,
                // keys must be released
                SubmittedAction::VirtualKeyboard(keycodes) => {
                    if self.backend.has_virtual_keyboard() && keycodes.len() == 1 {
                        if let Some(keycode) = keycodes.get(0) {
                            self.select_keymap(keycode.keymap_idx, time);
                        }
                    }
                    self.backend.release_virtual_keyboard(&keycodes, time.0);
                },
            }
        };
    }
    
    pub fn handle_add_modifier(
        &mut self,
        key_id: KeyStateId,
        modifier: Modifier,
        _time: Timestamp,
    ) {
        self.modifiers_active.push((key_id, modifier));
        self.update_modifiers();
    }

    pub fn handle_drop_modifier(
        &mut self,
        _key_id: KeyStateId,
        modifier: Modifier,
        _time: Timestamp,
    ) {
        vec_remove(&mut self.modifiers_active, |(_, m)| *m == modifier);
        self.update_modifiers();
    }

    fn update_modifiers(&mut self) {
        let depressed = self.modifiers_active.iter()
            .map(|(_id, m)| match m {
                Modifier::Shift => 1u32,
                Modifier::Control => 4,
                Modifier::Alt => 8,
                Modifier::Mod4 => 64,
            })
            .fold(0u32, |a, b| a | b);
        let _ = self.backend.set_modifiers(depressed);
    }

    pub fn is_modifier_active(&self, modifier: Modifier) -> bool {
        self.modifiers_active.iter()
            .position(|(_id, m)| *m == modifier)
            .is_some()
    }

    pub fn get_active_modifiers(&self) -> HashSet<Modifier> {
        HashSet::from_iter(
            self.modifiers_active.iter().map(|(_id, m)| m.clone())
        )
    }

    fn clear_all_modifiers(&mut self) {
        // Looks like an optimization,
        // but preemptive cleaning is needed before setting a new keymap,
        // so removing this check would break keymap setting.
        if self.modifiers_active.is_empty() {
            return;
        }
        self.modifiers_active = Vec::new();
        let _ = self.backend.set_modifiers(0);
    }

    fn release_all_virtual_keys(&mut self, time: Timestamp) {
        let virtual_pressed = self.pressed
            .clone().into_iter()
            .filter_map(|(id, action)| {
                match action {
                    SubmittedAction::VirtualKeyboard(_) => Some(id),
                    SubmittedAction::Keysym(_) => Some(id),
                    _ => None,
                }
            });
        for id in virtual_pressed {
            self.handle_release(id, time);
        }
    }


    /// Changes keymap and clears pressed keys and modifiers.
    ///
    /// It's not obvious if clearing is the right thing to do, 
    /// but keymap update may (or may not) do that,
    /// possibly putting self.modifiers_active and self.pressed out of sync,
    /// so a consistent stance is adopted to avoid that.
    /// Alternatively, modifiers could be restored on the new keymap.
    /// That approach might be difficult
    /// due to modifiers meaning different things in different keymaps.
    fn select_keymap(&mut self, idx: usize, time: Timestamp) {
        if self.keymap_idx != Some(idx) {
            self.keymap_idx = Some(idx);
            let modifiers = self.modifiers_active.clone();
            self.clear_all_modifiers();
            self.release_all_virtual_keys(time);
            let keymap = &self.keymap_fds[idx];
            self.backend.update_keymap(keymap);
            self.modifiers_active = modifiers;
            self.update_modifiers();
        }
    }
    
    pub fn use_layout(&mut self, layout: &layout::LayoutData, time: Timestamp) {
        self.keymap_fds = layout.keymaps.iter()
            .map(|keymap_str| vkeyboard::c::KeyMap::from_cstr(
                keymap_str.as_c_str()
            ))
            .collect();
        self.keymap_idx = None;

        // This can probably be eliminated,
        // because key presses can trigger an update anyway.
        // However, self.keymap_idx needs to become Option<>
        // in order to force update on new layouts.
        self.select_keymap(0, time);

        // Reset modifiers when changing layouts.
        self.clear_all_modifiers();
    }
}
