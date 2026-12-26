/*! The layout chooser popover */

use gio;
use gtk;
use std::cmp::Ordering;
use std::fs;
use std::process::Command;
use crate::actors;
use crate::data::loading;
use crate::layout::c::{ Bounds, EekGtkKeyboard };
use crate::locale::{ OwnedTranslation, compare_current_locale };
use crate::logging;
use crate::receiver;
use crate::resources;
use crate::state;

// Traits
use gio::prelude::ActionMapExt;
use gio::prelude::SettingsExt;
use glib::translate::FromGlibPtrNone;
use glib::variant::ToVariant;
use gtk::prelude::*;
use crate::logging::Warn;

/// Get version information from environment variables set by the C code
fn get_version_info() -> (String, String) {
    let version = std::env::var("WHEEKBOARD_VERSION").unwrap_or_else(|_| "unknown".to_string());
    let git_sha = std::env::var("WHEEKBOARD_VERSION_GIT").unwrap_or_else(|_| "unknown".to_string());
    (version, git_sha)
}

pub mod c {
    use std::os::raw::c_char;

    #[allow(dead_code)]
    extern "C" {
        pub fn popover_open_settings_panel(panel: *const c_char);
        pub fn squeek_quit();
    }
}

mod variants {
    use glib;
    use glib::Variant;
    use glib_sys;
    use std::os::raw::c_char;

    use glib::ToVariant;
    use glib::translate::FromGlibPtrFull;
    use glib::translate::FromGlibPtrNone;
    use glib::translate::ToGlibPtr;

    /// Unpacks tuple & array variants
    fn get_items(items: glib::Variant) -> Vec<glib::Variant> {
        let variant_naked = items.to_glib_none().0;
        let count = unsafe { glib_sys::g_variant_n_children(variant_naked) };
        (0..count).map(|index| 
            unsafe {
                glib::Variant::from_glib_full(
                    glib_sys::g_variant_get_child_value(variant_naked, index)
                )
            }
        ).collect()
    }

    /// Unpacks "a(ss)" variants
    pub fn get_tuples(items: glib::Variant) -> Vec<(String, String)> {
        get_items(items)
            .into_iter()
            .map(get_items)
            .map(|v| {
                (
                    v[0].get::<String>().unwrap(),
                    v[1].get::<String>().unwrap(),
                )
            })
            .collect()
    }

    /// "a(ss)" variant
    /// Rust doesn't allow implementing existing traits for existing types
    pub struct ArrayPairString(pub Vec<(String, String)>);
    
    impl ToVariant for ArrayPairString {
        fn to_variant(&self) -> Variant {
            let tspec = "a(ss)".to_glib_none();
            let builder = unsafe {
                let vtype = glib_sys::g_variant_type_checked_(tspec.0);
                glib_sys::g_variant_builder_new(vtype)
            };
            let ispec = "(ss)".to_glib_none();
            for (a, b) in &self.0 {
                let a = a.to_glib_none();
                let b = b.to_glib_none();
                // string pointers are weak references
                // and will get silently invalidated
                // as soon as the source is out of scope
                {
                    let a: *const c_char = a.0;
                    let b: *const c_char = b.0;
                    unsafe {
                        glib_sys::g_variant_builder_add(
                            builder,
                            ispec.0,
                            a, b
                        );
                    }
                }
            }
            unsafe {
                let ret = glib_sys::g_variant_builder_end(builder);
                glib_sys::g_variant_builder_unref(builder);
                glib::Variant::from_glib_none(ret)
            }
        }
    }
}

pub fn get_settings(schema_name: &str) -> Option<gio::Settings> {
    let mut error_handler = logging::Print{};

    let ss = gio::SettingsSchemaSource::default();
    
    ss.or_warn(
            &mut error_handler,
            logging::Problem::Surprise,
            "No gsettings schemas installed.",
        )
        .and_then(|sss| 
            sss.lookup(schema_name, true)
                .or_warn(
                    &mut error_handler,
                    logging::Problem::Surprise,
                    &format!("Gsettings schema {} not installed", schema_name),
                )
        )
        .map(|_sschema| gio::Settings::new(schema_name))
}

