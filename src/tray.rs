/*!
 * StatusNotifierItem (Status Tray) for Wheekboard.
 *
 * Implements the freedesktop StatusNotifierItem protocol via zbus D-Bus so
 * the tray icon appears in KDE Plasma and other SNI-compatible environments.
 */

use crate::main::EventLoop;
use crate::popover::{self, LayoutId, open_settings_dialog, set_visible_layout};
use crate::state;
use zbus::{Connection, ObjectServer, fdo, dbus_interface, dbus_proxy};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use gdk::prelude::SettingsExt;
use glib::ControlFlow;

const SNI_ID: &str = "wheekboard-keyboard";
const SNI_ICON_NAME: &str = "input-keyboard-symbolic";
const SNI_CATEGORY: &str = "ApplicationStatus";
const SNI_TITLE: &str = "Wheekboard";
const SNI_STATUS_PASSIVE: &str = "passive";
const SNI_ITEM_SERVICE: &str = "com.wheekboard.StatusNotifierItem";
const SNI_ITEM_OBJECT_PATH: &str = "/StatusNotifierItem";

// com.canonical.dbusmenu constants for the right-click menu.
const DBUSMENU_PATH: &str = "/StatusNotifierItemMenu";
const DBUSMENU_VERSION: u32 = 3;
const MENU_ROOT: i32 = 0;
const MENU_LAYOUTS: i32 = 1;
const MENU_SEPARATOR: i32 = 2;
const MENU_SETTINGS: i32 = 3;
const MENU_EXIT: i32 = 4;
const MENU_LAYOUT_BASE: i32 = 100;

/// `(ia{sv}av)` layout entry: (id, properties, children). Used as the return
/// type of `com.canonical.dbusmenu.GetLayout`.
type LayoutEntry = (i32, HashMap<String, zvariant::OwnedValue>, Vec<zvariant::OwnedValue>);

/// A node in the dbusmenu tree, serialized as the spec's `(ia{sv}av)` layout
/// structure: (id, properties, children).
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct MenuNode {
    id: i32,
    properties: HashMap<String, zvariant::OwnedValue>,
    children: Vec<MenuNode>,
}

impl MenuNode {
    /// Convert this node to the D-Bus `(ia{sv}av)` representation as OwnedValue.
    fn to_owned_value(&self) -> zvariant::OwnedValue {
        let structure: zvariant::Structure<'_> = self.to_layout().into();
        let value: zvariant::Value<'_> = zvariant::Value::Structure(structure);
        value.into()
    }

    /// Convert this node to the spec's `(ia{sv}av)` layout tuple directly
    /// (id, properties, children). Children are encoded as variants of this
    /// same structure, as required by the `av` array element type.
    fn to_layout(&self) -> LayoutEntry {
        let children: Vec<zvariant::OwnedValue> =
            self.children.iter().map(|c| c.to_owned_value()).collect();
        (self.id, self.properties.clone(), children)
    }
}

/// Recursively find a node by id within a menu tree.
fn find_node(node: &MenuNode, id: i32) -> Option<MenuNode> {
    if node.id == id {
        return Some(node.clone());
    }
    for child in &node.children {
        if let Some(found) = find_node(child, id) {
            return Some(found);
        }
    }
    None
}

#[dbus_proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait StatusNotifierWatcher {
    fn register_status_notifier_item(&self, service: &str) -> fdo::Result<()>;

    #[dbus_proxy(property)]
    fn registered_status_notifier_items(&self) -> fdo::Result<Vec<String>>;
}

struct SniItem {
    forced_visible: AtomicBool,
    state_manager: EventLoop,
}

impl SniItem {
    fn new(state_manager: EventLoop) -> Self {
        let s = gio::Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        let forced = s.string("visibility").as_str() == "Show";
        SniItem {
            forced_visible: AtomicBool::new(forced),
            state_manager,
        }
    }

