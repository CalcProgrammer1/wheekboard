/* Copyright (C) 2020,2022 Purism SPC
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

/*! Glue for the main loop. */
use crate::actors;
use crate::actors::external::debug;
use crate::animation;
use crate::data::loading;
use crate::event_loop;
use crate::panel;
use crate::state;
use gio::Settings;
use glib::{ControlFlow, MainContext, Priority, Receiver};

#[path = "tray.rs"]
mod tray;


pub(crate) mod c {
    use super::*;
    use gio::prelude::SettingsExt;
    use std::ffi::CString;
    use std::os::raw::{c_char, c_void};
    use std::ptr;
    use std::rc::Rc;
    use std::time::Instant;

    use crate::actors::Destination;
    use crate::actors::popover;
    use crate::event_loop::driver;
    use crate::backend_v1::WaylandV1Backend;
    use crate::backend_v2::WaylandV2Backend;
    use crate::input_backend::InputBackend;
    use crate::backend_uinput::UinputBackend;
    use crate::imservice_v1::c::InputMethod;
    use crate::layout;
    use crate::outputs::Outputs;
    use crate::state;
    use crate::submission::Submission;
    use crate::util::c::{ArcWrapped, Wrapped};
    use crate::vkeyboard::c::ZwpVirtualKeyboardV1;
    
    /// DbusHandler*
    #[repr(transparent)]
    pub struct DBusHandler(*const c_void);

    /// EekboardContextService* in the role of a hint receiver
    // The clone/copy is a concession to C style of programming.
    // It would be hard to get rid of it.
    #[repr(transparent)]
    #[derive(Clone, Copy)]
    pub struct HintManager(*const c_void);
    
    /// Holds the Rust structures that are interesting from C.
    #[repr(C)]
    pub struct RsObjects {
        /// The handle to which Commands should be sent
        /// for processing in the main loop.
        receiver: Wrapped<Receiver<Commands>>,
        state_manager: Wrapped<EventLoop>,
        submission: Wrapped<Submission>,
        /// Not wrapped, because C needs to access this.
        wayland: *mut Wayland,
        popover: actors::popover::c::Actor,
    }

    /// Corresponds to wayland.h::squeek_wayland.
    /// Fields unused by Rust are marked as generic data types.
    #[repr(C)]
    pub struct Wayland {
        layer_shell: *const c_void,
        fractional_scale_manager: *const c_void,
        virtual_keyboard_manager: *const c_void,
        input_method_v1: InputMethod,
        input_method_manager_v2: *const c_void,
        outputs: Wrapped<Outputs>,
        seat: *const c_void,
        input_method_context: InputMethod,
        input_method_v2: *const c_void,
        virtual_keyboard: ZwpVirtualKeyboardV1,
    }

    impl Wayland {
        fn new(outputs_manager: Outputs) -> Self {
            Wayland {
                layer_shell: ptr::null(),
                fractional_scale_manager: ptr::null(),
                virtual_keyboard_manager: ptr::null(),
                input_method_v1: InputMethod::null(),
                input_method_manager_v2: ptr::null(),
                outputs: Wrapped::new(outputs_manager),
                seat: ptr::null(),
                input_method_context: InputMethod::null(),
                input_method_v2: ptr::null(),
                virtual_keyboard: ZwpVirtualKeyboardV1::null(),
            }
        }
    }
    
    extern "C" {
        #[allow(improper_ctypes)]
        fn init_wayland(wayland: *mut Wayland);
        #[allow(improper_ctypes)]
        pub(crate) fn eekboard_context_service_set_layout(service: HintManager, name: *const c_char, layout: *const layout::Layout, timestamp: u32);
        // This should probably only get called from the gtk main loop,
        // given that dbus handler is using glib.
        fn dbus_handler_set_visible(dbus: *const DBusHandler, visible: u8);
    }
    
    // INITIALIZATION

