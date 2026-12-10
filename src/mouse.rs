use crate::keycodes;
use std::collections::HashSet;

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

/// State for a single finger on the touchpad
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Finger {
    /// Slot ID (for MT tracking)
    pub slot: i32,
    /// Current X position
    pub x: i32,
    /// Current Y position
    pub y: i32,
    /// Whether this finger is currently pressed
    pub pressed: bool,
}

/// Touchpad state for emulating mouse from touch events
#[derive(Debug, Clone)]
pub struct TouchpadState {
    /// Active fingers on the touchpad
    pub fingers: HashSet<Finger>,
    /// Previous position for movement calculation
    pub prev_x: i32,
    pub prev_y: i32,
    /// Whether we're currently dragging (click held)
    pub dragging: bool,
    /// Whether a click is pending release
    pub pending_click: bool,
    /// Whether we're in a two-finger scroll state
    pub scrolling: bool,
    /// Previous scroll wheel position for two-finger scroll
    pub prev_wheel_y: i32,
    /// The touchpad button that started this touch session
    pub touchpad_button: Option<crate::layout::ButtonPosition>,
    /// Whether this touch session has ended (finger left touchpad area)
    pub ended: bool,
    /// Tap start position (for tap detection)
    pub tap_start_x: i32,
    pub tap_start_y: i32,
    /// Tap start time in milliseconds
    pub tap_start_time: u32,
}

impl TouchpadState {
    pub fn new() -> Self {
        Self {
            fingers: HashSet::new(),
            prev_x: 0,
            prev_y: 0,
            dragging: false,
            pending_click: false,
            scrolling: false,
            prev_wheel_y: 0,
            touchpad_button: None,
            ended: false,
            tap_start_x: 0,
            tap_start_y: 0,
            tap_start_time: 0,
        }
    }
    
    /// Reset to initial state
    pub fn reset(&mut self) {
        self.fingers.clear();
        self.dragging = false;
        self.pending_click = false;
        self.scrolling = false;
    }
    
    /// Add or update a finger
    pub fn update_finger(&mut self, slot: i32, x: i32, y: i32, pressed: bool) {
        if pressed {
            self.fingers.insert(Finger { slot, x, y, pressed: true });
        } else {
            self.fingers.remove(&Finger { slot, x: 0, y: 0, pressed: false });
        }
    }
}