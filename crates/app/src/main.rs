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

//! The desktop process, and the order a first run goes through:
//!
//! 1. `main`: the helper modes (`--gpu-probe`, `--enhancer-worker`,
//!    `--nr-ncnn-probe`, the Windows ML plugin install, `--migraphx-compile`,
//!    `--nr-worker`) return early. The app itself starts the log, resolves the
//!    ONNX Runtime core (`runtime_setup::configure_onnxruntime_runtime`) and
//!    warms the GPU context on its own thread, once a probe process opened the
//!    same driver (`runtime_setup::gpu_opens_safely`).
//! 2. The launcher window runs `app_warmup` (app-commands-catalog
//!    `warmup.rs`). With no catalog its `catalog` step fails at once and the
//!    onboarding wizard asks for one.
//! 3. Creating or opening a catalog writes the pointer and restarts the app
//!    (`redlnx_app::catalog_dir`). The next warmup opens the store, running
//!    `initdb` with the PostgreSQL the bundle ships the first time
//!    (`redlnx_catalog::lifecycle`); nothing is downloaded.
//! 4. Runtime flavours, feature models and camera looks install only from the
//!    System Check and Settings (app-commands-workflow `settings.rs`); a
//!    flavour takes effect at the next start (`redlnx_app::runtime_install`).
//!    The CLIP weights download at the first embedding pass or text search
//!    (`redlnx_ml::clip::hub`).
//! 5. Vendor engines compile on this machine at rest, before a mask's first
//!    use and before a sensor-denoise batch (`redlnx_app::engine_compile`);
//!    the idle scheduler (`spawn_idle_scheduler`) drives the work at rest.

// No console window beside the app on Windows release builds.
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![recursion_limit = "256"]

pub(crate) use redlnx_app_commands_develop::display_cm;
#[cfg(all(target_os = "linux", feature = "gpu"))]
pub(crate) use redlnx_app_commands_develop::linux_wayland_preview_host;
mod app_icon;
mod appearance;
mod external_editor;
mod media_watcher;
#[cfg(target_os = "linux")]
mod resource_telemetry;
mod second_window;
mod shutdown;
mod smoke_test;
pub(crate) use redlnx_app_commands_develop::state;
mod tauri_commands;

// Shared with the headless bins via the lib crate; re-exported for `crate::…`
// paths.
pub(crate) use redlnx_app::{logging, runtime_setup, types};

use std::sync::atomic::{AtomicBool, Ordering};

use redlnx_common::SystemInfo;

use crate::logging::{
    current_log_path, init_file_logging, install_panic_logging_hook, log_error, log_info,
};
use crate::runtime_setup::{debug_resource_resolution_report, resolve_scene_classifier_model_path};
use crate::state::AppState;
use crate::types::{BuildInfo, SavePick};
use tauri::Manager;

/// How long a window may take to honour a close request before it is destroyed
/// from the backend, unless its page says it is at work on the answer.
const CLOSE_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// The page took the close request in hand: it is saving what the user typed,
/// under its own timeout, or asking what to do with what it could not save.
static CLOSE_HELD: AtomicBool = AtomicBool::new(false);

#[tauri::command]
fn hold_window_close() {
    CLOSE_HELD.store(true, Ordering::SeqCst);
}

/// The launcher window is gone after handover, so any surviving window is the
/// fallback: a second launch must never end as a discarded click.
fn focus_existing_instance(app: &tauri::AppHandle) {
    let window = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next());
    if let Some(window) = window {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hardware of the compute adapter. Accelerator readiness depends on the
/// install on disk and comes from `get_runtime_status`.
#[tauri::command(async)]
fn get_system_info() -> SystemInfo {
    let mut info = SystemInfo::current();
    #[cfg(feature = "gpu")]
    if let Some(adapter) = redlnx_render::gpu::probe::adapter_snapshot() {
        info.gpu_info = Some(format!(
            "{} ({}, vendor {:04x}, device {:04x})",
            adapter.name, adapter.backend, adapter.vendor, adapter.device
        ));
    }
    // Read after the adapter: probing it is what sizes the device.
    let (ram, device) = redlnx_common::resource_budget::totals();
    info.total_ram_mb = ram >> 20;
    info.gpu_memory_mb = device.map(|bytes| bytes >> 20);
    info
}

#[tauri::command]
fn get_build_info() -> BuildInfo {
    BuildInfo {
        version: env!("REDLNX_APP_VERSION").to_string(),
        version_label: env!("REDLNX_BUILD_VERSION_LABEL").to_string(),
        git_sha: env!("REDLNX_BUILD_GIT_SHA").to_string(),
        git_branch: env!("REDLNX_BUILD_GIT_BRANCH").to_string(),
        build_timestamp: env!("REDLNX_BUILD_TIMESTAMP").to_string(),
    }
}

// The start directory is a remembered choice that may since have vanished: a
// non-directory falls back to the platform default.
fn file_dialog(
    app: &tauri::AppHandle,
    start_dir: Option<String>,
) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;

    let builder = app.dialog().file();
    match start_dir.filter(|dir| std::path::Path::new(dir).is_dir()) {
        Some(dir) => builder.set_directory(dir),
        None => builder,
    }
}