    #[no_mangle]
    #[allow(deprecated)]
    pub extern "C"
    fn squeek_init() -> RsObjects {
        eprintln!("[wheekboard] squeek_init() called");
        // Set up channels
        let (sender, receiver) = MainContext::channel(Priority::default());
        let now = Instant::now();
        let state_manager = driver::Threaded::new(sender, state::Application::new(now));

        debug::init(state_manager.clone());
        eprintln!("[wheekboard] Debug module initialized");

        // Check for debug mode via environment variable
        // This enables debug printing for settings changes, etc.
        if std::env::var("WHEEKBOARD_DEBUG").is_ok() {
            eprintln!("[wheekboard] Debug mode enabled via WHEEKBOARD_DEBUG env var");
            let _ = state_manager.send(state::Event::Debug(debug::Event::Enable));
        }

        // Connect to gsettings changes to detect when settings are modified
        // This allows the keyboard to respond to gsettings set commands immediately
        eprintln!("[wheekboard] About to create Settings object for com.gitlab.CalcProgrammer1.Wheekboard");
        
        let settings_manager = state_manager.clone();
        let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        eprintln!("[wheekboard] Settings object created successfully");
        let settings_sender = settings.connect_changed(None, move |_settings, _key| {
            eprintln!("[wheekboard] gsettings changed signal received for key: {:?}", _key);
            let _ = settings_manager.send(state::Event::SettingsChanged);
        });
        
        // Keep settings alive - the signal handler needs it
        // Leak both the Settings object and the SignalHandlerId to keep them alive
        // This is necessary because the signal callback needs to outlive this function
        let _leaked_settings = Box::leak(Box::new(settings));
        let _leaked_handler = Box::leak(Box::new(settings_sender));
        eprintln!("[wheekboard] Connected to gsettings changed signal for com.gitlab.CalcProgrammer1.Wheekboard");

        let outputs = Outputs::new(state_manager.clone());
        let mut wayland = Box::new(Wayland::new(outputs));
        let wayland_raw = &mut *wayland as *mut _;
        unsafe { init_wayland(wayland_raw); }

        let backend_arg = std::env::var("WHEEKBOARD_BACKEND").ok();

        let backend: Box<dyn InputBackend> = match backend_arg.as_deref() {
            Some("uinput") => {
                Box::new(UinputBackend::new())
            },
            Some("wayland_v2") => {
                let vk = wayland.virtual_keyboard;
                let imservice = if wayland.input_method_v2.is_null() {
                    None
                } else {
                    let im = crate::imservice_v2::c::InputMethod::from_raw(wayland.input_method_v2);
                    Some(crate::imservice_v2::IMService::new(im, state_manager.clone()))
                };
                Box::new(WaylandV2Backend::new(vk, imservice))
            },
            Some("wayland_v1") => {
                let vk = wayland.virtual_keyboard;
                let imservice = if wayland.input_method_v1.is_null() {
                    None
                } else {
                    Some(crate::imservice_v1::IMService::new(wayland.input_method_v1, state_manager.clone()))
                };
                Box::new(WaylandV1Backend::new(vk, imservice))
            },
            _ => {
                // No override specified: prioritize v2, then v1, then fall back to uinput.
                let vk = wayland.virtual_keyboard;
                if !wayland.input_method_v2.is_null() {
                    let im = crate::imservice_v2::c::InputMethod::from_raw(wayland.input_method_v2);
                    let imservice = Some(crate::imservice_v2::IMService::new(im, state_manager.clone()));
                    Box::new(WaylandV2Backend::new(vk, imservice))
                } else if !wayland.input_method_v1.is_null() {
                    let imservice = Some(crate::imservice_v1::IMService::new(wayland.input_method_v1, state_manager.clone()));
                    Box::new(WaylandV1Backend::new(vk, imservice))
                } else {
                    Box::new(UinputBackend::new())
                }
            }
        };
        let backend_name = backend.name();
        let submission = Submission::new(backend);
        
        let popover = ArcWrapped::new(actors::popover::State::new(true));
        // Initialize popover's overlay from gsettings if a preferred overlay is saved
        let gsettings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        let preferred_overlay = gsettings.string("preferred-overlay");
        
        // Validate that preferred_overlay is a valid overlay name.
        // If it's empty or not a valid overlay, default to empty string.
        let valid_overlay = crate::resources::get_overlays()
            .contains(&preferred_overlay.as_str());
        
        let preferred_overlay = if preferred_overlay.is_empty() || !valid_overlay {
            String::new()
        } else {
            preferred_overlay.to_string()
        };
        
        if !preferred_overlay.is_empty() {
            popover.clone_ref().send(actors::popover::Event::Overlay(Some(preferred_overlay.clone())));
        }
        popover.clone_ref().send(actors::popover::Event::BackendName(backend_name));

        // Initialize the system tray / status icon
        tray::init(state_manager.clone(), backend_name);

        #[cfg(feature = "zbus_v1_5")]
        crate::actors::external::screensaver::init(popover.clone_ref());
        
        RsObjects {
            submission: Wrapped::new(submission),
            state_manager: Wrapped::new(state_manager),
            receiver: Wrapped::new(receiver),
            wayland: Box::into_raw(wayland),
             popover,
        }
    }

    /// Places the UI loop callback in the glib main loop.
    #[no_mangle]
    pub extern "C"
    fn register_ui_loop_handler(
        receiver: Wrapped<Receiver<Commands>>,
        panel_manager: panel::c::PanelManager,
        popover: actors::popover::c::Actor,
        hint_manager: HintManager,
        dbus_handler: *const DBusHandler,
    ) {
        let receiver = unsafe { receiver.unwrap() };
        let receiver = Rc::try_unwrap(receiver).expect("References still present");
        let receiver = receiver.into_inner();
        let panel_manager = Wrapped::new(panel::Manager::new(
            panel_manager,
            popover.clone_ref(),
            hint_manager,
        ));
        let ctx = MainContext::default();
        let _acqu = ctx.acquire();
        receiver.attach(
            Some(&ctx),
            move |msg| {
                main_loop_handle_message(
                    msg,
                    panel_manager.clone(),
                    &popover.clone_ref(),
                    hint_manager,
                    dbus_handler,
                );
                ControlFlow::Continue
            },
        );
    }

