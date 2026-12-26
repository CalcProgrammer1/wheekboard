/*! Unified haptic feedback backend for Wheekboard.
 *
 * Priority order:
 * 1. `feedbackd` (`org.sigxcpu.Feedback` over session D-Bus — Phosh, Mobian, postmarketOS)
 * 2. Steam Deck direct `hidraw` (`28de:1205`, interface 2, report `0x8F` — works with Steam open or closed)
 * 3. Linux `evdev` `FF_RUMBLE` with single-slot reuse (`qcom-hv-haptics` on AYN Thor, InputPlumber, controllers)
 * 4. Sysfs vibrator (`/sys/class/leds/vibrator` — Linux phones/tablets)
 */

use gio::prelude::*;
use std::fs::{self, File, OpenOptions};
use std::os::raw::{c_int, c_ulong, c_void};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::{AsRawFd, RawFd};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const FEEDBACKD_BUS_NAME: &str = "org.sigxcpu.Feedback";
const FEEDBACKD_OBJ_PATH: &str = "/org/sigxcpu/Feedback";
const FEEDBACKD_IFACE: &str = "org.sigxcpu.Feedback";
const APP_ID: &str = "com.gitlab.CalcProgrammer1.wheekboard";

const VALVE_VID: u32 = 0x28de;
const STEAM_DECK_PID: u32 = 0x1205;

const EV_FF: usize = 0x15;
const FF_RUMBLE: usize = 0x50;
const FF_MAX: usize = 0x7f;

const IOC_WRITE: c_ulong = 1;
const IOC_READ: c_ulong = 2;

const fn ioc(dir: c_ulong, ty: c_ulong, nr: c_ulong, size: c_ulong) -> c_ulong {
    (dir << 30) | (size << 16) | (ty << 8) | nr
}

const fn ior(ty: u8, nr: u8, size: usize) -> c_ulong {
    ioc(IOC_READ, ty as c_ulong, nr as c_ulong, size as c_ulong)
}

const fn iow(ty: u8, nr: u8, size: usize) -> c_ulong {
    ioc(IOC_WRITE, ty as c_ulong, nr as c_ulong, size as c_ulong)
}

const fn iowr(ty: u8, nr: u8, size: usize) -> c_ulong {
    ioc(
        IOC_READ | IOC_WRITE,
        ty as c_ulong,
        nr as c_ulong,
        size as c_ulong,
    )
}

const fn eviocgname(len: usize) -> c_ulong {
    ior(b'E', 0x06, len)
}

const fn eviocgbit(ev: usize, len: usize) -> c_ulong {
    ior(b'E', 0x20 + ev as u8, len)
}

const HIDIOCGRAWINFO: c_ulong = ior(b'H', 0x03, std::mem::size_of::<HidrawDevinfo>());

const fn hidiocsfeature(len: usize) -> c_ulong {
    iowr(b'H', 0x06, len)
}

