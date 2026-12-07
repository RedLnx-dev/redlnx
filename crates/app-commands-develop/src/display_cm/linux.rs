// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// SPDX-License-Identifier: AGPL-3.0-only
//
// Linux display-profile discovery. The window's monitor and the X11 root
// properties are GDK state, readable only on the GTK main thread, while the
// preview resolves its transform on render and presenter threads. Renders read
// the last snapshot and, once it is older than `REFRESH_AFTER`, a background
// thread rebuilds it: a monitor or profile change reaches a following render,
// and no frame ever waits on D-Bus or on the main thread.

use std::collections::HashMap;
use std::ffi::c_ulong;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use gtk::glib::variant::ObjectPath;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use tauri::WebviewWindow;

use super::{DisplayCmResolution, icc_description, resolve_from_icc};

const REFRESH_AFTER: Duration = Duration::from_secs(1);
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(2);
const DBUS_TIMEOUT_MS: i32 = 500;
const MAX_PROFILE_BYTES: c_ulong = 16 << 20;
const COLORD: &str = "org.freedesktop.ColorManager";
const DBUS_PROPERTIES: &str = "org.freedesktop.DBus.Properties";

static WINDOW: OnceLock<WebviewWindow> = OnceLock::new();
static SYSTEM_MANAGED: AtomicBool = AtomicBool::new(false);
static REFRESHING: AtomicBool = AtomicBool::new(false);
static SNAPSHOT: Mutex<Snapshot> = Mutex::new(Snapshot {
    resolution: DisplayCmResolution::NoProfile,
    source: "none",
    profile: None,
    taken: None,
});

struct Snapshot {
    resolution: DisplayCmResolution,
    source: &'static str,
    /// The profile's own `desc` name, for the settings page.
    profile: Option<String>,
    taken: Option<Instant>,
}

/// Register the preview window. Call on the GTK main thread once the window
/// exists.
pub fn track_window(window: WebviewWindow) {
    if let Ok(gtk_window) = window.gtk_window()
        && compositor_manages_colour(&gtk_window.display())
    {
        SYSTEM_MANAGED.store(true, Ordering::Relaxed);
        tracing::info!(
            target: "redlnx_app::display_cm",
            "display-cm source=wayland-compositor state={}",
            DisplayCmResolution::SystemManaged.label()
        );
        return;
    }
    let _ = WINDOW.set(window);
    refresh_in_background();
}

pub(super) fn current() -> DisplayCmResolution {
    if SYSTEM_MANAGED.load(Ordering::Relaxed) {
        return DisplayCmResolution::SystemManaged;
    }
    let snapshot = SNAPSHOT.lock().unwrap_or_else(PoisonError::into_inner);
    let resolution = snapshot.resolution;
    let stale = snapshot
        .taken
        .is_none_or(|taken| taken.elapsed() >= REFRESH_AFTER);
    drop(snapshot);
    if stale {
        refresh_in_background();
    }
    resolution
}

pub(super) fn profile_name() -> Option<String> {
    SNAPSHOT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .profile
        .clone()
}

/// A compositor that speaks the colour-management protocol converts untagged
/// (sRGB) surfaces to the output profile itself.
fn compositor_manages_colour(display: &gdk::Display) -> bool {
    if display.type_().name() != "GdkWaylandDisplay" {
        return false;
    }
    let display = display
        .as_ptr()
        .cast::<gdk_wayland_sys::GdkWaylandDisplay>();
    [c"wp_color_manager_v1", c"xx_color_manager_v4"]
        .iter()
        .any(|global| {
            // SAFETY: `display` is a live GdkWaylandDisplay (type checked
            // above), queried on the GTK main thread.
            unsafe {
                gdk_wayland_sys::gdk_wayland_display_query_registry(display, global.as_ptr()) != 0
            }
        })
}