/// Returns the system-configured input sources as `(kind, name)` pairs.
///
/// Prefers GNOME's `org.gnome.desktop.input-sources` gsettings, falling back
/// to KDE Plasma's `kxkbrc` configuration when GNOME is not available, and
/// finally to the current XKB layout from `setxkbmap -query` when neither
/// source has any sources configured.
fn get_input_sources() -> Vec<(String, String)> {
    if let Some(inputs) = get_gnome_input_sources() {
        return inputs;
    }
    let inputs = get_kde_input_sources();
    if !inputs.is_empty() {
        return inputs;
    }
    let inputs = get_system_fallback_layouts();
    inputs
}

/// Reads input sources from GNOME's `org.gnome.desktop.input-sources` gsettings.
/// Returns `None` when the schema is not installed, or when it has no sources
/// configured (e.g. on a KDE Plasma session where gsettings is empty), so the
/// caller can fall back to KDE's `kxkbrc`.
fn get_gnome_input_sources() -> Option<Vec<(String, String)>> {
    let settings = get_settings("org.gnome.desktop.input-sources")?;
    let inputs = settings.value("sources");
    let inputs = variants::get_tuples(inputs);
    if inputs.is_empty() {
        return None;
    }
    Some(inputs)
}

/// Parses KDE's kxkbrc file contents, returning the configured input sources.
///
/// KDE Plasma stores the configured keyboard layouts under the `[Layout]` group
/// as a comma-separated `LayoutList` such as `LayoutList=us,de,ru`.
fn parse_kde_input_sources(contents: &str) -> Vec<(String, String)> {
    let mut in_layout = false;
    let mut layout_list = None;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_layout = line == "[Layout]";
            continue;
        }
        if in_layout {
            let mut parts = line.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            let value = parts.next().unwrap_or("").trim();
            if key == "LayoutList" {
                layout_list = Some(value.to_string());
            }
        }
    }
    let layout_list = match layout_list {
        Some(list) => list,
        None => return Vec::new(),
    };
    layout_list
        .split(',')
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(|name| ("xkb".to_string(), name.to_string()))
        .collect()
}

/// KDE Plasma stores the configured keyboard layouts in
/// `$XDG_CONFIG_HOME/kxkbrc` (or `~/.config/kxkbrc`) under the `[Layout]` group,
/// as a comma-separated `LayoutList` such as `LayoutList=us,de,ru`.
fn get_kde_input_sources() -> Vec<(String, String)> {
    let path = match crate::xdg::config_path("kxkbrc") {
        Some(path) => path,
        None => return Vec::new(),
    };
    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(_error) => {
            return Vec::new();
        }
    };
    parse_kde_input_sources(&contents)
}

/// Last-resort fallback: reads the currently active XKB layout(s) from
/// `setxkbmap -query`. This ensures at least one layout is offered when
/// neither GNOME gsettings nor KDE kxkbrc have any sources configured.
/// Always returns at least "us" as a last resort.
fn get_system_fallback_layouts() -> Vec<(String, String)> {
    let fallback = vec![("xkb".to_string(), "us".to_string())];
    let output = match Command::new("setxkbmap").arg("-query").output() {
        Ok(output) => output,
        Err(_error) => {
            return fallback;
        }
    };
    if !output.status.success() {
        return fallback;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let layout_line = stdout.lines().find(|line| {
        line.trim_start().starts_with("layout:")
    });
    let layout_line = match layout_line {
        Some(line) => line,
        None => {
            return fallback;
        }
    };
    let value = layout_line.splitn(2, ':').nth(1).unwrap_or("").trim();
    let layouts: Vec<(String, String)> = value
        .split(',')
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .map(|name| ("xkb".to_string(), name.to_string()))
        .collect();
    
    if layouts.is_empty() {
        fallback
    } else {
        layouts
    }
}

/// Finds the `[Layout]` section in an ini-style file, returning the range of
/// line indices `[start, end)` covering the header through the last line before
/// the next section header (or end of file).
fn find_layout_section(lines: &[String]) -> Option<(usize, usize)> {
    let mut header: Option<usize> = None;
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if let Some(start) = header {
                return Some((start, i));
            }
            if trimmed == "[Layout]" {
                header = Some(i);
            }
        }
    }
    header.map(|start| (start, lines.len()))
}

