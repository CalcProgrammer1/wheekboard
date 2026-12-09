/*! Wayland virtual pointer backend. */

use crate::mouse::{MouseButton, MouseInputBackend};

/// Virtual pointer backend using wl_root/virtual-pointer-unstable-v1 protocol
pub struct VirtualPointerBackend {
    pub pointer: *mut std::os::raw::c_void,
    pub has_virtual_pointer: bool,
}

// Safety: The pointer is a Wayland object that is managed by the Wayland display
// It can be safely sent between threads as long as the Wayland connection is used
// only from the main thread (which is enforced by the Wayland protocol)
unsafe impl Send for VirtualPointerBackend {}
unsafe impl Sync for VirtualPointerBackend {}

impl VirtualPointerBackend {
    pub fn new(pointer: *mut std::os::raw::c_void) -> Self {
        Self { 
            pointer,
            has_virtual_pointer: !pointer.is_null(),
        }
    }
}

impl MouseInputBackend for VirtualPointerBackend {
    fn name(&self) -> &'static str { "virtual-pointer" }
    fn is_available(&self) -> bool { self.has_virtual_pointer }
    fn is_active(&self) -> bool { self.has_virtual_pointer }
    
    fn press(&mut self, _button: MouseButton) {
        // TODO: Implement proper button press events through wl_root virtual pointer protocol
    }
    
    fn release(&mut self, _button: MouseButton) {
        // TODO: Implement proper button release events through wl_root virtual pointer protocol
    }
    
    fn move_mouse(&mut self, _dx: i32, _dy: i32) {
        // TODO: Implement proper motion events through wl_root virtual pointer protocol
    }
    
    fn scroll(&mut self, _v: i32, _h: i32) {
        // TODO: Implement proper scroll events through wl_root virtual pointer protocol
    }
    
    fn deactivate(&mut self) {}
}