    /// A single iteration of the UI loop.
    /// Applies state outcomes to external portions of the program.
    /// This is the outest layer of the imperative shell,
    /// and doesn't lend itself to testing other than integration.
    fn main_loop_handle_message(
        msg: Commands,
        panel_manager: Wrapped<panel::Manager>,
        popover: &actors::popover::Destination,
        hint_manager: HintManager,
        dbus_handler: *const DBusHandler,
    ) {
        if let Some(visibility) = msg.panel_visibility {
            panel::Manager::update(panel_manager.clone(), visibility);
        }

        if let Some(visible) = msg.dbus_visible_set {
            if dbus_handler != std::ptr::null() {
                unsafe { dbus_handler_set_visible(dbus_handler, visible as u8) };
            }
        }
        
        if let Some(set_layout) = msg.layout_selection {
            panel_manager.clone_ref().borrow_mut().set_last_layout(set_layout.clone());
            apply_set_layout(set_layout, popover, hint_manager);
        }
    }
    
    // EVENT PASSING    

    use crate::logging;
    use crate::state::{Event, Presence};
    use crate::state::LayoutChoice;
    use crate::state::visibility;
    use crate::util;
    
    use crate::logging::Warn;
    
    #[no_mangle]
    pub extern "C"
    fn squeek_state_send_force_visible(mgr: Wrapped<EventLoop>) {
        let sender = mgr.clone_ref();
        let sender = sender.borrow();
        sender.send(Event::Visibility(visibility::Event::ForceVisible))
            .or_warn(&mut logging::Print, logging::Problem::Warning, "Can't send to state manager");
    }
    
    #[no_mangle]
    pub extern "C"
    fn squeek_state_send_force_hidden(sender: Wrapped<EventLoop>) {
        let sender = sender.clone_ref();
        let sender = sender.borrow();
        sender.send(Event::Visibility(visibility::Event::ForceHidden))
            .or_warn(&mut logging::Print, logging::Problem::Warning, "Can't send to state manager");
    }

    #[no_mangle]
    pub extern "C"
    fn squeek_state_send_keyboard_present(sender: Wrapped<EventLoop>, present: u32) {
        let sender = sender.clone_ref();
        let sender = sender.borrow();
        let state =
            if present == 0 { Presence::Missing }
            else { Presence::Present };
        sender.send(Event::PhysicalKeyboard(state))
            .or_warn(&mut logging::Print, logging::Problem::Warning, "Can't send to state manager");
    }
    
    #[no_mangle]
    pub extern "C"
    fn squeek_state_send_layout_set(
        sender: Wrapped<EventLoop>,
        name: *const c_char,
        source: *const c_char,
        // TODO: use when synthetic events are needed
        _timestamp: u32,
    ) {
        let sender = sender.clone_ref();
        let sender = sender.borrow();
        let string_or_empty = |v| String::from(
            util::c::as_str(v)
            .unwrap_or(Some(""))
            .unwrap_or("")
        );
        sender
            .send(Event::LayoutChoice(LayoutChoice {
                name: string_or_empty(&name),
                source: string_or_empty(&source).into(),
            }))
            .or_warn(&mut logging::Print, logging::Problem::Warning, "Can't send to state manager");
    }
}


pub type EventLoop = event_loop::driver::Threaded<state::Application>;


pub(crate) fn apply_set_layout(
    set_layout: commands::SetLayout,
    popover: &actors::popover::Destination,
    hint_manager: c::HintManager,
) {
    use crate::actors::{Destination, popover};
    let animation::Contents {
        name,
        kind,
        overlay_name,
        purpose,
    } = set_layout.description;
    popover.send(popover::Event::Overlay(overlay_name.clone()));
    let layout = loading::load_layout(&name, kind, purpose, &overlay_name);
    let layout = Box::into_raw(Box::new(layout));
    // CSS can't express "+" in the class
    let name = overlay_name.unwrap_or(name).replace('+', "_");
    let name = std::ffi::CString::new(name).unwrap_or_else(|_| std::ffi::CString::new("").unwrap());
    unsafe {
        // Take out the pointer to a temp variable so that it outlives the set_layout call.
        let name = name.as_ptr();
        c::eekboard_context_service_set_layout(hint_manager, name, layout, 0);
    }
}


pub mod commands {
    use crate::animation;
    #[derive(Clone, Debug)]
    pub struct SetLayout {
        pub description: animation::Contents,
    }
}

/// The commands consumed by the main loop,
/// to be sent out to external components.
#[derive(Clone)]
pub struct Commands {
    pub panel_visibility: Option<panel::Command>,
    pub dbus_visible_set: Option<bool>,
    pub layout_selection: Option<commands::SetLayout>,
}