/// Returns the new kxkbrc file contents with `name` selected as the active
/// layout.
///
/// KDE keeps an ordered `LayoutList` and the active layout's index in `Use`.
/// This mirrors the GNOME behaviour by moving the selected layout to the front
/// of the list and marking it active. All layouts are stored as xkb layouts.
/// Any other keys in the `[Layout]` section are preserved.
fn kde_layout_contents(contents: &str, name: &str) -> String {
    let lines: Vec<String> = contents.lines().map(String::from).collect();

    // Existing layout names in order, if a [Layout] section is present.
    let mut names: Vec<String> = Vec::new();
    let section = find_layout_section(&lines);
    if let Some((start, end)) = section {
        for line in &lines[start..end] {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let mut parts = line.splitn(2, '=');
            let key = parts.next().unwrap_or("").trim();
            if key != "LayoutList" {
                continue;
            }
            let value = parts.next().unwrap_or("").trim();
            names = value
                .split(',')
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .collect();
            break;
        }
    }
    names.retain(|n| n != name);
    names.insert(0, name.to_string());

    let layout_list_line = format!("LayoutList={}", names.join(","));

    // Preserve any other keys in the [Layout] section, dropping LayoutList/Use.
    let mut other_keys: Vec<String> = Vec::new();
    if let Some((start, end)) = section {
        for line in &lines[start + 1..end] {
            let trimmed = line.trim();
            if trimmed.is_empty()
                || trimmed.starts_with('#')
                || trimmed.starts_with(';')
                || trimmed.starts_with("LayoutList=")
                || trimmed.starts_with("Use=")
            {
                continue;
            }
            other_keys.push(line.clone());
        }
    }

    let mut new_section: Vec<String> = Vec::new();
    new_section.push("[Layout]".to_string());
    new_section.push(layout_list_line);
    new_section.push("Use=0".to_string());
    new_section.extend(other_keys);

    let mut new_lines: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some((start, end)) = section {
            if i == start {
                new_lines.extend(new_section.iter().cloned());
                i = end;
                continue;
            }
        }
        new_lines.push(lines[i].clone());
        i += 1;
    }
    if section.is_none() {
        if !new_lines.is_empty() {
            new_lines.push(String::new());
        }
        new_lines.extend(new_section);
    }

    new_lines.join("\n") + "\n"
}

/// Writes the selected layout to KDE Plasma's `kxkbrc`.
fn set_kde_layout(kind: &str, name: &str) {
    let _ = kind; // KDE stores only xkb layout names; the kind is implicit.
    let path = match crate::xdg::config_path("kxkbrc") {
        Some(path) => path,
        None => return,
    };
    let contents = fs::read_to_string(&path).unwrap_or_default();
    let new_contents = kde_layout_contents(&contents, name);

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(error) = fs::write(&path, &new_contents) {
        log_print!(
            logging::Level::Warning,
            "Can't write KDE kxkbrc {:?}: {}",
            path,
            error,
        );
    }
}

fn set_layout(kind: &str, name: &str) {
    let settings = get_settings("org.gnome.desktop.input-sources");
    if let Some(settings) = settings {
        let kind = String::from(kind);
        let name = String::from(name);
        let inputs = settings.value("sources");

        let current = (kind.clone(), name.clone());
        let inputs = variants::get_tuples(inputs).into_iter()
            .filter(|t| t != &current);
        let inputs = vec![(kind, name)].into_iter()
            .chain(inputs).collect();
        let _ = settings.set_value(
            "sources",
            &variants::ArrayPairString(inputs).to_variant(),
        );
        settings.apply();
    } else {
        set_kde_layout(kind, name);
    }
}

/// A reference to what the user wants to see
#[derive(PartialEq, Clone, Debug)]
pub enum LayoutId {
    /// Affects the layout in system settings
    System {
        kind: String,
        name: String,
    },
    /// Only affects what this input method presents
    Local(String),
    /// A user-provided layout loaded from a file
    Custom(String),
}

