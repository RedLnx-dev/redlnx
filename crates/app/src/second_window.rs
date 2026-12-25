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

//! The second window: the photo in focus, large, on another monitor while the
//! main window keeps the grid or the develop panels. It loads a page of its own
//! (`ui/second.html`) and takes none of the main window's native surface, file
//! drops or close handling. Where it was, and whether it was open, is kept in
//! `second-window.json` beside the settings.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use redlnx_app_commands_develop::tauri_commands::develop_frame_payload;
use serde::{Deserialize, Serialize};
use tauri::webview::Color;
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, RunEvent, WebviewWindow,
    WindowEvent,
};

const LABEL: &str = "second";
/// Tells the main page the window opened or closed, whoever did it.
const OPEN_EVENT: &str = "second-window://open";
/// The page's own background, so the window never flashes white.
const BACKGROUND: Color = Color(10, 10, 10, 255);
/// Settle window for persisting moved/resized bounds so Cmd+Q and crashes keep
/// the latest placement without writing on every drag tick.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(450);

static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);
static SAVE_PENDING: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("GDK_BACKEND").is_none_or(|backend| backend != "x11")
}

#[cfg(not(target_os = "linux"))]
const fn is_wayland() -> bool {
    false
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Placement {
    open: bool,
    monitor: Option<String>,
    monitor_origin: Option<(i32, i32)>,
    fullscreen: bool,
    /// Outer corner and inner size, in physical pixels.
    position: (i32, i32),
    size: (u32, u32),
}

impl Placement {
    fn has_bounds(&self) -> bool {
        self.size.0 >= 200 && self.size.1 >= 150
    }

    /// Whether the window's centre lies on `monitor`, whose place in the
    /// desktop can change under the same name.
    fn centred_on(&self, monitor: &Monitor) -> bool {
        if !self.has_bounds() {
            return false;
        }
        let (origin, extent) = (monitor.position(), monitor.size());
        let x = self.position.0 + self.size.0 as i32 / 2 - origin.x;
        let y = self.position.1 + self.size.1 as i32 / 2 - origin.y;
        (0..extent.width as i32).contains(&x) && (0..extent.height as i32).contains(&y)
    }

    /// Resolve the remembered monitor among every available display (including
    /// the main monitor, when the user moved the window there on purpose).
    /// Matching origin or centre first distinguishes identical twin monitors
    /// whose model name is shared on macOS and Linux.
    fn find_monitor<'a>(&self, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
        let same_origin = |monitor: &Monitor| {
            let pos = monitor.position();
            self.monitor_origin == Some((pos.x, pos.y))
        };
        if let Some(name) = self.monitor.as_ref() {
            if let Some(exact) = monitors.iter().find(|monitor| {
                monitor.name() == Some(name)
                    && (same_origin(monitor) || (!is_wayland() && self.centred_on(monitor)))
            }) {
                return Some(exact);
            }
            if let Some(by_name) = monitors.iter().find(|monitor| monitor.name() == Some(name)) {
                return Some(by_name);
            }
            return None;
        }
        monitors
            .iter()
            .find(|monitor| same_origin(monitor) || (!is_wayland() && self.centred_on(monitor)))
    }
}

fn placement_path() -> PathBuf {
    crate::state::default_app_config_dir().join("second-window.json")
}

fn remembered() -> Placement {
    let Ok(bytes) = std::fs::read(placement_path()) else {
        return Placement::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        tracing::warn!("second window placement unreadable: {error}");
        Placement::default()
    })
}

fn remember(window: &WebviewWindow, open: bool) -> Result<(), String> {
    let saved = remembered();
    let fullscreen = window.is_fullscreen().unwrap_or(saved.fullscreen);
    let minimized = window.is_minimized().unwrap_or(false);
    let current_monitor = (!minimized)
        .then(|| window.current_monitor().ok().flatten())
        .flatten();
    let (monitor, monitor_origin) = match current_monitor {
        Some(monitor) => {
            let pos = monitor.position();
            (monitor.name().cloned(), Some((pos.x, pos.y)))
        }
        None => (saved.monitor, saved.monitor_origin),
    };
    let (mut position, mut size) = (saved.position, saved.size);
    if !fullscreen && !minimized {
        if let Ok(inner) = window.inner_size()
            && inner.width >= 200
            && inner.height >= 150
        {
            size = (inner.width, inner.height);
        }
        if !is_wayland()
            && let Ok(outer) = window.outer_position()
        {
            position = (outer.x, outer.y);
        }
    }
    let placement = Placement {
        open,
        monitor,
        monitor_origin,
        fullscreen,
        position,
        size,
    };
    redlnx_common::canonical_io::atomic_write_json(&placement_path(), &placement)
        .map_err(|error| error.to_string())
}

