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

//! The desktop icon picked in Settings > Appearance. The bundle is built with
//! the dark icon; `light` and `red` replace it at runtime on the windows, the
//! macOS Dock and, on Windows, the shortcuts the installer made for this exe.

use crate::logging::log_error;
use crate::state::AppState;
use tauri::Manager;
use tauri::image::Image;

const LIGHT_PNG: &[u8] = include_bytes!("../icons/variants/light.png");
const RED_PNG: &[u8] = include_bytes!("../icons/variants/red.png");

fn variant_png(variant: &str) -> Option<&'static [u8]> {
    match variant {
        "light" => Some(LIGHT_PNG),
        "red" => Some(RED_PNG),
        _ => None,
    }
}

#[tauri::command]
pub fn apply_app_icon(app: tauri::AppHandle, variant: String) -> Result<(), String> {
    apply(&app, &variant)
}

pub fn apply_saved(app: &tauri::AppHandle) {
    let variant = saved_variant(app);
    if let Err(error) = apply(app, &variant) {
        log_error(format!("app icon '{variant}' not applied: {error}"));
    }
}

/// Apply the saved desktop icon to one window right after it is created,
/// without touching shortcuts or the Dock again.
pub fn apply_saved_to_window(app: &tauri::AppHandle, window: &tauri::WebviewWindow) {
    let variant = saved_variant(app);
    match window_icon(app, &variant) {
        Ok(Some(icon)) => {
            if let Err(error) = window.set_icon(icon) {
                log_error(format!(
                    "app icon '{variant}' not applied to window: {error}"
                ));
            }
        }
        Ok(None) => {}
        Err(error) => log_error(format!("app icon '{variant}' not loaded: {error}")),
    }
}

fn saved_variant(app: &tauri::AppHandle) -> String {
    app.state::<AppState>()
        .runtime_settings
        .lock()
        .map(|settings| settings.app_icon.clone())
        .unwrap_or_default()
}

fn window_icon<'a>(app: &'a tauri::AppHandle, variant: &str) -> Result<Option<Image<'a>>, String> {
    match variant_png(variant) {
        Some(bytes) => {
            let rgba = image::load_from_memory(bytes)
                .map_err(|error| error.to_string())?
                .to_rgba8();
            let (width, height) = rgba.dimensions();
            Ok(Some(Image::new_owned(rgba.into_raw(), width, height)))
        }
        None => Ok(app.default_window_icon().cloned()),
    }
}

fn apply(app: &tauri::AppHandle, variant: &str) -> Result<(), String> {
    #[cfg(any(windows, target_os = "macos"))]
    let png = variant_png(variant);
    if let Some(icon) = window_icon(app, variant)? {
        for window in app.webview_windows().into_values() {
            window
                .set_icon(icon.clone())
                .map_err(|error| error.to_string())?;
        }
    }
    #[cfg(target_os = "macos")]
    set_dock_icon(app, png)?;
    #[cfg(windows)]
    {
        // The dark icon is the exe's own; the others ship beside it as .ico.
        let ico = png
            .and_then(|_| app.path().resource_dir().ok())
            .map(|dir| dir.join("icons").join(format!("{variant}.ico")))
            .filter(|path| path.is_file());
        if png.is_none() || ico.is_some() {
            std::thread::spawn(move || {
                if let Err(error) = shortcuts::retarget(ico) {
                    log_error(format!("app icon shortcuts not updated: {error}"));
                }
            });
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn set_dock_icon(app: &tauri::AppHandle, png: Option<&'static [u8]>) -> Result<(), String> {
    app.run_on_main_thread(move || {
        use objc2::{AllocAnyThread, MainThreadMarker};
        use objc2_app_kit::{NSApplication, NSImage};
        use objc2_foundation::NSData;

        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let image = png
            .and_then(|bytes| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes)));
        // A nil image restores the bundle's icon.
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
    })
    .map_err(|error| error.to_string())
}

#[cfg(windows)]
mod shortcuts {
    use std::path::{Path, PathBuf};
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READWRITE,
    };
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED,
        SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderPath, ShellLink,
    };
    use windows::core::{GUID, HSTRING, Interface, PCWSTR};

    /// Points every shortcut that launches this exe at `ico`, or back at the
    /// exe's own icon when `ico` is `None`. Shortcuts to other programs, and
    /// those of a dev build, never match the running exe and stay untouched.
    pub fn retarget(ico: Option<PathBuf>) -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let icon = ico.unwrap_or_else(|| exe.clone());
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|error| error.to_string())?;
        let mut changed = false;
        for link in candidates() {
            match retarget_one(&link, &exe, &icon) {
                Ok(updated) => changed |= updated,
                Err(error) => crate::logging::log_error(format!(
                    "shortcut {} not updated: {error}",
                    link.display()
                )),
            }
        }
        if changed {
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        }
        unsafe { CoUninitialize() };
        Ok(())
    }

    fn retarget_one(link: &Path, exe: &Path, icon: &Path) -> windows::core::Result<bool> {
        unsafe {
            let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = shell_link.cast()?;
            file.Load(&HSTRING::from(link.as_os_str()), STGM_READWRITE)?;
            let mut buffer = [0u16; 1024];
            shell_link.GetPath(&mut buffer, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0)?;
            if !same_path(&wide(&buffer), exe) {
                return Ok(false);
            }
            let mut index = 0;
            shell_link.GetIconLocation(&mut buffer, &mut index)?;
            let current = wide(&buffer);
            // An empty location already shows the exe's icon.
            if (index == 0 && same_path(&current, icon)) || (current.is_empty() && icon == exe) {
                return Ok(false);
            }
            shell_link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
            file.Save(PCWSTR::null(), true)?;
            Ok(true)
        }
    }

    fn wide(buffer: &[u16]) -> String {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    }

    fn same_path(text: &str, path: &Path) -> bool {
        text.eq_ignore_ascii_case(&path.to_string_lossy())
    }

    /// The per-user places the currentUser installer and the taskbar pin put
    /// a shortcut: Desktop, Start menu (and one folder level), pinned taskbar.
    fn candidates() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = known_folder(&FOLDERID_Desktop).into_iter().collect();
        if let Some(programs) = known_folder(&FOLDERID_Programs) {
            if let Ok(entries) = std::fs::read_dir(&programs) {
                dirs.extend(
                    entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| path.is_dir()),
                );
            }
            dirs.push(programs);
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(
                PathBuf::from(appdata)
                    .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"),
            );
        }
        dirs.iter()
            .filter_map(|dir| std::fs::read_dir(dir).ok())
            .flat_map(|entries| entries.flatten().map(|entry| entry.path()))
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            })
            .collect()
    }

    fn known_folder(id: &GUID) -> Option<PathBuf> {
        unsafe {
            let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let path = raw.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(raw.0 as *const _));
            path
        }
    }
}