#[tauri::command]
async fn select_folder(
    app: tauri::AppHandle,
    start_dir: Option<String>,
) -> Result<Option<String>, String> {
    let folder_path = file_dialog(&app, start_dir).blocking_pick_folder();

    Ok(folder_path.map(|p| p.to_string()))
}

#[tauri::command]
async fn select_save_file(
    app: tauri::AppHandle,
    start_dir: Option<String>,
    file_name: String,
    extension: String,
) -> Result<Option<SavePick>, String> {
    let picked = file_dialog(&app, start_dir)
        .add_filter(extension.to_uppercase(), &[extension.as_str()])
        .set_file_name(file_name)
        .blocking_save_file();

    let Some(picked) = picked else {
        return Ok(None);
    };

    let path = picked.into_path().map_err(|error| error.to_string())?;
    Ok(Some(SavePick {
        dir: path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned()),
        path: path.to_string_lossy().into_owned(),
    }))
}

#[tauri::command]
async fn select_catalog_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let file_path = app
        .dialog()
        .file()
        .add_filter("Lightroom catalog", &["lrcat"])
        .blocking_pick_file();

    Ok(file_path.map(|p| p.to_string()))
}

#[tauri::command]
async fn select_gpx_files(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    Ok(app
        .dialog()
        .file()
        .add_filter("GPX tracks", &["gpx"])
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .map(|path| path.to_string())
        .collect())
}

#[tauri::command]
async fn select_photo_sources(
    app: tauri::AppHandle,
    directory: bool,
    start_dir: Option<String>,
) -> Result<Vec<String>, String> {
    if directory {
        let selected = file_dialog(&app, start_dir).blocking_pick_folders();
        return Ok(selected
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.to_string())
            .collect());
    }
    // The Import takes catalogs and exported workspaces through the same pick.
    let mut extensions: Vec<&str> = vec!["lrcat", "redlnxworkspace"];
    extensions.extend_from_slice(redlnx_common::media::RENDERED_EXTENSIONS);
    extensions.extend_from_slice(redlnx_common::media::RAW_EXTENSIONS);
    let selected = file_dialog(&app, start_dir)
        .add_filter("Photos and catalogs", &extensions)
        .blocking_pick_files();
    Ok(selected
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string())
        .collect())
}

#[tauri::command]
async fn select_folders(
    app: tauri::AppHandle,
    start_dir: Option<String>,
) -> Result<Vec<String>, String> {
    let selected = file_dialog(&app, start_dir).blocking_pick_folders();
    Ok(selected
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string())
        .collect())
}

#[tauri::command]
async fn open_path(path: String) -> Result<(), String> {
    let requested = std::path::PathBuf::from(path.trim());
    // A file is shown selected in its folder, never opened in another app.
    if requested.is_file() {
        return tauri_plugin_opener::reveal_item_in_dir(&requested)
            .map_err(|e| format!("Failed to reveal path: {e}"));
    }
    let path_to_open = if requested.exists() {
        requested
    } else if requested.extension().is_some() {
        requested
            .parent()
            .filter(|parent| parent.exists())
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| format!("Path does not exist: {}", requested.display()))?
    } else {
        return Err(format!("Path does not exist: {}", requested.display()));
    };

    open::that(&path_to_open).map_err(|e| format!("Failed to open path: {}", e))
}

/// Open the sheet last written for printing in the system's PDF application.
#[tauri::command]
async fn open_print_sheet() -> Result<(), String> {
    let sheet = redlnx_app::print_sheet::PRINTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .ok_or("no sheet to print")?;
    tauri::async_runtime::spawn_blocking(move || open::that_detached(&sheet))
        .await
        .map_err(|error| format!("open the sheet: {error}"))?
        .map_err(|error| format!("open the sheet: {error}"))
}

/// On Windows the webviews of one process share a browser environment, and one
/// created with other arguments than the configured windows' is refused.
pub(crate) fn window_builder<'a>(
    app: &'a tauri::AppHandle,
    label: &str,
    page: &str,
) -> tauri::WebviewWindowBuilder<'a, tauri::Wry, tauri::AppHandle> {
    let builder = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App(page.into()));
    let windows = &app.config().app.windows;
    match windows
        .iter()
        .find_map(|window| window.additional_browser_args.as_deref())
    {
        Some(args) => builder.additional_browser_args(args),
        None => builder,
    }
}