fn refresh_in_background() {
    let Some(window) = WINDOW.get() else {
        return;
    };
    if REFRESHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let window = window.clone();
    let spawned = std::thread::Builder::new()
        .name("display-profile".into())
        .spawn(move || {
            store(read_snapshot(&window));
            REFRESHING.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        REFRESHING.store(false, Ordering::Release);
    }
}

fn store(next: Snapshot) {
    let mut snapshot = SNAPSHOT.lock().unwrap_or_else(PoisonError::into_inner);
    let changed = snapshot.taken.is_none()
        || snapshot.source != next.source
        || snapshot.resolution != next.resolution
        || snapshot.profile != next.profile;
    if changed {
        tracing::info!(
            target: "redlnx_app::display_cm",
            "display-cm source={} profile={:?} state={}",
            next.source,
            next.profile.as_deref().unwrap_or("-"),
            next.resolution.label()
        );
    }
    *snapshot = next;
}

fn read_snapshot(window: &WebviewWindow) -> Snapshot {
    let model = on_main_thread(window, |gtk_window| {
        monitor_of(gtk_window)?.model().map(String::from)
    });
    let (icc, source) = match colord_profile(model.as_deref()) {
        Some(icc) => (Some(icc), "colord"),
        None => match on_main_thread(window, x11_icc_profile) {
            Some(icc) => (Some(icc), "x11-icc-profile"),
            None => (None, "none"),
        },
    };
    Snapshot {
        profile: icc.as_deref().and_then(icc_description),
        resolution: resolve_from_icc(icc),
        source,
        taken: Some(Instant::now()),
    }
}

fn on_main_thread<T: Send + 'static>(
    window: &WebviewWindow,
    read: fn(&gtk::ApplicationWindow) -> Option<T>,
) -> Option<T> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let source = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = sender.send(source.gtk_window().ok().and_then(|w| read(&w)));
        })
        .ok()?;
    receiver.recv_timeout(MAIN_THREAD_TIMEOUT).ok().flatten()
}

fn monitor_of(window: &gtk::ApplicationWindow) -> Option<gdk::Monitor> {
    window.display().monitor_at_window(&window.window()?)
}

/// The profile the ICC Profiles in X convention publishes on the root window:
/// `_ICC_PROFILE` for the first screen, `_ICC_PROFILE_<n>` for the others.
fn x11_icc_profile(window: &gtk::ApplicationWindow) -> Option<Vec<u8>> {
    let display = window.display();
    if display.type_().name() != "GdkX11Display" {
        return None;
    }
    let monitor = monitor_of(window)?;
    let index =
        (0..display.n_monitors()).find(|&i| display.monitor(i).as_ref() == Some(&monitor))?;
    let atom = match index {
        0 => "_ICC_PROFILE".to_owned(),
        n => format!("_ICC_PROFILE_{n}"),
    };
    let root = display.default_screen().root_window()?;
    let (_, format, data) = gdk::property_get(
        &root,
        &gdk::Atom::intern(&atom),
        &gdk::Atom::intern("CARDINAL"),
        0,
        MAX_PROFILE_BYTES,
        0,
    )?;
    (format == 8 && !data.is_empty()).then_some(data)
}

/// The default profile colord assigns to the display showing the window: the
/// device whose model or connector matches the GDK monitor, or the only
/// profiled display when there is just one.
fn colord_profile(monitor: Option<&str>) -> Option<Vec<u8>> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
    let call = |path: &str, interface: &str, method: &str, args: glib::Variant| {
        bus.call_sync(
            Some(COLORD),
            path,
            interface,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            DBUS_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()
    };
    let devices: Vec<ObjectPath> = call(
        "/org/freedesktop/ColorManager",
        COLORD,
        "GetDevicesByKind",
        ("display",).to_variant(),
    )?
    .child_value(0)
    .get()?;
    let profiled: Vec<(HashMap<String, glib::Variant>, ObjectPath)> = devices
        .iter()
        .filter_map(|device| {
            let properties: HashMap<String, glib::Variant> = call(
                device.as_str(),
                DBUS_PROPERTIES,
                "GetAll",
                ("org.freedesktop.ColorManager.Device",).to_variant(),
            )?
            .child_value(0)
            .get()?;
            let enabled = properties
                .get("Enabled")
                .and_then(|value| value.get::<bool>())
                .unwrap_or(true);
            // colord lists the device's default profile first.
            let profile = properties
                .get("Profiles")?
                .get::<Vec<ObjectPath>>()?
                .into_iter()
                .next()?;
            enabled.then_some((properties, profile))
        })
        .collect();
    let shows_window = |properties: &HashMap<String, glib::Variant>| {
        let Some(monitor) = monitor else {
            return false;
        };
        let model = properties
            .get("Model")
            .and_then(|value| value.get::<String>());
        let connector = properties
            .get("Metadata")
            .and_then(|value| value.get::<HashMap<String, String>>())
            .and_then(|metadata| metadata.get("XRANDR_name").cloned());
        model.as_deref() == Some(monitor) || connector.as_deref() == Some(monitor)
    };
    let profile = match profiled
        .iter()
        .find(|(properties, _)| shows_window(properties))
    {
        Some((_, profile)) => profile,
        None if profiled.len() == 1 => &profiled[0].1,
        None => return None,
    };
    let filename = call(
        profile.as_str(),
        DBUS_PROPERTIES,
        "Get",
        ("org.freedesktop.ColorManager.Profile", "Filename").to_variant(),
    )?
    .child_value(0)
    .get::<glib::Variant>()?
    .get::<String>()?;
    std::fs::read(filename).ok()
}