impl LayoutId {
    fn get_name(&self) -> &str {
        match &self {
            LayoutId::System { kind: _, name } => name.as_str(),
            LayoutId::Local(name) => name.as_str(),
            LayoutId::Custom(name) => name.as_str(),
        }
    }
}

pub fn set_visible_layout(layout_id: &LayoutId) {
    match layout_id {
        LayoutId::System { kind, name } => {
            set_layout(kind, name);
        },
        _ => {},
    }
}

/// Returns the available layouts as `(display label, LayoutId)` pairs, sorted for
/// display. Mirrors the enumeration used by the layout popover.
pub fn list_layouts() -> Vec<(String, LayoutId)> {
    let inputs = get_input_sources();
    let system_layouts: Vec<LayoutId> = inputs.into_iter()
        .map(|(kind, name)| LayoutId::System { kind, name })
        .collect();
    let overlay_layouts: Vec<LayoutId> = resources::get_overlays().into_iter()
        .map(|name| LayoutId::Local(name.to_string()))
        .collect();
    let custom_layouts: Vec<LayoutId> = loading::get_custom_layouts().into_iter()
        .map(LayoutId::Custom)
        .collect();

    let translated_names = translate_layout_names(&system_layouts);
    let mut human_names: Vec<(OwnedTranslation, LayoutId)> = translated_names
        .into_iter()
        .zip(system_layouts.clone().into_iter())
        .collect();
    let custom_human: Vec<(OwnedTranslation, LayoutId)> = custom_layouts.iter()
        .map(|l| (OwnedTranslation(l.get_name().to_string()), l.clone()))
        .collect();
    human_names.extend(custom_human);
    let overlay_human: Vec<(OwnedTranslation, LayoutId)> = overlay_layouts.iter()
        .map(|l| (OwnedTranslation(l.get_name().to_string()), l.clone()))
        .collect();
    human_names.extend(overlay_human);
    human_names.sort_unstable_by(|(tr_a, layout_a), (tr_b, layout_b)| {
        match (layout_a, layout_b) {
            (LayoutId::Local(_), LayoutId::System { .. }) => Ordering::Greater,
            (LayoutId::System { .. }, LayoutId::Local(_)) => Ordering::Less,
            (LayoutId::Custom(_), LayoutId::System { .. }) => Ordering::Greater,
            (LayoutId::System { .. }, LayoutId::Custom(_)) => Ordering::Less,
            _ => compare_current_locale(&tr_a.0, &tr_b.0)
        }
    });
    human_names.into_iter().map(|(tr, l)| (tr.0, l)).collect()
}

/// Takes into account first any overlays, then system layouts from the list
fn get_current_layout(
    popover: &actors::popover::State,
    system_layouts: &Vec<LayoutId>,
) -> Option<LayoutId> {
    match &popover.overlay {
        Some(name) => Some(LayoutId::Local(name.into())),
        None => system_layouts.get(0).map(LayoutId::clone),
    }
}

/// Translates all provided layout names according to current locale,
/// for the purpose of display (i.e. errors will be caught and reported)
fn translate_layout_names(layouts: &Vec<LayoutId>) -> Vec<OwnedTranslation> {
    // `XkbInfo` being temporary means that its return values must be
    // copied, forcing the use of `OwnedTranslation`.
    enum Status {
        /// xkb names should get all translated here
        Translated(OwnedTranslation),
        /// Builtin names need builtin translations
        Remaining(String),
    }

    // Attempt to take all xkb names from gnome-desktop's xkb info.
    let xkb_translator = crate::locale::XkbInfo::new();

    let translated_names = layouts.iter()
        .map(|id| match id {
            LayoutId::System { name, kind: _ } => {
                xkb_translator.get_display_name(name)
                    .map(|s| Status::Translated(OwnedTranslation(s)))
                    .or_print(
                        logging::Problem::Surprise,
                        &format!("No display name for xkb layout {}", name),
                    ).unwrap_or_else(|| Status::Remaining(name.clone()))
            },
            LayoutId::Local (_) => unreachable!(),
            LayoutId::Custom(name) => Status::Remaining(name.clone()),
        });

    translated_names
        .map(|status| match status {
            Status::Remaining(name) => OwnedTranslation(name),
            Status::Translated(t) => t,
        })
        .collect()
}