const PRINT_WINDOW_LABEL: &str = "print";

/// Open the dedicated print window holding only the rendered sheets at exact
/// `@page` dimensions. Visible by default because macOS WKWebView attaches
/// `NSPrintOperation` modally to the webview's window.
#[tauri::command]
async fn print_open_native_dialog(app: tauri::AppHandle) -> Result<(), String> {
    if redlnx_app::print_sheet::current_print_session().is_none() {
        return Err("no print session ready".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Left open from the last job: it reads the new session again. Closing
        // it would take that session with it.
        if let Some(open) = app.get_webview_window(PRINT_WINDOW_LABEL) {
            open.reload()
                .map_err(|error| format!("reload print window: {error}"))?;
            let _ = open.set_focus();
            return Ok(());
        }
        window_builder(&app, PRINT_WINDOW_LABEL, "print.html")
            .title("RedLnx — Print")
            .inner_size(760.0, 620.0)
            .center()
            .disable_drag_drop_handler()
            .build()
            .map_err(|error| format!("open print window: {error}"))?;
        Ok(())
    })
    .await
    .map_err(|error| format!("open print window task failed: {error}"))?
}

#[tauri::command]
fn print_session_pages() -> Result<redlnx_app::print_sheet::PrintSession, String> {
    redlnx_app::print_sheet::current_print_session()
        .ok_or_else(|| "no print session active".to_string())
}

/// Trigger the platform's native print dialog on the dedicated print window
/// (Windows WebView2 `window.print()`, macOS `NSPrintOperation`, Linux
/// `WebKitPrintOperation`).
#[tauri::command]
fn print_trigger_window(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window(PRINT_WINDOW_LABEL)
        .ok_or_else(|| "print window is not open".to_string())?;
    window
        .print()
        .map_err(|error| format!("trigger system print: {error}"))
}

#[tauri::command]
fn print_close_session(app: tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(PRINT_WINDOW_LABEL) {
        let _ = window.destroy();
    }
    redlnx_app::print_sheet::cleanup_print_session();
}

#[tauri::command]
async fn select_photo_files(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let selected = app
        .dialog()
        .file()
        .add_filter(
            "Photos",
            &[
                redlnx_common::media::RAW_EXTENSIONS,
                redlnx_common::media::RENDERED_EXTENSIONS,
            ]
            .concat(),
        )
        .blocking_pick_files();

    Ok(selected
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string())
        .collect())
}

#[tauri::command]
async fn select_cover_image_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let selected = app
        .dialog()
        .file()
        .add_filter("Cover images", &["jpg", "jpeg", "png", "webp", "avif"])
        .blocking_pick_file();

    Ok(selected.map(|p| p.to_string()))
}

fn headless_style_pack_export() -> Option<std::process::ExitCode> {
    let mut args = arguments_without_data_root().into_iter();
    if args.next().as_deref() != Some("--export-alter-ego-pack") {
        return None;
    }
    let values: Vec<String> = args.collect();
    if values.len() != 4 {
        eprintln!(
            "usage: redlnx-app --export-alter-ego-pack <alter_ego.json> <dest-dir> <name> <slug>"
        );
        return Some(std::process::ExitCode::from(2));
    }
    let result = crate::tauri_commands::style_pack::export_named_alter_ego_pack(
        std::path::Path::new(&values[0]),
        std::path::Path::new(&values[1]),
        values[2].clone(),
        values[3].clone(),
    );
    match result {
        Ok(path) => {
            println!("{}", path.display());
            Some(std::process::ExitCode::SUCCESS)
        }
        Err(error) => {
            eprintln!("style pack export failed: {error}");
            Some(std::process::ExitCode::FAILURE)
        }
    }
}

/// Log render features and the resolved ONNX provider: both degrade silently,
/// so this line is the only witness. The GPU context reports off-thread.
fn log_build_identity() {
    let features = redlnx_render::build_features_line();
    let gpu_context = if cfg!(feature = "gpu") {
        "initializing off-thread"
    } else {
        "disabled (feature off)"
    };
    log_info(format!(
        "build identity: {features} | onnx provider: {} (requested device {}) | gpu context: {gpu_context}",
        redlnx_ml::preferred_provider_hint(),
        redlnx_ml::requested_device(),
    ));
}