    fn log(msg: &str) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true).append(true).open("/tmp/wheekboard-sni.log")
        {
            let _ = writeln!(f, "{}", msg);
        }
    }

    fn toggle_visibility(&self) {
        let new_forced = !self.forced_visible.load(std::sync::atomic::Ordering::SeqCst);
        self.forced_visible.store(new_forced, std::sync::atomic::Ordering::SeqCst);

        // Persist to gsettings (best-effort; may be a no-op with the memory backend).
        let settings = gio::Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
        let _ = settings.set_string("visibility", if new_forced { "Show" } else { "Auto" });

        // Directly notify the state machine. This is reliable regardless of the
        // gsettings backend, and makes the panel show/hide immediately.
        let event = if new_forced {
            state::Event::Visibility(state::visibility::Event::ForceVisible)
        } else {
            state::Event::Visibility(state::visibility::Event::Automatic)
        };
        let _ = self.state_manager.clone().send(event);

        Self::log(&format!("toggle_visibility: new_forced={}", new_forced));
    }
}

struct SniMenu {
    state_manager: EventLoop,
    layouts: Mutex<Vec<(String, LayoutId)>>,
    selected: Mutex<Option<usize>>,
    backend_name: &'static str,
}

impl SniMenu {
    fn new(state_manager: EventLoop, backend_name: &'static str) -> Self {
        let layouts = popover::list_layouts();
        SniMenu {
            state_manager,
            layouts: Mutex::new(layouts),
            selected: Mutex::new(None),
            backend_name,
        }
    }

    fn item_props(
        label: &str,
        item_type: &str,
        visible: bool,
        enabled: bool,
        toggle_state: Option<i32>,
    ) -> HashMap<String, zvariant::OwnedValue> {
        let mut props = HashMap::new();
        props.insert("label".to_string(), zvariant::Value::from(label).into());
        props.insert("visible".to_string(), zvariant::OwnedValue::from(visible));
        props.insert("enabled".to_string(), zvariant::OwnedValue::from(enabled));
        props.insert("type".to_string(), zvariant::Value::from(item_type).into());
        if let Some(t) = toggle_state {
            props.insert("toggle-state".to_string(), zvariant::OwnedValue::from(t));
        }
        props
    }

    fn build_layout(&self) -> MenuNode {
        let layouts = self.layouts.lock().unwrap().clone();
        let selected = self.selected.lock().unwrap().clone();

        let layout_children: Vec<MenuNode> = layouts
            .iter()
            .enumerate()
            .map(|(i, (label, _layout_id))| {
                let id = MENU_LAYOUT_BASE + i as i32;
                let toggle_state = if selected == Some(i) { Some(1) } else { None };
                MenuNode {
                    id,
                    properties: Self::item_props(label, "radio", true, true, toggle_state),
                    children: Vec::new(),
                }
            })
            .collect();

        let mut layouts_props = Self::item_props("Layouts", "standard", true, !layouts.is_empty(), None);
        layouts_props.insert(
            "children-display".to_string(),
            zvariant::Value::from("submenu").into(),
        );

        MenuNode {
            id: MENU_ROOT,
            properties: Self::item_props("Wheekboard", "standard", true, true, None),
            children: vec![
                MenuNode { id: MENU_LAYOUTS, properties: layouts_props, children: layout_children },
                MenuNode { id: MENU_SEPARATOR, properties: Self::item_props("", "separator", true, true, None), children: Vec::new() },
                MenuNode { id: MENU_SETTINGS, properties: Self::item_props("Settings", "standard", true, true, None), children: Vec::new() },
                MenuNode { id: MENU_EXIT, properties: Self::item_props("Exit", "standard", true, true, None), children: Vec::new() },
            ],
        }
    }

