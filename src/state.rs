/* Copyright (C) 2021,2022 Purism SPC
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

/*! Application-wide state is stored here.
 * It's driven by the loop defined in the loop module. */

use crate::actors::external::debug;
use crate::animation;
use crate::event_loop;
use crate::event_loop::ActorState;
use crate::imservice_v1::{ ContentHint, ContentPurpose };
use crate::layout::ArrangementKind;
use crate::main;
use crate::main::Commands;
use crate::outputs;
use crate::outputs::{Millimeter, OutputId, OutputState};
use crate::panel;
use crate::panel::PixelSize;
use crate::popover;
use crate::resources;
use gio::Settings;
use gio::prelude::SettingsExt;
use std::cmp;
use std::collections::HashMap;
use std::time::Instant;


#[derive(Clone, Copy, Debug)]
pub enum Presence {
    Present,
    Missing,
}

#[derive(Clone, Debug)]
pub struct InputMethodDetails {
    pub hint: ContentHint,
    pub purpose: ContentPurpose,
}

#[derive(Clone, Debug)]
pub enum InputMethod {
    Active(InputMethodDetails),
    InactiveSince(Instant),
}

#[derive(Clone, Debug)]
pub enum LayoutSource {
    Xkb,
    Other(String),
}

impl From<String> for LayoutSource {
    fn from(v: String) -> Self {
        if v.as_str() == "xkb" {
            LayoutSource::Xkb
        } else {
           LayoutSource::Other(v)
        }
    }
}

/// The user's preferred system layout
#[derive(Clone, Debug)]
pub struct LayoutChoice {
    pub name: String,
    pub source: LayoutSource,
}

/// Incoming events.
/// This contains events that cause a change to the internal state.
#[derive(Clone, Debug)]
pub enum Event {
    InputMethod(InputMethod),
    Visibility(visibility::Event),
    PhysicalKeyboard(Presence),
    Output(outputs::Event),
    LayoutChoice(LayoutChoice),
    OverlayChanged(popover::LayoutId),
    Debug(debug::Event),
    /// Event triggered because a moment in time passed.
    /// Use to animate state transitions.
    /// The value is the ideal arrival time.
    TimeoutReached(Instant),
    /// Event triggered when gsettings values change.
    /// Causes the keyboard layout to be refreshed with new settings.
    SettingsChanged,
}

impl event_loop::Event for Event {
    fn new_timeout_reached(when: Instant) -> Self {
        Self::TimeoutReached(when)
    }

    fn get_timeout_reached(&self) -> Option<Instant> {
        match self {
            Self::TimeoutReached(when) => Some(*when),
            _ => None,
        }
    }
}

impl From<InputMethod> for Event {
    fn from(im: InputMethod) -> Self {
        Self::InputMethod(im)
    }
}

impl From<outputs::Event> for Event {
    fn from(ev: outputs::Event) -> Self {
        Self::Output(ev)
    }
}

pub mod visibility {
    #[derive(Clone, Debug)]
    pub enum Event {
        /// User requested the panel to show
        ForceVisible,
        /// The user requested the panel to go down
        ForceHidden,
        /// Return to automatic visibility based on input focus
        Automatic,
    }

    #[derive(Clone, PartialEq, Debug, Copy)]
    pub enum State {
        /// Last interaction was user forcing the panel to go visible
        ForcedVisible,
        /// Last interaction was user forcing the panel to hide
        ForcedHidden,
        /// Last interaction was the input method changing active state
        NotForced,
    }
}

/// The outwardly visible state.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub panel: animation::Outcome,
    pub im: InputMethod,
}