/// The catalog of this run, which holds every user file of the session.
fn log_catalog() {
    match (
        redlnx_app::catalog_dir::root(),
        redlnx_app::catalog_dir::pointed(),
    ) {
        (Some(root), _) => log_info(format!("catalog '{}'", root.display())),
        (None, Some(pointed)) => log_info(format!("catalog not found at '{}'", pointed.display())),
        (None, None) => log_info("no catalog yet"),
    }
}

/// Prefixes of the variables the app and its libraries read for themselves.
const OWN_ENV_PREFIXES: [&str; 4] = ["REDLNX_", "WGPU_", "RAWLER_", "ORT_"];

/// The helper processes the app starts itself: they inherit the variables the
/// app published for them.
fn is_helper_process() -> bool {
    std::env::args().nth(1).is_some_and(|mode| {
        [
            runtime_setup::GPU_PROBE_ARG,
            "--enhancer-worker",
            "--nr-ncnn-probe",
            "--nr-worker",
            redlnx_app::winml_plugin::ARG,
            redlnx_app::engine_compile::MIGRAPHX_COMPILE_ARG,
        ]
        .contains(&mode.as_str())
    })
}

/// Forget every variable of the app's own that the machine or the shell set.
/// One left behind would change what the app renders or loads with no trace
/// in the session; the app publishes its own afterwards, from the settings.
/// Windows matches names without case, so the comparison does too.
fn drop_inherited_overrides() {
    let inherited: Vec<std::ffi::OsString> = std::env::vars_os()
        .map(|(name, _)| name)
        .filter(|name| {
            let name = name.to_string_lossy().to_ascii_uppercase();
            OWN_ENV_PREFIXES
                .iter()
                .any(|prefix| name.starts_with(prefix))
        })
        .collect();
    for name in inherited {
        // SAFETY: the first statement of `main`: no other thread exists yet.
        unsafe { std::env::remove_var(name) };
    }
}

/// Microsoft's WebView2 Runtime installer (its Evergreen bootstrapper), the
/// link the Windows installer downloads it from.
#[cfg(windows)]
const WEBVIEW2_DOWNLOAD_URL: &str = "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

/// A native error box, for the failures that leave the app without a webview
/// to show them in. With `ask`, Yes and No buttons; true on Yes.
#[cfg(windows)]
fn startup_error_box(text: &str, ask: bool) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    const MB_YESNO: u32 = 0x4;
    const MB_ICONERROR: u32 = 0x10;
    const IDYES: i32 = 6;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, caption) = (wide(text), wide("RedLnx"));
    let kind = MB_ICONERROR | if ask { MB_YESNO } else { 0 };
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), kind) == IDYES }
}

/// The GTK form of the box above. Without a display GTK does not initialise,
/// and the failure is left to the log alone.
#[cfg(target_os = "linux")]
fn startup_error_box(text: &str, ask: bool) -> bool {
    use gtk::prelude::*;
    if gtk::init().is_err() {
        return false;
    }
    let buttons = if ask {
        gtk::ButtonsType::YesNo
    } else {
        gtk::ButtonsType::Close
    };
    let dialog = gtk::MessageDialog::new(
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        buttons,
        text,
    );
    dialog.set_title("RedLnx");
    let answer = dialog.run();
    dialog.close();
    answer == gtk::ResponseType::Yes
}

/// WebKitGTK's DMA-BUF renderer leaves the transparent main window blank or
/// failing on Wayland with an NVIDIA driver without explicit sync, which
/// branch 555 brought; from there on it is the other renderer that leaves the
/// window invisible. Set for the older drivers alone, and never over the
/// user's own value. Returns what the log says of the choice.
#[cfg(target_os = "linux")]
fn disable_webkit_dmabuf_on_nvidia_wayland() -> Option<String> {
    const EXPLICIT_SYNC_BRANCH: u32 = 555;
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("GDK_BACKEND").is_none_or(|backend| backend != "x11");
    let version = std::path::Path::new("/proc/driver/nvidia/version");
    if !wayland || !version.exists() {
        return None;
    }
    if let Some(value) = std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER") {
        return Some(format!(
            "WEBKIT_DISABLE_DMABUF_RENDERER={} kept from the environment",
            value.to_string_lossy()
        ));
    }
    let text = match std::fs::read_to_string(version) {
        Ok(text) => text,
        Err(error) => {
            return Some(format!(
                "version unreadable ({error}): WEBKIT_DISABLE_DMABUF_RENDERER not set"
            ));
        }
    };
    // "... Kernel Module  535.183.01  <date>", or for the open module
    // "... Open Kernel Module for x86_64  570.86.16  Release Build ...".
    let line = text.lines().next().unwrap_or_default();
    let branch = line
        .split_whitespace()
        .filter(|token| token.contains('.'))
        .find_map(redlnx_common::hardware_offer::nvidia_driver_branch);
    match branch {
        Some(branch) if branch < EXPLICIT_SYNC_BRANCH => {
            // SAFETY: called from `main` before any other thread exists.
            unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
            Some(format!("branch {branch}: WEBKIT_DISABLE_DMABUF_RENDERER=1"))
        }
        Some(branch) => Some(format!(
            "branch {branch}: WEBKIT_DISABLE_DMABUF_RENDERER not set"
        )),
        // Every older branch prints one of the two lines above: an unknown one
        // is a newer driver.
        None => Some(format!(
            "no version in '{line}': WEBKIT_DISABLE_DMABUF_RENDERER not set"
        )),
    }
}