    fn handle_event(&self, id: i32, event_id: &str) {
        if event_id != "clicked" {
            return;
        }
        match id {
            MENU_SETTINGS => {
                let backend_name = self.backend_name;
                let _ = glib::idle_add(move || {
                    open_settings_dialog(backend_name);
                    ControlFlow::Break
                });
            }
            MENU_EXIT => {
                let _ = glib::idle_add(move || {
                    unsafe { crate::popover::c::squeek_quit() };
                    ControlFlow::Break
                });
            }
            id if id >= MENU_LAYOUT_BASE => {
                let idx = (id - MENU_LAYOUT_BASE) as usize;
                let layouts = self.layouts.lock().unwrap().clone();
                if let Some((_label, layout_id)) = layouts.get(idx).cloned() {
                    *self.selected.lock().unwrap() = Some(idx);
                    let sm = self.state_manager.clone();
                    let layout = layout_id.clone();
                    let _ = glib::idle_add(move || {
                        set_visible_layout(&layout);
                        match &layout {
                            LayoutId::Custom(name) => {
                                let _ = sm.send(state::Event::LayoutChoice(state::LayoutChoice {
                                    name: name.clone(),
                                    source: state::LayoutSource::Other("file".into()),
                                }));
                            }
                            _ => {
                                let _ = sm.send(state::Event::OverlayChanged(layout.clone()));
                            }
                        }
                        ControlFlow::Break
                    });
                }
            }
            _ => {}
        }
    }
}

#[dbus_interface(name = "com.canonical.dbusmenu")]
impl SniMenu {
    #[dbus_interface(property)]
    fn version(&self) -> u32 {
        DBUSMENU_VERSION
    }

    #[dbus_interface(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[dbus_interface(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[dbus_interface(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> fdo::Result<(u32, LayoutEntry)> {
        let root = self.build_layout();
        let node = if parent_id == MENU_ROOT {
            root
        } else {
            find_node(&root, parent_id).unwrap_or(root)
        };
        Ok((DBUSMENU_VERSION, node.to_layout()))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> fdo::Result<Vec<(i32, HashMap<String, zvariant::OwnedValue>)>> {
        let root = self.build_layout();
        let mut result = Vec::new();
        for id in ids {
            if let Some(node) = find_node(&root, id) {
                let props = if property_names.is_empty() {
                    node.properties
                } else {
                    node.properties
                        .into_iter()
                        .filter(|(k, _)| property_names.contains(k))
                        .collect()
                };
                result.push((id, props));
            }
        }
        Ok(result)
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<zvariant::OwnedValue> {
        let root = self.build_layout();
        find_node(&root, id)
            .and_then(|node| node.properties.get(name).cloned())
            .map(Ok)
            .unwrap_or_else(|| Ok(zvariant::OwnedValue::from(0i32)))
    }

    fn event(&self, id: i32, event_id: &str, _data: zvariant::OwnedValue, _timestamp: u32) -> fdo::Result<()> {
        self.handle_event(id, event_id);
        Ok(())
    }

    fn event_group(
        &self,
        events: Vec<(i32, String, zvariant::OwnedValue, u32)>,
    ) -> fdo::Result<Vec<(i32, String, zvariant::OwnedValue, u32)>> {
        for (id, event_id, _data, _timestamp) in &events {
            self.handle_event(*id, event_id);
        }
        Ok(Vec::new())
    }

    fn about_to_show(&self, id: i32) -> fdo::Result<(bool, Vec<i32>)> {
        Ok((true, vec![id]))
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> fdo::Result<(Vec<i32>, Vec<i32>)> {
        Ok((Vec::new(), Vec::new()))
    }
}

#[dbus_interface(name = "org.kde.StatusNotifierItem")]
impl SniItem {
    #[dbus_interface(property, name = "Id")]
    fn get_id(&self) -> &str {
        SNI_ID
    }

    #[dbus_interface(property, name = "Category")]
    fn get_category(&self) -> &str {
        SNI_CATEGORY
    }

    #[dbus_interface(property, name = "Title")]
    fn get_title(&self) -> &str {
        SNI_TITLE
    }

    #[dbus_interface(property, name = "Status")]
    fn get_status(&self) -> &str {
        SNI_STATUS_PASSIVE
    }

    #[dbus_interface(property, name = "IconName")]
    fn get_icon_name(&self) -> &str {
        SNI_ICON_NAME
    }

    #[dbus_interface(property, name = "ItemIsMenu")]
    fn get_item_is_menu(&self) -> bool {
        false
    }

    #[dbus_interface(property, name = "Menu")]
    fn get_menu(&self) -> zvariant::ObjectPath<'_> {
        "/StatusNotifierItemMenu".to_string().try_into().unwrap()
    }

    #[dbus_interface(property, name = "OverlayIconName")]
    fn get_overlay_icon_name(&self) -> &str {
        ""
    }

    #[dbus_interface(property, name = "AttentionIconName")]
    fn get_attention_icon_name(&self) -> &str {
        ""
    }

    // Standard SNI ToolTip property (sa(iiay)ss): (iconName, iconPixmaps, title, subtitle).
    #[dbus_interface(property, name = "ToolTip")]
    fn get_tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
        (
            SNI_ICON_NAME.to_string(),
            Vec::new(),
            SNI_TITLE.to_string(),
            String::new()
        )
    }