impl event_loop::Outcome for Outcome {
    type Commands = Commands;
    /// Returns the commands needed to apply changes as required by the new state.
    /// This implementation doesn't actually take the old state into account,
    /// instead issuing all the commands as needed to reach the new state.
    /// The receivers of the commands bear the burden
    /// of checking if the commands end up being no-ops.
    fn get_commands_to_reach(&self, new_state: &Self) -> Commands {
// FIXME: handle switching outputs
        let (dbus_visible_set, panel_visibility) = match new_state.panel {
            animation::Outcome::Visible{output, height, ..}
                => (Some(true), Some(panel::Command::Show{output, height})),
            animation::Outcome::Hidden => (Some(false), Some(panel::Command::Hide)),
        };

        // Compare the old and new states as not to flood with updates,
        // which may look up in the file system.
        use crate::animation::Outcome::*;
        let layout_selection = match (&self.panel, &new_state.panel) {
            (_, animation::Outcome::Hidden) => None,
            (animation::Outcome::Hidden, Visible { contents: new_contents, .. }) => {
                Some(main::commands::SetLayout {
                    description: new_contents.clone(),
                })
            }
            (
                Visible { contents: old_contents, .. },
                Visible { contents: new_contents, .. },
            ) => {
                if old_contents != new_contents {
                    Some(main::commands::SetLayout {
                        description: new_contents.clone(),
                    })
                } else {
                    None
                }
            }
        };
   

        Commands {
            panel_visibility,
            dbus_visible_set,
            layout_selection,
        }
    }
}

/// The actual logic of the program.
/// At this moment, limited to calculating visibility and IM hints.
///
/// It keeps the panel visible for a short time period after each hide request.
/// This prevents flickering on quick successive enable/disable events.
/// It does not treat user-driven hiding in a special way.
///
/// This is the "functional core".
/// All state changes return the next state and the optimal time for the next check.
///
/// This state tracker can be driven by any event loop.
#[derive(Clone, Debug)]
pub struct Application {
    pub im: InputMethod,
    pub visibility_override: visibility::State,
    pub physical_keyboard: Presence,
    pub debug_mode_enabled: bool,
    /// The output on which the panel should appear.
    /// This is stored as part of the state
    /// because it's not clear how to derive the output from the rest of the state.
    /// It should probably follow the focused input,
    /// but not sure about being allowed on non-touch displays.
    pub preferred_output: Option<OutputId>,
    pub outputs: HashMap<OutputId, OutputState>,
    /// We presume that the system always has some preference,
    /// even though we receive the preference after init,
    /// and we might not receive one at all (gsettings missing).
    /// Then a default is used.
    pub layout_choice: LayoutChoice,
    /// Manual override of the system layout
    pub overlay_layout: Option<popover::LayoutId>,
}

/// Compute the panel height in pixels as a percentage of the available
/// screen height, capped at the available height so 100 % never exceeds
/// the screen.
fn panel_height_from_percentage(available_height: f64, scale_pct: f64) -> u32 {
    (available_height * scale_pct / 100.0)
        .min(available_height)
    .ceil() as u32
}

impl Application {
    /// A conservative default, ignoring the actual state of things.
    /// It will initially show the keyboard for a blink.
    // The ignorance might actually be desired,
    // as it allows for startup without waiting for a system check.
    // The downside is that adding actual state should not cause transitions.
    // Another acceptable alternative is to allow explicitly uninitialized parts.
    pub fn new(now: Instant) -> Self {
        // Read the preferred overlay from gsettings
        let preferred_overlay = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard")
            .string("preferred-overlay");

        // Validate that preferred_overlay is a valid overlay name.
        // If it's empty or not a valid overlay, default to empty string.
        let valid_overlay = resources::get_overlays()
            .contains(&preferred_overlay.as_str());
        
        let preferred_overlay = if preferred_overlay.is_empty() || !valid_overlay {
            String::new()
        } else {
            preferred_overlay.to_string()
        };

        let overlay_layout = if preferred_overlay.is_empty() {
            None
        } else {
            Some(popover::LayoutId::Local(preferred_overlay.clone()))
        };

        Self {
            im: InputMethod::InactiveSince(now),
            visibility_override: visibility::State::NotForced,
            physical_keyboard: Presence::Missing,
            debug_mode_enabled: false,
            preferred_output: None,
            outputs: Default::default(),
            layout_choice: LayoutChoice {
                name: String::from("us"),
                source: LayoutSource::Xkb,
            },
            overlay_layout,
        }
    }