/// Two thirds of `monitor`, in its middle.
fn middle_of(monitor: &Monitor) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let (origin, extent) = (monitor.position(), monitor.size());
    let size = PhysicalSize::new(
        (extent.width * 2 / 3).max(1),
        (extent.height * 2 / 3).max(1),
    );
    let position = PhysicalPosition::new(
        origin.x + extent.width.saturating_sub(size.width) as i32 / 2,
        origin.y + extent.height.saturating_sub(size.height) as i32 / 2,
    );
    (position, size)
}

/// Clamp remembered windowed bounds inside `monitor` so a display resize or
/// arrangement change can never reopen the window off-screen.
fn clamp_to_monitor(
    position: (i32, i32),
    size: (u32, u32),
    monitor: &Monitor,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let (origin, extent) = (monitor.position(), monitor.size());
    let max_w = extent.width.max(1);
    let max_h = extent.height.max(1);
    let width = size.0.clamp(max_w.min(480), max_w);
    let height = size.1.clamp(max_h.min(320), max_h);
    let max_x = origin.x + max_w.saturating_sub(width) as i32;
    let max_y = origin.y + max_h.saturating_sub(height) as i32;
    let x = position.0.clamp(origin.x, max_x.max(origin.x));
    let y = position.1.clamp(origin.y, max_y.max(origin.y));
    (
        PhysicalPosition::new(x, y),
        PhysicalSize::new(width, height),
    )
}

fn monitor_centre(monitor: &Monitor) -> PhysicalPosition<f64> {
    let (origin, extent) = (monitor.position(), monitor.size());
    PhysicalPosition::new(
        f64::from(origin.x) + f64::from(extent.width) / 2.0,
        f64::from(origin.y) + f64::from(extent.height) / 2.0,
    )
}

fn clear_develop_side(app: &AppHandle) {
    develop_frame_payload::set_second_window_open(false);
    #[cfg(feature = "gpu")]
    {
        app.state::<crate::state::AppState>()
            .native_preview
            .set_second_view(None);
    }
}

/// Open the window on its remembered monitor when still plugged in (including
/// the main monitor if the user moved it there). Otherwise open on a monitor
/// the main window is not on, filling it, or centred on the only monitor left.
fn open(app: &AppHandle) -> Result<(), String> {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return Ok(());
    }
    let text = |error: tauri::Error| error.to_string();
    let saved = remembered();
    let main = app.get_webview_window("main");
    let home = main
        .as_ref()
        .and_then(|window| window.current_monitor().ok().flatten());
    let monitors = app.available_monitors().map_err(text)?;
    let others: Vec<&Monitor> = monitors
        .iter()
        .filter(|monitor| {
            home.as_ref().is_some_and(|home| {
                home.position() != monitor.position() || home.size() != monitor.size()
            })
        })
        .collect();
    let kept = saved.find_monitor(&monitors);
    let target = kept
        .or_else(|| others.first().copied())
        .or(home.as_ref())
        .or_else(|| monitors.first());
    let fullscreen = if kept.is_some() {
        saved.fullscreen
    } else {
        !others.is_empty()
    };

    let window = crate::window_builder(app, LABEL, "second.html")
        .title("RedLnx")
        .background_color(BACKGROUND)
        .disable_drag_drop_handler()
        .focused(false)
        .visible(false)
        .build()
        .map_err(text)?;
    crate::app_icon::apply_saved_to_window(app, &window);

    if let Some(monitor) = target {
        let (position, size) = if kept.is_some() && saved.has_bounds() {
            clamp_to_monitor(saved.position, saved.size, monitor)
        } else {
            middle_of(monitor)
        };
        // Wayland compositors refuse client window positioning; degrade cleanly
        // without failing window creation.
        if !is_wayland()
            && let Err(error) = window.set_position(position)
        {
            tracing::warn!("second window position not applied: {error}");
        }
        if let Err(error) = window.set_size(size) {
            tracing::warn!("second window size not applied: {error}");
        }
    }
    // Fullscreen applies after show so macOS grants it to a visible window, and
    // `set_fullscreen_on_monitor` places it on the right output on Wayland too.
    window.show().map_err(text)?;
    if fullscreen {
        let placed = target.is_some_and(|monitor| {
            if let Err(error) = window.set_fullscreen_on_monitor(monitor_centre(monitor)) {
                tracing::warn!("second window fullscreen on monitor failed: {error}");
                return false;
            }
            true
        });
        if !placed && let Err(error) = window.set_fullscreen(true) {
            tracing::warn!("second window fullscreen failed: {error}");
        }
    }
    if let Some(main) = main {
        let _ = main.set_focus();
    }
    develop_frame_payload::set_second_window_open(true);
    let _ = app.emit(OPEN_EVENT, true);
    if let Err(error) = remember(&window, true) {
        tracing::warn!("second window placement not saved: {error}");
    }
    Ok(())
}