    fn activate(&self, _x: i32, _y: i32) -> fdo::Result<()> {
        Self::log("Activate called");
        self.toggle_visibility();
        Ok(())
    }

    fn secondary_activate(&self, _x: i32, _y: i32) -> fdo::Result<()> {
        self.toggle_visibility();
        Ok(())
    }

    fn context_menu(&self, _x: i32, _y: i32) -> fdo::Result<()> {
        Ok(())
    }

    fn scroll(&self, _delta: i32, _orientation: &str) -> fdo::Result<()> {
        Ok(())
    }
}

pub fn init(state_manager: EventLoop, backend_name: &'static str) {
    std::thread::spawn(move || {
        loop {
            if let Err(e) = run_sni_loop(state_manager.clone(), backend_name) {
                eprintln!("SNI tray loop error, retrying in 1s: {:?}", e);
                std::thread::sleep(std::time::Duration::from_secs(1));
            } else {
                break;
            }
        }
    });
}

fn run_sni_loop(state_manager: EventLoop, backend_name: &'static str) -> zbus::Result<()> {
    let connection = Connection::new_session()?;

    fdo::DBusProxy::new(&connection)?.request_name(
        SNI_ITEM_SERVICE,
        fdo::RequestNameFlags::ReplaceExisting.into(),
    )?;

    let mut object_server = ObjectServer::new(&connection);
    let sni_item = SniItem::new(state_manager.clone());
    let sni_menu = SniMenu::new(state_manager.clone(), backend_name);
    object_server.at(&SNI_ITEM_OBJECT_PATH.try_into()?, sni_item)?;
    object_server.at(&DBUSMENU_PATH.try_into()?, sni_menu)?;

    let unique_name = connection.unique_name().map(|n| n.to_string()).unwrap_or_default();
    std::thread::spawn(move || {
        let watcher_conn = match Connection::new_session() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Failed to open watcher D-Bus connection: {:?}", e);
                return;
            }
        };
        let watcher = match StatusNotifierWatcherProxy::new(&watcher_conn) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("Failed to create StatusNotifierWatcherProxy: {:?}", e);
                return;
            }
        };

        loop {
            let already_registered = watcher
                .registered_status_notifier_items()
                .map(|items| {
                    items.iter().any(|item| {
                        item.contains(SNI_ITEM_SERVICE)
                            || (!unique_name.is_empty() && item.starts_with(&unique_name))
                    })
                })
                .unwrap_or(false);

            if !already_registered {
                let _ = watcher.register_status_notifier_item(SNI_ITEM_SERVICE);
            }

            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });

    loop {
        if let Err(err) = object_server.try_handle_next() {
            eprintln!("SNI object server error: {}", err);
        }
    }
}
