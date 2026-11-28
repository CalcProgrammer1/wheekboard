/*!
 * StatusNotifierItem (Status Tray) for Wheekboard.
 *
 * Implements the freedesktop StatusNotifierItem protocol via zbus D-Bus so
 * the tray icon appears in KDE Plasma and other SNI-compatible environments.
 */

use crate::main::EventLoop;
use crate::state;
use zbus::{Connection, ObjectServer, fdo, dbus_interface, dbus_proxy};
use std::sync::atomic::AtomicBool;
use gdk::prelude::SettingsExt;

const SNI_ID: &str = "wheekboard-keyboard";
const SNI_ICON_NAME: &str = "input-keyboard-symbolic";
const SNI_CATEGORY: &str = "ApplicationStatus";
const SNI_TITLE: &str = "Wheekboard";
const SNI_STATUS_PASSIVE: &str = "passive";
const SNI_ITEM_SERVICE: &str = "com.wheekboard.StatusNotifierItem";
const SNI_ITEM_OBJECT_PATH: &str = "/StatusNotifierItem";
const SNI_ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";

#[dbus_proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait StatusNotifierWatcher {
    fn register_status_notifier_item(&self, service: &str) -> fdo::Result<()>;
}

struct SniItem {
    forced_visible: AtomicBool,
    state_manager: EventLoop,
}

impl SniItem {
    fn new(state_manager: EventLoop) -> Self {
        let s = gio::Settings::new("sm.puri.Wheekboard");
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
        let settings = gio::Settings::new("sm.puri.Wheekboard");
        let _ = settings.set_string("visibility", if new_forced { "Show" } else { "Auto" });

        // Directly notify the state machine. This is reliable regardless of the
        // gsettings backend, and makes the panel show/hide immediately.
        let event = if new_forced {
            state::Event::Visibility(state::visibility::Event::ForceVisible)
        } else {
            state::Event::Visibility(state::visibility::Event::ForceHidden)
        };
        let _ = self.state_manager.clone().send(event);

        Self::log(&format!("toggle_visibility: new_forced={}", new_forced));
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

    fn secondary_activate(&self, x: i32, y: i32) -> fdo::Result<()> {
        self.toggle_visibility();
        Ok(())
    }

    fn context_menu(&self, _x: i32, _y: i32) -> fdo::Result<()> {
        Ok(())
    }

    fn scroll(&self, delta: i32, orientation: &str) -> fdo::Result<()> {
        Ok(())
    }
}

pub fn init(state_manager: EventLoop) {
    std::thread::spawn(move || {
        if let Err(e) = run_sni_loop(state_manager) {
            eprintln!("SNI tray loop error: {:?}", e);
        }
    });
}

fn run_sni_loop(state_manager: EventLoop) -> zbus::Result<()> {
    let connection = Connection::new_session()?;

    fdo::DBusProxy::new(&connection)?.request_name(
        SNI_ITEM_SERVICE,
        fdo::RequestNameFlags::ReplaceExisting.into(),
    )?;

    let mut object_server = ObjectServer::new(&connection);
    let sni_item = SniItem::new(state_manager.clone());
    object_server.at(&SNI_ITEM_OBJECT_PATH.try_into()?, sni_item)?;



    // Register this StatusNotifierItem with KDE's StatusNotifierWatcher so
    // Plasma displays it in its panel. The watcher takes the service name (bus name)
    // and monitors it for objects implementing org.kde.StatusNotifierItem.
    let watcher = StatusNotifierWatcherProxy::new(&connection)?;
    if let Err(e) = watcher.register_status_notifier_item(SNI_ITEM_SERVICE) {
        eprintln!("Failed to register with SNI watcher: {:?}", e);
    } else {
        // Keep the proxy alive; the watcher monitors our D-Bus name and object.
        let _watcher = watcher;
    }

    loop {
        if let Err(err) = object_server.try_handle_next() {
            eprintln!("SNI object server error: {}", err);
        }
    }
}
