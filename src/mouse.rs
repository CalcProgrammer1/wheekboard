use crate::keycodes;

/// Mouse button type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    Side,
    Extra,
}

impl MouseButton {
    pub fn to_evdev_code(self) -> u32 {
        match self {
            MouseButton::Left => keycodes::BTN_LEFT,
            MouseButton::Middle => keycodes::BTN_MIDDLE,
            MouseButton::Right => keycodes::BTN_RIGHT,
            MouseButton::WheelUp => 0,
            MouseButton::WheelDown => 0,
            MouseButton::Side => keycodes::BTN_SIDE,
            MouseButton::Extra => keycodes::BTN_EXTRA,
        }
    }
}

/// Error type for mouse backends
#[derive(Debug)]
pub enum BackendError {
    NotAvailable,
    NotActive,
    Io(std::io::Error),
}

/// Mouse input backend trait
pub trait MouseInputBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn is_available(&self) -> bool;
    fn is_active(&self) -> bool;
    
    /// Press a mouse button down
    fn press(&mut self, button: MouseButton);
    
    /// Release a mouse button
    fn release(&mut self, button: MouseButton);
    
    /// Move the mouse
    fn move_mouse(&mut self, dx: i32, dy: i32);
    
    /// Scroll the mouse
    fn scroll(&mut self, v: i32, h: i32);
    
    /// Deactivate the backend
    fn deactivate(&mut self);
}