    pub fn apply_event(self, event: Event, now: Instant) -> Self {
        if self.debug_mode_enabled {
            println!(
                "Received event:
{:#?}",
                event,
            );
        }
        let state = match event {
            Event::Debug(dbg) => Self {
                debug_mode_enabled: match dbg {
                    debug::Event::Enable => true,
                    debug::Event::Disable => false,
                },
                ..self
            },

            Event::TimeoutReached(_) => self,

            Event::Visibility(visibility) => Self {
                visibility_override: match visibility {
                    visibility::Event::ForceHidden => visibility::State::ForcedHidden,
                    visibility::Event::ForceVisible => visibility::State::ForcedVisible,
                    visibility::Event::Automatic => visibility::State::NotForced,
                },
                ..self
            },

            Event::PhysicalKeyboard(presence) => Self {
                physical_keyboard: presence,
                ..self
            },

            Event::Output(outputs::Event { output, change }) => {
                let mut app = self;
                match change {
                    outputs::ChangeType::Altered(state) => {
                        app.outputs.insert(output, state);
                        if app.preferred_output.is_none() {
                            app.preferred_output = Some(output);
                        }
                    },
                    outputs::ChangeType::Removed => {
                        app.outputs.remove(&output);
                        if app.preferred_output == Some(output) {
                            // There's currently no policy to choose one output over another,
                            // so just take whichever comes first.
                            app.preferred_output = app.outputs.keys().next().map(|output| *output);
                        }
                    },
                };
                app
            },

            Event::InputMethod(new_im)
            => match (self.im.clone(), new_im, self.visibility_override) {
                (InputMethod::Active(_old), InputMethod::Active(new_im), _)
                => Self {
                    im: InputMethod::Active(new_im),
                    ..self
                },
                // Keep ForcedHidden active even when a text field gains focus,
                // so sm.puri.OSK0 SetVisible(false) continues suppressing Auto-show
                // until SetVisible(true) is called.
                (InputMethod::InactiveSince(_old), InputMethod::Active(new_im), visibility::State::ForcedHidden)
                => Self {
                    im: InputMethod::Active(new_im),
                    visibility_override: visibility::State::ForcedHidden,
                    ..self
                },
                (InputMethod::InactiveSince(_old), InputMethod::Active(new_im), _)
                => Self {
                    im: InputMethod::Active(new_im),
                    visibility_override: visibility::State::NotForced,
                    ..self
                },
                // Preserve ForcedHidden when input focus is lost too,
                // while still avoiding the hide-timeout animation.
                (InputMethod::Active(_old), InputMethod::InactiveSince(_since), visibility::State::ForcedHidden)
                => Self {
                    im: InputMethod::InactiveSince(now - animation::HIDING_TIMEOUT * 2),
                    visibility_override: visibility::State::ForcedHidden,
                    ..self
                },
                (InputMethod::Active(_old), InputMethod::InactiveSince(since), _)
                => Self {
                    im: InputMethod::InactiveSince(since),
                    visibility_override: visibility::State::NotForced,
                    ..self
                },
                (InputMethod::InactiveSince(old), InputMethod::InactiveSince(_new), _)
                => Self {
                    im: InputMethod::InactiveSince(old),
                    ..self
                },
            },
            
            Event::LayoutChoice(layout_choice) => {
                if layout_choice.name.is_empty() {
                    return self;
                }
                // When the system keyboard layout changes (from gsettings),
                // preserve the user's overlay preference. The overlay is stored
                // separately via OverlayChanged event.
                // Only clear the overlay when the user explicitly selects a custom
                // layout from a file (which uses "file" as the source).
                match &layout_choice.source {
                    LayoutSource::Xkb => {
                        // System/XKB layout change - preserve overlay
                        Self {
                            layout_choice,
                            ..self
                        }
                    },
                    LayoutSource::Other(v) if v == "file" => {
                        // User selected custom layout - clear overlay
                        let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
                        let _ = settings.set_string("preferred-overlay", "");
                        settings.apply();
                        Self {
                            layout_choice,
                            overlay_layout: None,
                            ..self
                        }
                    },
                    LayoutSource::Other(_) => {
                        // Other system layout (e.g., from IBus, compose, etc.) - preserve overlay
                        Self {
                            layout_choice,
                            ..self
                        }
                    }
                }
            },
            
            Event::OverlayChanged(overlay_layout) => {
                // Save the overlay to gsettings
                let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
                match &overlay_layout {
                    popover::LayoutId::Local(name) => {
                        let _ = settings.set_string("preferred-overlay", name);
                    },
                    _ => {
                        // For non-local overlays (System, Custom), clear the preference
                        let _ = settings.set_string("preferred-overlay", "");
                    }
                }
                settings.apply();
                Self {
                    overlay_layout: Some(overlay_layout),
                    ..self
                }
            },

            // Settings changed - this doesn't modify internal state directly,
            // but the outcome calculation reads settings fresh each time,
            // so this event will trigger a refresh of the layout dimensions.
            Event::SettingsChanged => {
                eprintln!("[wheekboard] SettingsChanged event received");
                if self.debug_mode_enabled {
                    let gsettings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
                    let h_scale = gsettings.double("scale-in-horizontal-screen-orientation");
                    let v_scale = gsettings.double("scale-in-vertical-screen-orientation");
                    let fit_panel = gsettings.boolean("layout-shape-changes-to-fit-panel");
                    let display = gsettings.string("preferred-display");
                    eprintln!("[wheekboard] Settings: h_scale={}, v_scale={}, fit_panel={}, display={:?}",
                        h_scale, v_scale, fit_panel, display);
                }
                self
            },
        };

        if state.debug_mode_enabled {
            println!(
                "State is now:
{:#?}
Outcome:
{:#?}",
                state,
                state.get_outcome(now),
            );
        }
        state
    }

    fn get_preferred_height_and_arrangement(output: &OutputState)
        -> Option<(PixelSize, ArrangementKind)>
    {
        output.get_pixel_size()
            .map(|px_size| {
                // Assume isotropy.
                // Pixel / Millimeter

                let screen_width = output.get_physical_size().unwrap().width.unwrap_or(Millimeter(60));
                let screen_height = output.get_physical_size().unwrap().height.unwrap_or(Millimeter(120));
                let screen_size_short_side = cmp::min(screen_width, screen_height);

                let gsettings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
                let scale_setting_horizontal = gsettings.double("scale-in-horizontal-screen-orientation");
                let scale_setting_vertical = gsettings.double("scale-in-vertical-screen-orientation");

                // Choose the layout arrangement based on the screen's physical dimensions.
                // This must match `eek_gtk_keyboard.c::get_type`.
                // TODO: query layout database and choose one directly
                let arrangement = if screen_width < screen_height && screen_size_short_side < Millimeter(115) {
                    ArrangementKind::Base
                } else {
                    ArrangementKind::Wide
                };

                // The scale setting is a percentage of the available screen height.
                // 100 % means the panel takes up the full available screen height,
                // 50 % means half the available screen height, and so on.
                //
                // The percentage is of the full output height.  Ideally it would be relative
                // to the available area excluding the taskbar (shell panel) on the primary
                // display, so that 100 % never covers the taskbar, but Wayland does not
                // provide a standard way to query the taskbar height or the primary output.
                // The compositor's exclusive-zone handling (the keyboard requests an exclusive
                // zone anchored at the bottom) is what keeps the keyboard from overlapping
                // other full-screen layers in practice.
                let available_height = px_size.height as f64;
                let scale_pct = if screen_width < screen_height {
                    scale_setting_vertical
                } else {
                    scale_setting_horizontal
                };
                (
                    PixelSize {
                        factor: if output.fractional_scale > 0.0 {
                            output.fractional_scale
                        } else {
                            output.scale as f64
                        },
                        // Set the height of the panel for the layout as a percentage
                        // of the available screen height.  Use ceil() to round up fractional
                        // pixel heights, ensuring consistent physical size at fractional scaling.
                        // Cap at the available height so 100 % never exceeds the screen.
                        pixels: panel_height_from_percentage(available_height, scale_pct),
                    },
                    arrangement,
                )
            })
    }
    /// Returns layout name, overlay name
    fn get_layout_names(&self) -> (String, Option<String>) {
        (
            String::from(match &self.overlay_layout {
                Some(popover::LayoutId::System { name, .. }) => name,
                _ => &self.layout_choice.name,
            }),
            match &self.overlay_layout {
                Some(popover::LayoutId::Local(name)) => Some(name.clone()),
                _ => None,
            },
        )
    }

    fn resolve_preferred_output(&self) -> Option<OutputId> {
        let gsettings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        let preferred_display = gsettings.string("preferred-display");

        if preferred_display.is_empty() {
            // Validate that preferred_output actually exists
            return self.preferred_output.filter(|&output| self.outputs.contains_key(&output));
        }

        for (output_id, output_state) in self.outputs.iter() {
            if output_state.name.as_deref() == Some(preferred_display.as_str()) {
                return Some(*output_id);
            }
        }

        if let Ok(index) = preferred_display.parse::<usize>() {
            let outputs_list: Vec<_> = self.outputs.iter().collect();
            if index < outputs_list.len() {
                return Some(*outputs_list[index].0);
            }
        }

        // Return preferred_output only if it still exists
        self.preferred_output.filter(|&output| self.outputs.contains_key(&output))
    }
}

impl ActorState for Application {
    type Event = Event;
    type Outcome = Outcome;
    
    fn apply_event(self, e: Self::Event, time: Instant) -> Self {
        Self::apply_event(self, e, time)
    }
    
    fn get_outcome(&self, now: Instant) -> Outcome {
        // FIXME: include physical keyboard presence
        let effective_preferred_output = self.resolve_preferred_output();
        Outcome {
            panel: match effective_preferred_output {
                None => animation::Outcome::Hidden,
                Some(output) => {
                    let (height, arrangement) = match self.outputs.get(&output) {
                        Some(output_state) => Self::get_preferred_height_and_arrangement(output_state)
                            .unwrap_or((
                                PixelSize{pixels: 0, factor: 1.0},
                                ArrangementKind::Base,
                            )),
                        None => {
                            // Output not found (maybe removed), go invisible instead of crashing
                            return Outcome {
                                panel: animation::Outcome::Hidden,
                                im: self.im.clone(),
                            };
                        }
                    };
                    let (layout_name, overlay) = self.get_layout_names();
        
                    let visible = animation::Outcome::Visible{
                        output,
                        height,
                        contents: animation::Contents {
                            kind: arrangement,
                            name: layout_name,
                            overlay_name: overlay,
                            purpose: match self.im {
                                InputMethod::Active(InputMethodDetails { purpose, .. }) => purpose,
                                InputMethod::InactiveSince(_) => ContentPurpose::Normal,
                            },
                        }
                    };

                    let manual_visibility = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard").string("visibility");
                    let ignore_physical_keyboard = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard").boolean("ignore-physical-keyboard");
                    match manual_visibility.as_str() {
                        "Show" => visible,
                        "Hide" => animation::Outcome::Hidden,
                        _ => {
                            // Effective physical keyboard presence:
                            // If ignore-physical-keyboard is true, treat Present as Missing.
                            let effective_physical_keyboard = if ignore_physical_keyboard {
                                Presence::Missing
                            } else {
                                self.physical_keyboard
                            };
                            match (effective_physical_keyboard, self.visibility_override) {
                                (_, visibility::State::ForcedHidden) => animation::Outcome::Hidden,
                                (_, visibility::State::ForcedVisible) => visible,
                                (Presence::Present, visibility::State::NotForced) => animation::Outcome::Hidden,
                                (Presence::Missing, visibility::State::NotForced) => match self.im {
                                    InputMethod::Active(_) => visible,
                                    InputMethod::InactiveSince(since) => {
                                        if now < since + animation::HIDING_TIMEOUT { visible }
                                        else { animation::Outcome::Hidden }
                                    },
                                },
                            }
                        }
                    }
                }
            },
            im: self.im.clone(),
        }
    }

    /// Returns the next time to update the outcome.
    fn get_next_wake(&self, now: Instant) -> Option<Instant> {
        // When a manual visibility override is active, there is no
        // automatic hide animation to wait for.
        let manual_visibility = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard").string("visibility");
        if manual_visibility != "Auto" {
            return None;
        }
        match self {
            Self {
                visibility_override: visibility::State::NotForced,
                im: InputMethod::InactiveSince(since),
                ..
            } => {
                let anim_end = *since + animation::HIDING_TIMEOUT;
                if now < anim_end { Some(anim_end) }
                else { None }
            }
            _ => None,
        }
    }
}


#[cfg(test)]
pub mod test {
    use super::*;
    use crate::outputs::c::WlOutput;
    use std::time::Duration;

    fn imdetails_new() -> InputMethodDetails {
        InputMethodDetails {
            purpose: ContentPurpose::Normal,
            hint: ContentHint::NONE,
        }
    }

    fn fake_output_id(id: usize) -> OutputId {
        OutputId(unsafe {
            std::mem::transmute::<_, WlOutput>(id)
        })
    }

    pub fn application_with_fake_output(start: Instant) -> Application {
        let id = fake_output_id(1);
        let mut outputs = HashMap::new();
        outputs.insert(
            id,
            OutputState {
                current_mode: None,
                geometry: None,
                scale: 1,
                fractional_scale: 0.0,
                name: None,
                description: None,
            },
        );
        Application {
            preferred_output: Some(id),
            outputs,
            ..Application::new(start)
        }
    }

    /// Test the original delay scenario: no flicker on quick switches.
    #[test]
    fn avoid_hide() {
        let start = Instant::now(); // doesn't matter when. It would be better to have a reproducible value though
        let mut now = start;
        let state = Application {
            im: InputMethod::Active(imdetails_new()),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };

        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);
        // Check 100ms at 1ms intervals. It should remain visible.
        for _i in 0..100 {
            now += Duration::from_millis(1);
            assert_matches!(
                state.get_outcome(now).panel,
                animation::Outcome::Visible{..},
                "Hidden when it should remain visible: {:?}",
                now.saturating_duration_since(start),
            )
        }

        let state = state.apply_event(Event::InputMethod(InputMethod::Active(imdetails_new())), now);

        assert_matches!(
            state.get_outcome(now).panel,
            animation::Outcome::Visible{..}
        );
    }

    /// Make sure that hiding works when input method goes away
    #[test]
    fn hide() {
        let start = Instant::now(); // doesn't matter when. It would be better to have a reproducible value though
        let mut now = start;
        let state = Application {
            im: InputMethod::Active(imdetails_new()),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };
        
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);

        while let animation::Outcome::Visible{..} = state.get_outcome(now).panel {
            now += Duration::from_millis(1);
            assert!(
                now < start + Duration::from_millis(250),
                "Hiding too slow: {:?}",
                now.saturating_duration_since(start),
            );
        }
    }
    
    /// Check against the false showing bug.
    /// Expectation: it will get hidden and not appear again
    #[test]
    fn false_show() {
        let start = Instant::now(); // doesn't matter when. It would be better to have a reproducible value though
        let mut now = start;
        let state = Application {
            im: InputMethod::Active(imdetails_new()),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };
        // This reflects the sequence from Wayland:
        // disable, disable, enable, disable
        // all in a single batch.
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);
        let state = state.apply_event(Event::InputMethod(InputMethod::Active(imdetails_new())), now);
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);

