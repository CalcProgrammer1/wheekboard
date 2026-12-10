/*! Mouse input backend using uinput. */

use crate::mouse::{MouseButton, MouseInputBackend, BackendError};

extern "C" {
    fn uinput_mouse_create_device() -> i32;
    fn uinput_mouse_send_rel(fd: i32, code: u32, value: i32);
    fn uinput_mouse_send_button(fd: i32, code: u32, state: u32);
    fn uinput_mouse_destroy(fd: i32);
}

/// uinput mouse backend implementation
pub struct UinputMouseBackend {
    fd: i32,
    pressed_buttons: std::collections::HashSet<u32>,
}

impl UinputMouseBackend {
    pub fn new() -> Self {
        let fd = unsafe { uinput_mouse_create_device() };
        Self { 
            fd,
            pressed_buttons: std::collections::HashSet::new(),
        }
    }
    
    fn send_rel(&mut self, code: u32, value: i32) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        unsafe { uinput_mouse_send_rel(self.fd, code, value); }
        Ok(())
    }
    
    fn send_button(&mut self, code: u32, pressed: bool) -> Result<(), BackendError> {
        if self.fd < 0 { return Err(BackendError::NotAvailable); }
        unsafe { uinput_mouse_send_button(self.fd, code, if pressed { 1 } else { 0 }); }
        Ok(())
    }
}

impl Drop for UinputMouseBackend {
    fn drop(&mut self) {
        if self.fd >= 0 {
            unsafe { uinput_mouse_destroy(self.fd) };
        }
    }
}

impl MouseInputBackend for UinputMouseBackend {
    fn name(&self) -> &'static str { "uinput-mouse" }
    fn is_available(&self) -> bool { self.fd >= 0 }
    fn is_active(&self) -> bool { self.fd >= 0 }
    
    fn press(&mut self, button: MouseButton) {
        let code = button.to_evdev_code();
        if !self.pressed_buttons.contains(&code) {
            let _ = self.send_button(code, true);
            self.pressed_buttons.insert(code);
        }
    }
    
    fn release(&mut self, button: MouseButton) {
        let code = button.to_evdev_code();
        if self.pressed_buttons.contains(&code) {
            let _ = self.send_button(code, false);
            self.pressed_buttons.remove(&code);
        }
    }
    
    fn move_mouse(&mut self, dx: i32, dy: i32) {
        const REL_X: u32 = 0;
        const REL_Y: u32 = 1;
        
        if dx != 0 {
            let _ = self.send_rel(REL_X, dx);
        }
        if dy != 0 {
            let _ = self.send_rel(REL_Y, dy);
        }
    }
    
    fn scroll(&mut self, v: i32, h: i32) {
        const REL_WHEEL: u32 = 8;
        const REL_HWHEEL: u32 = 11;
        
        if v != 0 {
            let _ = self.send_rel(REL_WHEEL, v);
        }
        if h != 0 {
            let _ = self.send_rel(REL_HWHEEL, h);
        }
    }
    
    fn deactivate(&mut self) {}
}