/// Close the window, keeping its placement. `reopen` brings it back at the next
/// start.
fn close(app: &AppHandle, reopen: bool) {
    clear_develop_side(app);
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    if let Err(error) = remember(&window, reopen) {
        tracing::warn!("second window placement not saved: {error}");
    }
    let _ = window.destroy();
}

/// Prevent any further second-window writes or opens during process teardown.
pub(crate) fn mark_shutting_down() {
    SHUTTING_DOWN.store(true, Ordering::Release);
}

/// Persist placement (`open: true`) and destroy the second window during
/// shutdown (`ExitRequested`, signals, catalog restart, main window closing).
pub(crate) fn close_for_shutdown(app: &AppHandle) {
    SHUTTING_DOWN.store(true, Ordering::Release);
    close(app, true);
}

fn schedule_save(app: AppHandle) {
    if SHUTTING_DOWN.load(Ordering::Acquire) {
        return;
    }
    SAVE_SEQ.fetch_add(1, Ordering::AcqRel);
    if SAVE_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    tauri::async_runtime::spawn_blocking(move || {
        loop {
            let seen = SAVE_SEQ.load(Ordering::Acquire);
            std::thread::sleep(SAVE_DEBOUNCE);
            if SAVE_SEQ.load(Ordering::Acquire) != seen {
                continue;
            }
            SAVE_PENDING.store(false, Ordering::Release);
            if !SHUTTING_DOWN.load(Ordering::Acquire)
                && let Some(window) = app.get_webview_window(LABEL)
                && let Err(error) = remember(&window, true)
            {
                tracing::warn!("second window placement not saved: {error}");
            }
            if SAVE_SEQ.load(Ordering::Acquire) != seen
                && !SAVE_PENDING.swap(true, Ordering::AcqRel)
            {
                continue;
            }
            break;
        }
    });
}

fn restore(app: &AppHandle) {
    let saved = remembered();
    let there = saved.open
        && app
            .available_monitors()
            .is_ok_and(|monitors| saved.find_monitor(&monitors).is_some());
    if there && let Err(error) = open(app) {
        tracing::warn!("second window not reopened: {error}");
    }
}

/// The window's part of the run loop: it comes back once the launcher handed
/// over to the main window, and goes when the main window does, so it never
/// keeps the process alive. Returns whether `event` was its own close request,
/// which concerns nothing else. Window getters wait on this loop, so the work
/// runs on a blocking thread.
pub(crate) fn on_run_event(app: &AppHandle, event: &RunEvent) -> bool {
    let RunEvent::WindowEvent { label, event, .. } = event else {
        return false;
    };
    let handle = app.clone();
    match (label.as_str(), event) {
        (LABEL, WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            let reopen = SHUTTING_DOWN.load(Ordering::Acquire);
            tauri::async_runtime::spawn_blocking(move || close(&handle, reopen));
            return true;
        }
        (LABEL, WindowEvent::Destroyed) => {
            clear_develop_side(app);
            let _ = app.emit(OPEN_EVENT, false);
        }
        (LABEL, WindowEvent::Moved(_) | WindowEvent::Resized(_)) => {
            schedule_save(handle);
        }
        ("main", WindowEvent::Destroyed) => {
            SHUTTING_DOWN.store(true, Ordering::Release);
            tauri::async_runtime::spawn_blocking(move || {
                close(&handle, true);
                // If destroying the second window did not trigger normal exit
                // (e.g. during a macOS fullscreen space transition), exit now.
                std::thread::sleep(Duration::from_millis(500));
                if !crate::shutdown::is_started() {
                    handle.exit(0);
                }
            });
        }
        ("launcher", WindowEvent::Destroyed) => {
            tauri::async_runtime::spawn_blocking(move || restore(&handle));
        }
        _ => {}
    }
    false
}