        while let animation::Outcome::Visible{..} = state.get_outcome(now).panel {
            now += Duration::from_millis(1);
            assert!(
                now < start + Duration::from_millis(250),
                "Still not hidden: {:?}",
                now.saturating_duration_since(start),
            );
        }
        
        // One second without appearing again
        for _i in 0..1000 {
            now += Duration::from_millis(1);
            assert_eq!(
                state.get_outcome(now).panel,
                animation::Outcome::Hidden,
                "Appeared unnecessarily: {:?}",
                now.saturating_duration_since(start),
            );
        }
    }

    #[test]
    fn force_visible() {
        let start = Instant::now(); // doesn't matter when. It would be better to have a reproducible value though
        let mut now = start;
        let state = Application {
            im: InputMethod::InactiveSince(now),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };
        now += Duration::from_secs(1);

        let state = state.apply_event(Event::Visibility(visibility::Event::ForceVisible), now);
        assert_matches!(
            state.get_outcome(now).panel,
            animation::Outcome::Visible{..},
            "Failed to show: {:?}",
            now.saturating_duration_since(start),
        );
        
        now += Duration::from_secs(1);
        let state = state.apply_event(Event::InputMethod(InputMethod::Active(imdetails_new())), now);
        now += Duration::from_secs(1);
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);
        now += Duration::from_secs(1);

        assert_eq!(
            state.get_outcome(now).panel,
            animation::Outcome::Hidden,
            "Failed to release forced visibility: {:?}",
            now.saturating_duration_since(start),
        );
    }

    #[test]
    fn automatic_visibility_resumes_after_manual_hide() {
        let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        settings
            .set_string("visibility", "Auto")
            .expect("visibility setting should accept Auto");

        let now = Instant::now();
        let state = Application {
            im: InputMethod::InactiveSince(now),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(now)
        };
        let state = state.apply_event(
            Event::Visibility(visibility::Event::ForceHidden),
            now,
        );
        let state = state.apply_event(
            Event::InputMethod(InputMethod::Active(imdetails_new())),
            now,
        );
        assert_eq!(state.get_outcome(now).panel, animation::Outcome::Hidden);

        let state = state.apply_event(
            Event::Visibility(visibility::Event::Automatic),
            now,
        );
        assert_matches!(state.get_outcome(now).panel, animation::Outcome::Visible { .. });
    }

    #[test]
    fn keyboard_present() {
        // Test that when ignore-physical-keyboard is false, the keyboard hides
        // when a physical keyboard is present
        let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        settings.set_boolean("ignore-physical-keyboard", false);

        let start = Instant::now(); // doesn't matter when. It would be better to have a reproducible value though
        let mut now = start;
        let state = Application {
            im: InputMethod::Active(imdetails_new()),
            physical_keyboard: Presence::Missing,
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };
        now += Duration::from_secs(1);

        let state = state.apply_event(Event::PhysicalKeyboard(Presence::Present), now);
        assert_eq!(
            state.get_outcome(now).panel,
            animation::Outcome::Hidden,
            "Failed to hide when physical keyboard present and ignored=false: {:?}",
            now.saturating_duration_since(start),
        );
        
        now += Duration::from_secs(1);
        let state = state.apply_event(Event::InputMethod(InputMethod::InactiveSince(now)), now);
        now += Duration::from_secs(1);
        let state = state.apply_event(Event::InputMethod(InputMethod::Active(imdetails_new())), now);

        assert_eq!(
            state.get_outcome(now).panel,
            animation::Outcome::Hidden,
            "Failed to remain hidden when ignored=false: {:?}",
            now.saturating_duration_since(start),
        );

        now += Duration::from_secs(1);
        let state = state.apply_event(Event::PhysicalKeyboard(Presence::Missing), now);

        assert_matches!(
            state.get_outcome(now).panel,
            animation::Outcome::Visible{..},
            "Failed to appear when physical keyboard absent and ignored=false: {:?}",
            now.saturating_duration_since(start),
        );
    }

    #[test]
    fn keyboard_present_ignored() {
        // Test that when ignore-physical-keyboard is true (default), the keyboard
        // can open even when a physical keyboard is detected
        let settings = Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        settings.set_boolean("ignore-physical-keyboard", true);

        let start = Instant::now();
        let mut now = start;
        let state = Application {
            im: InputMethod::Active(imdetails_new()),
            physical_keyboard: Presence::Present,  // Physical keyboard is present
            visibility_override: visibility::State::NotForced,
            ..application_with_fake_output(start)
        };

        // With ignore-physical-keyboard=true and a physical keyboard present,
        // the keyboard should be able to open (visibility is NotForced and IM is Active)
        let outcome = state.get_outcome(now);
        assert_matches!(
            outcome.panel,
            animation::Outcome::Visible{..},
            "Keyboard should be visible when ignored=true even with physical keyboard"
        );
    }