/// The arguments of this run without `--data-root <dir>`, for the headless
/// modes that read their own positional arguments.
pub(crate) fn arguments_without_data_root() -> Vec<String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(index) = args.iter().position(|arg| arg == "--data-root") {
        args.drain(index..(index + 2).min(args.len()));
    }
    args
}

/// `--data-root <dir>`: every store of this run (catalog, settings, caches,
/// runtime, models) under that directory instead of the user's. An argument,
/// so no shell or machine setting can move the stores; helper processes keep
/// the platform locations.
fn isolate_stores_from_arguments() -> Result<(), String> {
    let mut args = std::env::args();
    if !args.any(|arg| arg == "--data-root") {
        return Ok(());
    }
    let root = args.next().ok_or("--data-root needs a directory")?;
    redlnx_ml::set_isolated_storage_root(std::path::PathBuf::from(root))
}

fn main() -> std::process::ExitCode {
    if !is_helper_process() {
        drop_inherited_overrides();
        #[cfg(target_os = "linux")]
        redlnx_catalog::lifecycle::take_over_server();
    }
    #[cfg(target_os = "linux")]
    let webkit_dmabuf = (!is_helper_process())
        .then(disable_webkit_dmabuf_on_nvidia_wayland)
        .flatten();
    if let Err(error) = isolate_stores_from_arguments() {
        eprintln!("{error}");
        return std::process::ExitCode::from(2);
    }
    #[cfg(feature = "gpu")]
    if std::env::args().nth(1).as_deref() == Some(runtime_setup::GPU_PROBE_ARG) {
        return runtime_setup::run_gpu_probe_child(std::env::args().nth(2));
    }
    // A model waiting for its part first lets idle cached models go, the least
    // recently used one per ask. The device part counts Run peaks, not the
    // sessions that stay, so dropping one frees no MiB of it: a device waiter
    // drops one only when this process's device usage plus its need passes
    // the user's share of the budget the driver grants (past it the OS pages).
    {
        use redlnx_common::resource_budget::{Part, device_pressed, ram, vram};
        // A need of zero is the rest release asking caches only: it lets the
        // models go by family itself.
        fn reclaim_host(need: u64) {
            if need > 0 && redlnx_ml::release_least_recent_idle_model() {
                redlnx_common::trace_event!("memory_waiter", "need_mib={}", need >> 20);
            }
        }
        fn reclaim_device(need: u64) {
            if device_pressed(need).unwrap_or(true) && redlnx_ml::release_least_recent_idle_model()
            {
                redlnx_common::trace_event!("memory_waiter", "need_mib={}", need >> 20);
            }
        }
        #[cfg(feature = "gpu")]
        redlnx_common::resource_budget::register_device_usage(
            redlnx_render::gpu::context::device_memory_usage,
        );
        #[cfg(feature = "gpu")]
        redlnx_ml::register_render_adapter(|| {
            redlnx_render::gpu::probe::adapter_snapshot_warm()
                .map(|adapter| (adapter.vendor, adapter.device))
        });
        for pool in [ram(Part::Onnx), ram(Part::Masks)] {
            pool.register_reclaimer(reclaim_host);
        }
        // The render's device caches the screen does not show go before a
        // model: the next render that wants them rebuilds them, where a
        // released model reloads whole.
        vram(Part::Onnx).register_reclaimer(
            redlnx_app_commands_develop::tauri_commands::render_session::reclaim_device_caches,
        );
        vram(Part::Onnx).register_reclaimer(reclaim_device);
    }
    if std::env::args().nth(1).as_deref() == Some("--enhancer-worker") {
        return redlnx_app::plugins::worker::run();
    }
    // Owns the rayon global pool before anything else can build it, so every
    // worker starts with FTZ/DAZ set.
    redlnx_render::fp_mode::install();
    if std::env::args().nth(1).as_deref() == Some("--nr-ncnn-probe") {
        return match redlnx_render::ncnn::probe_json() {
            Ok(json) => {
                println!("{json}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if std::env::args().nth(1).as_deref() == Some(redlnx_app::winml_plugin::ARG) {
        return redlnx_app::winml_plugin::run_child(std::env::args().nth(2));
    }
    if std::env::args().nth(1).as_deref() == Some(redlnx_app::engine_compile::MIGRAPHX_COMPILE_ARG)
    {
        return redlnx_app::engine_compile::run_migraphx_compile_child(std::env::args().nth(2));
    }
    if std::env::args().nth(1).as_deref() == Some("--nr-worker") {
        return redlnx_ml::spawn_onnx_inference_thread("nr-worker-main", || {
            redlnx_render::nr_worker::run(std::env::args().skip(2))
        })
        .and_then(|thread| {
            thread
                .join()
                .map_err(|_| std::io::Error::other("nr-worker thread panicked"))
        })
        .unwrap_or(std::process::ExitCode::FAILURE);
    }
    #[cfg(all(feature = "gpu", not(target_os = "macos")))]
    redlnx_render::gpu::context::set_open_gate(runtime_setup::gpu_opens_safely);
    if let Some(exit_code) = headless_style_pack_export() {
        return exit_code;
    }
    if let Some(exit_code) = smoke_test::run_if_requested() {
        return exit_code;
    }

    let app_data_dir = crate::state::default_app_data_dir();
    let app_config_dir = crate::state::default_app_config_dir();
    // SAFETY: `std::env::set_var` is `unsafe` from edition 2024 onward —
    // mutating the env mid-program can race with reads on other threads.
    // We're still in `main` before any worker threads or Tauri runtime
    // spawn, so no other code can be observing the environment yet.
    unsafe {
        std::env::set_var("REDLNX_APP_DATA_DIR", &app_data_dir);
        if let Some(scene_model_path) = resolve_scene_classifier_model_path() {
            std::env::set_var("REDLNX_SCENE_MODEL_PATH", &scene_model_path);
        }
    }

    redlnx_engine::auto_white_archive::set_dir(app_data_dir.join("dataset_cache"));
    redlnx_app::stored_faces::serve_from_catalog();

    match init_file_logging(crate::state::default_log_file_path()) {
        Ok(path) => log_info(format!("file logging initialized at {}", path.display())),
        Err(error) => {
            eprintln!("failed to initialize file logging: {error}");
        }
    }
    install_panic_logging_hook();

    log_info("starting RedLnx desktop client");
    log_info(format!(
        "startup context version={} build_label={} git_sha={} branch={} build_ts={} pid={} os={} arch={} exe='{}' cwd='{}'",
        env!("REDLNX_APP_VERSION"),
        env!("REDLNX_BUILD_VERSION_LABEL"),
        env!("REDLNX_BUILD_GIT_SHA"),
        env!("REDLNX_BUILD_GIT_BRANCH"),
        env!("REDLNX_BUILD_TIMESTAMP"),
        std::process::id(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "unknown".to_string()),
        std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "unknown".to_string()),
    ));
    log_info(format!(
        "storage paths data='{}' config='{}' log='{}' style_library='{}' runtime_settings='{}'",
        app_data_dir.display(),
        app_config_dir.display(),
        crate::state::default_log_file_path().display(),
        crate::state::default_style_library_path().display(),
        crate::state::default_runtime_settings_path().display(),
    ));
    #[cfg(target_os = "linux")]
    if let Some(choice) = webkit_dmabuf {
        log_info(format!("NVIDIA driver on Wayland: {choice}"));
    }
    // The launcher is a webview itself: without WebView2 nothing would show.
    #[cfg(windows)]
    if let Err(error) = tauri::webview_version() {
        log_error(format!("WebView2 runtime unavailable: {error}"));
        if startup_error_box(
            "RedLnx needs the Microsoft Edge WebView2 Runtime, which is missing on this PC.\n\n\
             Install it from Microsoft, then start RedLnx again. Download it now?",
            true,
        ) && let Err(error) = open::that(WEBVIEW2_DOWNLOAD_URL)
        {
            log_error(format!("failed to open the WebView2 download: {error}"));
        }
        return std::process::ExitCode::FAILURE;
    }
    runtime_setup::configure_onnxruntime_runtime();
    log_build_identity();
    log_catalog();
    #[cfg(target_os = "linux")]
    resource_telemetry::spawn();

    // GPU preview opt-in (feature `gpu`): context initialization and spatial
    // pipeline compilation stay off the window path. A failed warmup must not
    // prevent startup; preview keeps its existing CPU fallback.
    #[cfg(feature = "gpu")]
    std::thread::spawn(|| {
        // The context outcome is the second half of the identity line above,
        // and it can only be known here: init is off-thread by design.
        let state = match redlnx_render::gpu::context::try_init() {
            Some(_) => "ok",
            None => "cpu-fallback",
        };
        log_info(format!("build identity: gpu context: {state}"));
        let started = std::time::Instant::now();
        let warmup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            redlnx_render::gpu::spatial::warm_pipelines()
        }));
        let warmup_ms = started.elapsed().as_millis();
        match warmup {
            Ok(true) => redlnx_common::trace_event!("gpu_warmup", "warmup_ms={}", warmup_ms),
            Ok(false) => tracing::warn!(
                target: "redlnx_render::gpu",
                warmup_ms,
                "gpu spatial pipeline warmup skipped: no device"
            ),
            Err(_) => tracing::error!(
                target: "redlnx_render::gpu",
                warmup_ms,
                "gpu spatial pipeline warmup failed; continuing with CPU fallback"
            ),
        }
        log_info(redlnx_render::gpu::probe::adapter_limits_report(
            "app setup",
        ));
    });

    log_info(debug_resource_resolution_report());

    // No readiness here: no provider is registered yet, so every `*_ready`
    // would read false. The warm-up's "runtime probe" line reports it later.
    log_info(format!(
        "onnx runtime chain (pre-state) requested_device={} preferred_provider={} fallback_chain={:?}",
        redlnx_ml::requested_device(),
        redlnx_ml::preferred_provider_hint(),
        redlnx_ml::provider_fallback_chain(),
    ));
    for note in redlnx_ml::runtime_notes() {
        log_info(format!("onnx runtime note: {}", note));
    }

    let app_state = AppState::default();
    log_info(format!(
        "onnx runtime chain (post-state) requested_device={} preferred_provider={} fallback_chain={:?}",
        redlnx_ml::requested_device(),
        redlnx_ml::preferred_provider_hint(),
        redlnx_ml::provider_fallback_chain(),
    ));

    let develop_handler = redlnx_app_commands_develop::handler();
    let catalog_handler = redlnx_app_commands_catalog::handler();
    let workflow_handler = redlnx_app_commands_workflow::handler();
    let app_handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
        select_gpx_files,
        appearance::import_appearance_asset,
        appearance::remove_appearance_asset,
        appearance::export_appearance_theme,
        get_system_info,
        open_path,
        select_folder,
        select_folders,
        select_save_file,
        select_photo_files,
        select_cover_image_file,
        select_catalog_file,
        select_photo_sources,
        crate::display_cm::display_cm_status,
        get_build_info,
        app_icon::apply_app_icon,
        open_print_sheet,
        hold_window_close,
        print_open_native_dialog,
        print_session_pages,
        print_trigger_window,
        print_close_session,
        external_editor::installed_external_editors,
        external_editor::choose_external_editor,
        external_editor::check_external_editor,
        external_editor::open_in_external_editor,
        second_window::toggle_second_window,
        second_window::second_window_frame,
    ];

    let app = tauri::Builder::default()
        .manage(app_state)
        // First plugin, per its contract. One process = one owner of the
        // postgres data dir, which is what lets
        // `lifecycle::reclaim_orphaned_cluster` call a survivor orphaned.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            focus_existing_instance(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            crate::tauri_commands::library_failure::install(app.handle().clone());
            crate::app_icon::apply_saved(app.handle());
            crate::tauri_commands::develop_preview::install(app.handle().clone());
            // The display-CM transform follows the preview window's monitor, so
            // resolve it per render from this handle (moving the window between
            // displays must not keep the first monitor's profile).
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main")
                && let Ok(hwnd) = window.hwnd()
            {
                crate::display_cm::set_window_handle(hwnd.0 as isize);
            }
            #[cfg(target_os = "linux")]
            if let Some(window) = app.get_webview_window("main") {
                crate::display_cm::track_window(window);
            }
            #[cfg(feature = "gpu")]
            if let Some(window) = app.get_webview_window("main") {
                app.state::<AppState>()
                    .native_preview
                    .attach_main_window(window.clone());
                #[cfg(target_os = "linux")]
                crate::linux_wayland_preview_host::install(app.handle().clone(), window);
            }
            app.asset_protocol_scope()
                .allow_directory(redlnx_app::catalog_dir::covers_dir(), true)
                .map_err(|error| format!("failed to allow cover asset directory: {error}"))?;
            // The user's logo and font files (Settings > Appearance).
            app.asset_protocol_scope()
                .allow_directory(crate::appearance::appearance_dir(), true)
                .map_err(|error| format!("failed to allow appearance asset directory: {error}"))?;
            // Style and plan samples the webview loads by path; outside the
            // scope the asset protocol refuses them and the <img> stays blank.
            app.asset_protocol_scope()
                .allow_directory(std::env::temp_dir().join("redlnx"), true)
                .map_err(|error| format!("failed to allow sample asset directory: {error}"))?;
            // Idle scheduler: starts policy-enabled housekeeping stages when
            // the app goes idle (shown by the footer badge).
            crate::tauri_commands::governor::spawn_idle_scheduler(app.handle().clone());
            redlnx_app_commands_develop::idle_memory::spawn(app.handle().clone());
            crate::media_watcher::spawn_media_watcher(app.handle().clone());
            // No-ghost-window guard (launcher flow): if the warmup never
            // completes, the main window shows anyway. No-op without a
            // launcher window in the config.
            crate::tauri_commands::warmup::arm_warmup_watchdog(app.handle().clone());
            #[cfg(unix)]
            crate::shutdown::exit_on_signals(app.handle());
            Ok(())
        })
        .invoke_handler(move |invoke| {
            let command = invoke.message.command();
            if redlnx_app_commands_develop::owns_command(command) {
                develop_handler(invoke)
            } else if redlnx_app_commands_catalog::owns_command(command) {
                catalog_handler(invoke)
            } else if redlnx_app_commands_workflow::owns_command(command) {
                workflow_handler(invoke)
            } else {
                app_handler(invoke)
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| {
            if let Some(path) = current_log_path() {
                log_error(format!(
                    "tauri application failed: {} (log file: {})",
                    error,
                    path.display()
                ));
            } else {
                log_error(format!("tauri application failed: {}", error));
            }
            #[cfg(windows)]
            startup_error_box(
                &format!(
                    "RedLnx could not open its window: {error}\n\n\
                     A damaged Microsoft Edge WebView2 Runtime is repaired by installing it \
                     again from {WEBVIEW2_DOWNLOAD_URL}\n\nLog: {}",
                    current_log_path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                ),
                false,
            );
            #[cfg(target_os = "linux")]
            startup_error_box(
                &format!(
                    "RedLnx could not open its window: {error}\n\nLog: {}",
                    current_log_path()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                ),
                false,
            );
            panic!("error while running tauri application: {}", error);
        });

    // Await native render/collateral work before silencing ORT teardown logs.
    // Dawn's device-lost callback must not reach destroyed tracing thread locals.
    app.run(move |app_handle, event| {
        if crate::second_window::on_run_event(app_handle, &event) {
            return;
        }
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } = &event
            && label == PRINT_WINDOW_LABEL
        {
            redlnx_app::print_sheet::cleanup_print_session();
        }
        // A close-requested listener blocks the close; a frontend path that
        // never closes would hang the process. Past the grace period the
        // window is destroyed here, which also lets the exit hook run.
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { .. },
            ..
        } = &event
            && label != PRINT_WINDOW_LABEL
        {
            log_info(format!("window '{label}' close requested"));
            #[cfg(feature = "gpu")]
            if label == "main" {
                app_handle.state::<AppState>().native_preview.close();
            }
            crate::tauri_commands::library_import::cancel_import_scans();
            CLOSE_HELD.store(false, Ordering::SeqCst);
            let handle = app_handle.clone();
            let label = label.clone();
            std::thread::spawn(move || {
                std::thread::sleep(CLOSE_GRACE);
                if let Some(window) = handle.get_webview_window(&label)
                    && !CLOSE_HELD.load(Ordering::SeqCst)
                {
                    log_error(format!(
                        "window '{label}' still open {} s after the close request; destroying it",
                        CLOSE_GRACE.as_secs()
                    ));
                    let _ = window.destroy();
                }
            });
        }
        #[cfg(feature = "gpu")]
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::Destroyed,
            ..
        } = &event
            && label == "main"
        {
            app_handle
                .state::<AppState>()
                .native_preview
                .detach_main_window();
        }
        if let tauri::RunEvent::ExitRequested { api, code, .. } = &event {
            crate::shutdown::request(app_handle, api, *code);
        }
        if matches!(event, tauri::RunEvent::Exit) {
            crate::second_window::mark_shutting_down();
            redlnx_app::print_sheet::cleanup_print_session();
            redlnx_ml::begin_ort_shutdown();
            // macOS Quit (Cmd+Q) and a Windows session end reach Exit without
            // ExitRequested, and the process ends when this returns: the
            // catalog server stops here. After the drain above, a no-op.
            crate::tauri_commands::library::shutdown_library();
        }
    });
    std::process::ExitCode::SUCCESS
}