#[tauri::command]
pub async fn toggle_second_window(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if app.get_webview_window(LABEL).is_some() {
            close(&app, false);
            return Ok(());
        }
        open(&app)
    })
    .await
    .map_err(|error| format!("second window task failed: {error}"))?
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub struct FrameView {
    width: f64,
    height: f64,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub struct FrameCrop {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FrameMeta {
    native: [f64; 2],
    part: [f64; 4],
    sharp: bool,
    uncropped: bool,
}

/// Binary packet: `[u32 header_len LE][UTF-8 JSON FrameMeta][raw JPEG bytes]`.
fn encode_picture(meta: &FrameMeta, jpeg: &[u8]) -> Result<Vec<u8>, String> {
    let header =
        serde_json::to_vec(meta).map_err(|error| format!("second frame header encode: {error}"))?;
    let len = u32::try_from(header.len()).map_err(|_| "second frame header too large")?;
    let mut out = Vec::with_capacity(4 + header.len() + jpeg.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(jpeg);
    Ok(out)
}

/// The develop frame on screen when it is `photo_path`'s, encoded as a compact
/// raw-byte packet (`FrameMeta` + JPEG). Empty when there is none to show, or
/// when `photo_path` is empty (which clears any parked second-window zoom
/// state).
#[tauri::command]
pub async fn second_window_frame(
    app: AppHandle,
    photo_path: String,
    max_dim: u32,
    view: Option<FrameView>,
    crop: Option<FrameCrop>,
    before: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        develop_frame(
            &app,
            &photo_path,
            max_dim,
            view,
            crop,
            before.unwrap_or(false),
        )
    })
    .await
    .map_err(|error| format!("second window frame task failed: {error}"))?
    .map(tauri::ipc::Response::new)
}

fn develop_frame(
    app: &AppHandle,
    photo_path: &str,
    max_dim: u32,
    view: Option<FrameView>,
    crop: Option<FrameCrop>,
    before: bool,
) -> Result<Vec<u8>, String> {
    if SHUTTING_DOWN.load(Ordering::Acquire) || photo_path.is_empty() {
        #[cfg(feature = "gpu")]
        app.state::<crate::state::AppState>()
            .native_preview
            .set_second_view(None);
        return Ok(Vec::new());
    }
    let shown = app
        .get_webview_window(LABEL)
        .is_some_and(|window| !window.is_minimized().unwrap_or(false));
    if !shown {
        return Ok(Vec::new());
    }

    #[cfg(feature = "gpu")]
    {
        use redlnx_app_commands_develop::native_preview_presenter::{
            NativePreviewCrop, SecondView,
        };

        let side = f64::from(max_dim.max(1));
        let second_view = match view {
            Some(view) => SecondView {
                width: view.width,
                height: view.height,
                zoom: view.zoom,
                pan_x: view.pan_x,
                pan_y: view.pan_y,
            }
            .validate()?,
            None => SecondView {
                width: side,
                height: side,
                zoom: 1.0,
                pan_x: 0.0,
                pan_y: 0.0,
            },
        };
        let preview_crop = crop
            .map(|crop| {
                NativePreviewCrop {
                    left: crop.left,
                    top: crop.top,
                    right: crop.right,
                    bottom: crop.bottom,
                }
                .validate()
            })
            .transpose()?;
        let state = app.state::<crate::state::AppState>();
        if state.native_preview.set_second_view(Some(second_view)) {
            redlnx_app_commands_develop::tauri_commands::render_session::refine_for_second_window(
                &state,
            );
        }
        if let Some(picture) = state.native_preview.second_picture(
            photo_path,
            second_view,
            before,
            preview_crop,
            max_dim.max(1),
        )? {
            return encode_picture(
                &FrameMeta {
                    native: [picture.native.0, picture.native.1],
                    part: picture.part,
                    sharp: picture.sharp,
                    uncropped: false,
                },
                &picture.jpeg,
            );
        }
    }
    #[cfg(not(feature = "gpu"))]
    let _ = (max_dim, view);

    if let Some((jpeg, width, height)) =
        develop_frame_payload::latest_compressed_frame(photo_path, before)
    {
        return encode_picture(
            &FrameMeta {
                native: [f64::from(width), f64::from(height)],
                part: [0.0, 0.0, 1.0, 1.0],
                sharp: true,
                uncropped: crop.is_some(),
            },
            &jpeg,
        );
    }
    Ok(Vec::new())
}