// scaling-tests
    /// Test that the panel height is the requested percentage of the
    /// available screen height.
    ///
    /// The scale setting is a percentage of screen height:
    ///   100 % -> full available height
    ///    50 % -> half the available height
    ///   0 %   -> zero height
    ///
    /// Values above 100 % are clamped to the available height, so the panel
    /// never exceeds the screen.
    /// Test the panel-height percentage computation directly, without
    /// involving GSettings (so these tests are safe to run in parallel).
    fn panel_height_percentage_test(available_height: f64, scale_pct: f64, expected_pixels: u32) {
        assert_eq!(
            panel_height_from_percentage(available_height, scale_pct),
            expected_pixels,
            "panel height percentage computation is different.",
        );
    }

    #[test]
    fn panel_height_100_percent_is_full_height() {
        panel_height_percentage_test(2400.0, 100.0, 2400);
    }

    #[test]
    fn panel_height_50_percent_is_half_height() {
        panel_height_percentage_test(2400.0, 50.0, 1200);
    }

    #[test]
    fn panel_height_25_percent_is_quarter_height() {
        panel_height_percentage_test(2400.0, 25.0, 600);
    }

    #[test]
    fn panel_height_0_percent_is_zero_height() {
        panel_height_percentage_test(2400.0, 0.0, 0);
    }

    #[test]
    fn panel_height_above_100_percent_is_clamped_to_full_height() {
        panel_height_percentage_test(2400.0, 150.0, 2400);
    }

    #[test]
    fn panel_height_rounds_up_fractional_pixels() {
        panel_height_percentage_test(1000.0, 33.0, 330);
        panel_height_percentage_test(1000.0, 33.3, 333);
    }

    /// End-to-end check: with the default scale setting the panel
    /// takes up the expected portion of screen height.
    /// Landscape (horizontal) default is 40%, portrait (vertical) default is 30%.
    #[test]
    fn default_scale_is_expected_height() {
        use crate::outputs::{Mode, Geometry, c, Size};

        let output = OutputState {
            current_mode: Some(Mode { width: 1080, height: 2400 }),
            geometry: Some(Geometry {
                transform: c::Transform::Normal,
                phys_size: Size {
                    width: Some(Millimeter(1080)),
                    height: Some(Millimeter(2400)),
                },
            }),
            scale: 1,
            fractional_scale: 0.0,
            name: None,
            description: None,
        };

        assert_eq!(
            Application::get_preferred_height_and_arrangement(&output),
            Some((
                PixelSize {
                    factor: 1.0,
                    pixels: 720, // 2400 * 30 / 100 = 720 (portrait uses vertical scale 30%)
                },
                ArrangementKind::Wide,
            )),
        );
    }
}