#[repr(C)]
struct HidrawDevinfo {
    bustype: u32,
    vendor: i16,
    product: i16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FfReplay {
    length: u16,
    delay: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FfTrigger {
    button: u16,
    interval: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FfRumbleEffect {
    strong_magnitude: u16,
    weak_magnitude: u16,
}

#[repr(C, align(8))]
#[derive(Copy, Clone)]
union FfEffectUnion {
    rumble: FfRumbleEffect,
    padding: [u8; 32],
}
const _: () = assert!(std::mem::size_of::<FfEffect>() == 48);

#[repr(C)]
struct FfEffect {
    type_: u16,
    id: i16,
    direction: u16,
    trigger: FfTrigger,
    replay: FfReplay,
    u: FfEffectUnion,
}

const EVIOCSFF: c_ulong = iow(b'E', 0x80, std::mem::size_of::<FfEffect>());

#[repr(C)]
struct Timeval {
    tv_sec: isize,
    tv_usec: isize,
}

#[repr(C)]
struct InputEvent {
    time: Timeval,
    type_: u16,
    code: u16,
    value: i32,
}

extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
}

const fn o_nonblock() -> c_int {
    0o4000
}

fn test_bit(bits: &[u8], bit: usize) -> bool {
    let byte = bit / 8;
    let mask = 1u8 << (bit % 8);
    byte < bits.len() && (bits[byte] & mask) != 0
}

#[derive(Debug, Clone, Copy)]
struct HapticSettings {
    press_time: u16,
    press_strength: f64,
    release_time: u16,
    release_strength: f64,
}

enum DirectTarget {
    SteamDeckHidraw { file: File },
    EvdevRumble { file: File, slot_id: i16 },
    SysfsVibrator,
}

impl DirectTarget {
    fn trigger(&self, is_release: bool, settings: &HapticSettings) -> bool {
        match self {
            DirectTarget::SteamDeckHidraw { file } => {
                // Report 0x8F (ID_TRIGGER_HAPTIC_PULSE): side 0 = Right LRA, side 1 = Left LRA
                // Map duration (ms) and strength (0-1.0) to the protocol's on_us, off_us, count
                // on_us = duration * strength (intensity factor scales the pulse duration)
                let (duration_ms, strength) = if is_release {
                    (settings.release_time, settings.release_strength)
                } else {
                    (settings.press_time, settings.press_strength)
                };
                // Scale the on_us by both duration and strength
                let on_us = (duration_ms as f64 * 1000.0 * strength) as u16;
                let off_us = (on_us / 2).max(100) as u16; // off is ~50% of on, minimum 100us
                let count: u16 = if is_release { 3 } else { 5 };

                for side in [0u8, 1u8] {
                    let mut buf = [0u8; 65];
                    buf[0] = 0x00;
                    buf[1] = 0x8F;
                    buf[2] = 0x07;
                    buf[3] = side;
                    buf[4..6].copy_from_slice(&on_us.to_le_bytes());
                    buf[6..8].copy_from_slice(&off_us.to_le_bytes());
                    buf[8..10].copy_from_slice(&count.to_le_bytes());

                    let rc = unsafe {
                        ioctl(
                            file.as_raw_fd(),
                            hidiocsfeature(buf.len()),
                            buf.as_mut_ptr(),
                        )
                    };
                    if rc < 0 {
                        return false;
                    }
                }
                true
            }
            DirectTarget::EvdevRumble { file, slot_id } => {
                let fd = file.as_raw_fd();
                // Convert strength from 0.0-1.0 to 0-0xFFFF range
                let strength = if is_release {
                    settings.release_strength
                } else {
                    settings.press_strength
                };
                let duration_ms = if is_release {
                    settings.release_time
                } else {
                    settings.press_time
                };
                let magnitude = (strength * 0xFFFF as f64) as u16;
                // Update existing slot in-place so single-slot drivers (qcom-hv-haptics) work without ENOSPC
                let _ = upload_rumble(fd, duration_ms, magnitude, magnitude, *slot_id);

                let ev = InputEvent {
                    time: Timeval {
                        tv_sec: 0,
                        tv_usec: 0,
                    },
                    type_: EV_FF as u16,
                    code: *slot_id as u16,
                    value: 1,
                };
                let written = unsafe {
                    write(
                        fd,
                        &ev as *const _ as *const c_void,
                        std::mem::size_of::<InputEvent>(),
                    )
                };
                written == std::mem::size_of::<InputEvent>() as isize
            }
            DirectTarget::SysfsVibrator => {
                let dur = if is_release {
                    settings.release_time.to_string()
                } else {
                    settings.press_time.to_string()
                };
                // Note: sysfs vibrator strength is not configurable via duration
                // Duration controls how long the vibration lasts
                fs::write("/sys/class/leds/vibrator/duration", &dur).is_ok()
                    && fs::write("/sys/class/leds/vibrator/activate", "1").is_ok()
            }
        }
    }
}

enum Backend {
    Feedbackd(gio::DBusConnection),
    Direct(Vec<DirectTarget>),
    None,
}

struct HapticsManager {
    backend: Backend,
    last_scan: Instant,
}

impl HapticsManager {
    fn new() -> Self {
        Self {
            backend: probe_backend(configured_mode()),
            last_scan: Instant::now(),
        }
    }

    fn reconfigure(&mut self) {
        self.backend = probe_backend(configured_mode());
        self.last_scan = Instant::now();
    }

    fn trigger(&mut self, is_release: bool) {
        // Periodically retry discovery if no backend was found initially (e.g. controller plugged in later)
        if matches!(self.backend, Backend::None)
            && self.last_scan.elapsed() >= Duration::from_secs(5)
        {
            self.backend = probe_backend(configured_mode());
            self.last_scan = Instant::now();
        }

        let mut needs_rescan = false;
        // Read haptic settings for direct backend
        let settings = read_haptic_settings();
        match &self.backend {
            Backend::Feedbackd(conn) => {
                // Standard feedbackd only triggers on button press; skip release unless desired
                if !is_release {
                    trigger_feedbackd(conn, "button-pressed");
                }
            }
            Backend::Direct(targets) => {
                for target in targets {
                    if !target.trigger(is_release, &settings) {
                        needs_rescan = true;
                    }
                }
            }
            Backend::None => {}
        }

        if needs_rescan {
            self.backend = probe_backend(configured_mode());
            self.last_scan = Instant::now();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HapticsMode {
    Auto,
    Direct,
    FeedbackdOnly,
    Disabled,
}

fn configured_mode() -> HapticsMode {
    if let Ok(env_val) = std::env::var("WHEEKBOARD_HAPTICS") {
        return match env_val.trim().to_lowercase().as_str() {
            "direct" => HapticsMode::Direct,
            "feedbackd" => HapticsMode::FeedbackdOnly,
            "disabled" | "off" | "none" => HapticsMode::Disabled,
            _ => HapticsMode::Auto,
        };
    }

    let settings = gio::Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
    match settings.string("haptics-backend").as_str() {
        "direct" => HapticsMode::Direct,
        "feedbackd" => HapticsMode::FeedbackdOnly,
        "disabled" => HapticsMode::Disabled,
        _ => HapticsMode::Auto,
    }
}

fn read_haptic_settings() -> HapticSettings {
    let settings = gio::Settings::new("com.gitlab.CalcProgrammer1.Wheekboard");
    HapticSettings {
        press_time: settings.int("haptics-press-time") as u16,
        press_strength: settings.double("haptics-press-strength") / 100.0,
        release_time: settings.int("haptics-release-time") as u16,
        release_strength: settings.double("haptics-release-strength") / 100.0,
    }
}

fn feedbackd_available(conn: &gio::DBusConnection) -> bool {
    if let Ok(res) = conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(FEEDBACKD_BUS_NAME,).to_variant()),
        Some(glib::VariantTy::new("(b)").unwrap()),
        gio::DBusCallFlags::NONE,
        200,
        gio::Cancellable::NONE,
    ) {
        if let Some((owned,)) = res.get::<(bool,)>() {
            if owned {
                return true;
            }
        }
    }

    if let Ok(res) = conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "ListActivatableNames",
        None,
        Some(glib::VariantTy::new("(as)").unwrap()),
        gio::DBusCallFlags::NONE,
        200,
        gio::Cancellable::NONE,
    ) {
        if let Some((names,)) = res.get::<(Vec<String>,)>() {
            if names.iter().any(|n| n == FEEDBACKD_BUS_NAME) {
                return true;
            }
        }
    }

    false
}

fn trigger_feedbackd(conn: &gio::DBusConnection, event_name: &str) {
    let hints: std::collections::HashMap<&str, glib::Variant> = std::collections::HashMap::new();
    conn.call(
        Some(FEEDBACKD_BUS_NAME),
        FEEDBACKD_OBJ_PATH,
        FEEDBACKD_IFACE,
        "TriggerFeedback",
        Some(&(APP_ID, event_name, hints, -1i32).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        250,
        gio::Cancellable::NONE,
        |_| {},
    );
}

fn upload_rumble(
    fd: RawFd,
    length_ms: u16,
    strong: u16,
    weak: u16,
    effect_id: i16,
) -> Result<i16, std::io::Error> {
    let mut effect = FfEffect {
        type_: FF_RUMBLE as u16,
        id: effect_id,
        direction: 0x4000,
        trigger: FfTrigger::default(),
        replay: FfReplay {
            length: length_ms,
            delay: 0,
        },
        u: FfEffectUnion {
            rumble: FfRumbleEffect {
                strong_magnitude: strong,
                weak_magnitude: weak,
            },
        },
    };

    let rc = unsafe { ioctl(fd, EVIOCSFF, &mut effect as *mut FfEffect) };
    if rc < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(effect.id)
    }
}

fn get_hidraw_interface_num(hidraw_name: &str) -> Option<u32> {
    let sys_dev = format!("/sys/class/hidraw/{}/device", hidraw_name);
    let real = fs::canonicalize(&sys_dev).ok()?;
    for candidate in [
        real.join("bInterfaceNumber"),
        real.join("../bInterfaceNumber"),
    ] {
        if let Ok(text) = fs::read_to_string(&candidate) {
            if let Ok(val) = u32::from_str_radix(text.trim(), 16) {
                return Some(val);
            }
        }
    }
    None
}

fn probe_backend(mode: HapticsMode) -> Backend {
    if mode == HapticsMode::Disabled {
        return Backend::None;
    }

    // 1. Check feedbackd when in Auto or FeedbackdOnly mode
    if matches!(mode, HapticsMode::Auto | HapticsMode::FeedbackdOnly) {
        if let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
            if feedbackd_available(&conn) {
                return Backend::Feedbackd(conn);
            }
        }
        if mode == HapticsMode::FeedbackdOnly {
            return Backend::None;
        }
    }

    let mut targets: Vec<DirectTarget> = Vec::new();

    // 2. Steam Deck direct hidraw (VID 28de, PID 1205, USB interface 2)
    if let Ok(entries) = fs::read_dir("/dev") {
        let mut hidraws: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("hidraw") {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        hidraws.sort();
        for name in hidraws {
            if let Some(iface) = get_hidraw_interface_num(&name) {
                if iface != 2 {
                    continue;
                }
            }
            let path = format!("/dev/{}", name);
            let Ok(file) = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(o_nonblock())
                .open(&path)
            else {
                continue;
            };
            let mut info = HidrawDevinfo {
                bustype: 0,
                vendor: 0,
                product: 0,
            };
            if unsafe { ioctl(file.as_raw_fd(), HIDIOCGRAWINFO, &mut info as *mut _) } >= 0 {
                let vid = info.vendor as u16 as u32;
                let pid = info.product as u16 as u32;
                if vid == VALVE_VID && pid == STEAM_DECK_PID {
                    targets.push(DirectTarget::SteamDeckHidraw { file });
                }
            }
        }
    }
    let has_deck_hidraw = !targets.is_empty();
    // 3. Linux evdev FF_RUMBLE devices (AYN Thor qcom-hv-haptics, InputPlumber, controllers)
    if let Ok(entries) = fs::read_dir("/dev/input") {
        let mut events: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("event") {
                    Some(format!("/dev/input/{}", name))
                } else {
                    None
                }
            })
            .collect();
        events.sort();
        for path in events {
            let Ok(file) = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(o_nonblock())
                .open(&path)
            else {
                continue;
            };
            let fd = file.as_raw_fd();
            let mut ev_bits = [0u8; 8];
            if unsafe { ioctl(fd, eviocgbit(0, ev_bits.len()), ev_bits.as_mut_ptr()) } < 0
                || !test_bit(&ev_bits, EV_FF)
            {
                continue;
            }
            let mut ff_bits = [0u8; (FF_MAX / 8) + 1];
            if unsafe { ioctl(fd, eviocgbit(EV_FF, ff_bits.len()), ff_bits.as_mut_ptr()) } < 0
                || !test_bit(&ff_bits, FF_RUMBLE)
            {
                continue;
            }
            let mut name_buf = [0u8; 256];
            let dev_name =
                if unsafe { ioctl(fd, eviocgname(name_buf.len()), name_buf.as_mut_ptr()) } >= 0 {
                    let len = name_buf
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(name_buf.len());
                    String::from_utf8_lossy(&name_buf[..len]).into_owned()
                } else {
                    String::new()
                };
            // Avoid double-triggering via Steam's virtual Xbox pad when direct Deck hidraw is active
            if has_deck_hidraw
                && (dev_name.contains("Steam Deck") || dev_name.contains("Microsoft X-Box 360 pad"))
            {
                continue;
            }
            if let Ok(slot_id) = upload_rumble(fd, 16, 0x2000, 0x5500, -1) {
                targets.push(DirectTarget::EvdevRumble { file, slot_id });
            }
        }
    }
    // 4. Sysfs vibrator fallback (Linux phones/tablets)
    if targets.is_empty() && std::path::Path::new("/sys/class/leds/vibrator/activate").exists() {
        targets.push(DirectTarget::SysfsVibrator);
    }
    if targets.is_empty() {
        Backend::None
    } else {
        Backend::Direct(targets)
    }
}

static HAPTICS: Mutex<Option<HapticsManager>> = Mutex::new(None);

fn trigger(is_release: bool) {
    if let Ok(mut guard) = HAPTICS.lock() {
        let mgr = guard.get_or_insert_with(HapticsManager::new);
        mgr.trigger(is_release);
    }
}

#[no_mangle]
pub extern "C" fn wheekboard_haptics_press() {
    trigger(false);
}

#[no_mangle]
pub extern "C" fn wheekboard_haptics_release() {
    trigger(true);
}

/// Reconfigures the haptics manager when the haptics-backend setting changes.
/// This allows immediate response to settings changes.
pub fn reconfigure() {
    if let Ok(mut guard) = HAPTICS.lock() {
        if let Some(mgr) = guard.as_mut() {
            mgr.reconfigure();
        }
    }
}