pub fn open_settings_dialog(backend_name: &'static str) {
    let settings = match get_settings("com.gitlab.CalcProgrammer1.Wheekboard") {
        Some(s) => s,
        None => return,
    };
    // Keep the GSettings object alive for the lifetime of the dialog.
    let _leaked = Box::leak(Box::new(settings.clone()));

    let dialog = gtk::Dialog::new();
    dialog.set_title("Wheekboard Settings");
    dialog.add_button("Close", gtk::ResponseType::Close);
    dialog.set_default_response(gtk::ResponseType::Close);
    dialog.set_default_size(500, 400);

    let content = dialog.content_area();
    let grid = gtk::Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(12);
    grid.set_margin_top(12);
    grid.set_margin_bottom(12);
    grid.set_margin_start(12);
    grid.set_margin_end(12);

    let scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    scroll.add(&grid);
    content.pack_start(&scroll, true, true, 0);

    let mut row = 0;
    // Version information
    {
        let (version, git_sha) = get_version_info();
        let version_label = gtk::Label::new(Some(&format!("Version: {} (git: {})", version, git_sha)));
        version_label.set_halign(gtk::Align::Start);
        grid.attach(&version_label, 0, row, 2, 1);
        row += 1;
    }
    // Separator
    {
        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        grid.attach(&separator, 0, row, 2, 1);
        row += 1;
    }
    // active backend
    {
        let backend_display = match backend_name {
            "uinput" => "uinput",
            "wayland-v2" => "input method v2",
            _ => "input method v1",
        };
        let label = gtk::Label::new(Some("Active backend:"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let value_label = gtk::Label::new(Some(backend_display));
        value_label.set_halign(gtk::Align::Start);
        grid.attach(&value_label, 1, row, 1, 1);
        row += 1;
    }
    // scale horizontal
    {
        let label = gtk::Label::new(Some("Scale in horizontal orientation (%)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        scale.set_draw_value(true);
        // Read current value from gsettings and set on scale
        let current = settings.double("scale-in-horizontal-screen-orientation");
        scale.set_value(current);
        // Connect changes back to gsettings
        let settings_clone = settings.clone();
        scale.connect_value_changed(move |s| {
            let _ = settings_clone.set_double("scale-in-horizontal-screen-orientation", s.value());
        });
        grid.attach(&scale, 1, row, 1, 1);
        row += 1;
    }
    // scale vertical
    {
        let label = gtk::Label::new(Some("Scale in vertical orientation (%)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
        scale.set_draw_value(true);
        let current = settings.double("scale-in-vertical-screen-orientation");
        scale.set_value(current);
        let settings_clone = settings.clone();
        scale.connect_value_changed(move |s| {
            let _ = settings_clone.set_double("scale-in-vertical-screen-orientation", s.value());
        });
        grid.attach(&scale, 1, row, 1, 1);
        row += 1;
    }
    // fit panel
    {
        let label = gtk::Label::new(Some("Layouts stretch to fit panel"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let sw = gtk::Switch::new();
        settings.bind("layout-shape-changes-to-fit-panel", &sw, "active").build();
        grid.attach(&sw, 1, row, 1, 1);
        row += 1;
    }
    // preferred display
    {
        let label = gtk::Label::new(Some("Preferred display"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let entry = gtk::Entry::new();
        settings.bind("preferred-display", &entry, "text").build();
        grid.attach(&entry, 1, row, 1, 1);
        row += 1;
    }
    // visibility override
    {
        let label = gtk::Label::new(Some("Panel visibility"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let combo = gtk::ComboBoxText::new();
        for v in ["Auto", "Show", "Hide"].iter() {
            combo.append(Some(v), v);
        }
        settings.bind("visibility", &combo, "active-id").build();
        grid.attach(&combo, 1, row, 1, 1);
        row += 1;
    }
    // theme
    {
        let label = gtk::Label::new(Some("Keyboard theme"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let combo = gtk::ComboBoxText::new();
        for v in ["System", "Steam", "Light", "Dark"].iter() {
            combo.append(Some(v), v);
        }
        settings.bind("theme", &combo, "active-id").build();
        grid.attach(&combo, 1, row, 1, 1);
        row += 1;
    }
    // allow sliding
    {
        let label = gtk::Label::new(Some("Allow sliding between keys"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let sw = gtk::Switch::new();
        settings.bind("allow-sliding", &sw, "active").build();
        grid.attach(&sw, 1, row, 1, 1);
        row += 1;
    }
    // ignore physical keyboard
    {
        let label = gtk::Label::new(Some("Ignore physical keyboard presence"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let sw = gtk::Switch::new();
        settings.bind("ignore-physical-keyboard", &sw, "active").build();
        grid.attach(&sw, 1, row, 1, 1);
        row += 1;
    }
    // haptics backend
    {
        let label = gtk::Label::new(Some("Haptic feedback backend"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let combo = gtk::ComboBoxText::new();
        for v in ["auto", "direct", "feedbackd", "disabled"].iter() {
            combo.append(Some(v), v);
        }
        settings.bind("haptics-backend", &combo, "active-id").build();
        // Connect a callback to reconfigure haptics when the setting changes
        let _ = settings.connect_changed(Some("haptics-backend"), move |_settings, _key| {
            crate::haptics::reconfigure();
        });
        grid.attach(&combo, 1, row, 1, 1);
        row += 1;
    }
    // haptics press time
    {
        let label = gtk::Label::new(Some("Press haptic duration (ms)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let spin = gtk::SpinButton::with_range(0.0, 1000.0, 1.0);
        settings.bind("haptics-press-time", &spin, "value").build();
        grid.attach(&spin, 1, row, 1, 1);
        row += 1;
    }
    // haptics press strength
    {
        let label = gtk::Label::new(Some("Press haptic strength (%)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let spin = gtk::SpinButton::with_range(0.0, 100.0, 1.0);
        settings.bind("haptics-press-strength", &spin, "value").build();
        grid.attach(&spin, 1, row, 1, 1);
        row += 1;
    }
    // haptics release time
    {
        let label = gtk::Label::new(Some("Release haptic duration (ms)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let spin = gtk::SpinButton::with_range(0.0, 1000.0, 1.0);
        settings.bind("haptics-release-time", &spin, "value").build();
        grid.attach(&spin, 1, row, 1, 1);
        row += 1;
    }
    // haptics release strength
    {
        let label = gtk::Label::new(Some("Release haptic strength (%)"));
        label.set_halign(gtk::Align::Start);
        grid.attach(&label, 0, row, 1, 1);
        let spin = gtk::SpinButton::with_range(0.0, 100.0, 1.0);
        settings.bind("haptics-release-strength", &spin, "value").build();
        grid.attach(&spin, 1, row, 1, 1);
        row += 1;
    }

    dialog.connect_response(|d, _| {
        unsafe { d.destroy(); }
    });

    dialog.show_all();
}
pub fn show(
    window: EekGtkKeyboard,
    position: Bounds,
    popover: &actors::popover::State,
    app_state: receiver::State,
) {
    unsafe { gtk::set_initialized() };
    let window = unsafe { gtk::Widget::from_glib_none(window.0) };

    let overlay_layouts: Vec<LayoutId> = resources::get_overlays().into_iter()
        .map(|name| LayoutId::Local(name.to_string()))
        .collect();

    let custom_layouts: Vec<LayoutId> = loading::get_custom_layouts().into_iter()
        .map(LayoutId::Custom)
        .collect();

    let inputs = get_input_sources();
    
    let system_layouts: Vec<LayoutId> = inputs.into_iter()
        .map(|(kind, name)| LayoutId::System { kind, name })
        .collect();

    let all_layouts: Vec<LayoutId> = system_layouts.clone()
        .into_iter()
        .chain(overlay_layouts.clone().into_iter())
        .chain(custom_layouts.clone().into_iter())
        .collect();

    let translated_names = translate_layout_names(&system_layouts);

    // sorted collection of language layouts
    let mut human_names: Vec<(OwnedTranslation, LayoutId)> = translated_names
        .into_iter()
        .zip(system_layouts.clone().into_iter())
        .collect();

    // Custom layouts are shown under their file name.
    let custom_human: Vec<(OwnedTranslation, LayoutId)> = custom_layouts.iter()
        .map(|l| (OwnedTranslation(l.get_name().to_string()), l.clone()))
        .collect();
    human_names.extend(custom_human);

    human_names.sort_unstable_by(|(tr_a, layout_a), (tr_b, layout_b)| {
        // Sort first by layout then name
        match (layout_a, layout_b) {
            (LayoutId::Local(_), LayoutId::System { .. }) => Ordering::Greater,
            (LayoutId::System { .. }, LayoutId::Local(_)) => Ordering::Less,
            (LayoutId::Custom(_), LayoutId::System { .. }) => Ordering::Greater,
            (LayoutId::System { .. }, LayoutId::Custom(_)) => Ordering::Less,
            _ => compare_current_locale(&tr_a.0, &tr_b.0)
        }
    });

    let model: gio::Menu = {
        {
            let builder = gtk::Builder::from_resource("/com/gitlab/CalcProgrammer1/wheekboard/popover.ui");
            builder.object("app-menu").unwrap()
        }
    };

    for (tr, l) in human_names.iter().rev() {
        let detailed_action = format!("layout::{}", l.get_name());
        let item = gio::MenuItem::new(Some(&tr.0), Some(detailed_action.as_str()));
        model.prepend_item (&item);
    }

    let menu = gtk::Popover::from_model(Some(&window), &model);

    menu.set_pointing_to(&gtk::Rectangle::new (
        position.x.ceil() as i32,
        position.y.ceil() as i32,
        position.width.floor() as i32,
        position.width.floor() as i32,
    ));
    menu.set_constrain_to(gtk::PopoverConstraint::None);

    let action_group = gio::SimpleActionGroup::new();

    let layouts_for_current = if system_layouts.is_empty() {
        &all_layouts
    } else {
        &system_layouts
    };

    if let Some(current_layout) = get_current_layout(popover, layouts_for_current) {
        let current_layout_name = all_layouts.iter()
            .find(
                |l| l.get_name() == current_layout.get_name()
            ).unwrap()
            .get_name();
        log_print!(logging::Level::Debug, "Current Layout {}", current_layout_name);

        let layout_action = gio::SimpleAction::new_stateful(
            "layout",
            Some(current_layout_name.to_variant().type_()),
            &current_layout_name.to_variant()
        );

        let menu_inner = menu.clone();
        layout_action.connect_change_state(move |_action, state| {
            match state {
                Some(v) => {
                    log_print!(logging::Level::Debug, "Selected layout {}", v);
                    v.get::<String>()
                        .or_print(
                            logging::Problem::Bug,
                            &format!("Variant is not string: {:?}", v)
                        )
                        .map(|state| {
                            let layout = all_layouts.iter()
                                .find(
                                    |choices| state == choices.get_name()
                                ).unwrap();
                            if let LayoutId::Custom(name) = layout {
                                app_state
                                    .send(state::Event::LayoutChoice(state::LayoutChoice {
                                        name: name.clone(),
                                        source: state::LayoutSource::Other("file".into()),
                                    }))
                                    .or_print(
                                        logging::Problem::Bug,
                                        &format!("Can't send to state"),
                                    );
                            } else {
                                app_state
                                    .send(state::Event::OverlayChanged(layout.clone()))
                                    .or_print(
                                        logging::Problem::Bug,
                                        &format!("Can't send to state"),
                                    );
                            }
                            set_visible_layout(layout)
                        });
                },
                None => log_print!(
                    logging::Level::Debug,
                    "No variant selected",
                ),
            };
            menu_inner.popdown();
        });
        action_group.add_action(&layout_action);
    };

    let settings_action = gio::SimpleAction::new("settings", None);
    settings_action.set_enabled(popover.settings_active);
    let backend_name = popover.backend_name.unwrap_or("input method v1");
    settings_action.connect_activate(move |_, _| {
        open_settings_dialog(backend_name);
    });
    action_group.add_action(&settings_action);

    let exit_action = gio::SimpleAction::new("exit", None);
    exit_action.connect_activate(move |_, _| {
        unsafe { c::squeek_quit() };
    });
    action_group.add_action(&exit_action);

    menu.insert_action_group("popup", Some(&action_group));

    menu.bind_model(Some(&model), Some("popup"));
    glib::idle_add_local(move || {
        menu.popup();
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
mod test {
    use super::{find_layout_section, kde_layout_contents, parse_kde_input_sources};

    #[test]
    fn test_parse_kde_input_sources_basic() {
        let contents = "[Layout]\nLayoutList=us,de,ru\nUse=1\n";
        let sources = parse_kde_input_sources(contents);
        assert_eq!(
            sources,
            vec![
                ("xkb".to_string(), "us".to_string()),
                ("xkb".to_string(), "de".to_string()),
                ("xkb".to_string(), "ru".to_string()),
            ]
        );
    }

    #[test]
    fn test_parse_kde_input_sources_ignores_other_sections_and_comments() {
        let contents = "# comment\n[Other]\nLayoutList=ignore,this\n\n[Layout]\n; another comment\nLayoutList=us,de\nUse=0\n[SomethingElse]\nfoo=bar\n";
        let sources = parse_kde_input_sources(contents);
        assert_eq!(
            sources,
            vec![
                ("xkb".to_string(), "us".to_string()),
                ("xkb".to_string(), "de".to_string()),
            ]
        );
    }

    #[test]
    fn test_parse_kde_input_sources_empty() {
        assert_eq!(parse_kde_input_sources(""), Vec::new());
        assert_eq!(parse_kde_input_sources("[Other]\nfoo=bar\n"), Vec::new());
        assert_eq!(
            parse_kde_input_sources("[Layout]\nUse=0\n"),
            Vec::<(String, String)>::new()
        );
    }

    #[test]
    fn test_find_layout_section() {
        let lines: Vec<String> = vec![
            "[Other]".to_string(),
            "foo=bar".to_string(),
            "[Layout]".to_string(),
            "LayoutList=us,de".to_string(),
            "Use=0".to_string(),
            "[Last]".to_string(),
        ];
        assert_eq!(find_layout_section(&lines), Some((2, 5)));

        let lines: Vec<String> = vec!["[Layout]".to_string(), "LayoutList=us".to_string()];
        assert_eq!(find_layout_section(&lines), Some((0, 2)));

        let lines: Vec<String> = vec!["[Other]".to_string(), "foo=bar".to_string()];
        assert_eq!(find_layout_section(&lines), None);
    }

    #[test]
    fn test_kde_layout_contents_move_to_front() {
        let contents = "[Layout]\nLayoutList=us,de,ru\nUse=1\n";
        let result = kde_layout_contents(contents, "de");
        assert_eq!(result, "[Layout]\nLayoutList=de,us,ru\nUse=0\n");
    }

    #[test]
    fn test_kde_layout_contents_already_first() {
        let contents = "[Layout]\nLayoutList=de,us,ru\nUse=0\n";
        let result = kde_layout_contents(contents, "de");
        assert_eq!(result, "[Layout]\nLayoutList=de,us,ru\nUse=0\n");
    }

    #[test]
    fn test_kde_layout_contents_preserves_other_keys() {
        let contents = "[Layout]\nLayoutList=us,de\nUse=0\nOption=true\n";
        let result = kde_layout_contents(contents, "de");
        assert_eq!(
            result,
            "[Layout]\nLayoutList=de,us\nUse=0\nOption=true\n"
        );
    }

    #[test]
    fn test_kde_layout_contents_creates_section_when_missing() {
        let contents = "[Other]\nfoo=bar\n";
        let result = kde_layout_contents(contents, "us");
        assert_eq!(result, "[Other]\nfoo=bar\n\n[Layout]\nLayoutList=us\nUse=0\n");
    }

    #[test]
    fn test_kde_layout_contents_empty_file() {
        let result = kde_layout_contents("", "us");
        assert_eq!(result, "[Layout]\nLayoutList=us\nUse=0\n");
    }
}
