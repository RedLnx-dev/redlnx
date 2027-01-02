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

//! The outside editor a photo is handed to: the program picked in Settings, and
//! the launch. What it opens is the copy `render_for_editor` writes.

use std::path::{Path, PathBuf};

use tauri::State;

use crate::state::AppState;

fn validate(editor: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let valid = editor.is_file()
        && editor
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
    #[cfg(target_os = "macos")]
    let valid = editor.is_dir()
        && editor
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"));
    #[cfg(target_os = "linux")]
    let valid = {
        use std::os::unix::fs::PermissionsExt;
        if editor.extension().is_some_and(|ext| ext == "desktop") {
            gtk::gio::DesktopAppInfo::from_filename(editor).is_some()
        } else {
            editor
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        }
    };
    if editor.is_absolute() && valid {
        Ok(())
    } else {
        Err(format!("editor unavailable: {}", editor.display()))
    }
}

/// Where Windows says a program is, whichever disk it was installed on: the
/// command it opens a file with, else its entry among the launchable ones.
#[cfg(windows)]
fn registered(exe: &str) -> Option<PathBuf> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    let value = |root: HKEY, key: String| {
        let mut text = [0u16; 1024];
        let mut bytes = size_of_val(&text) as u32;
        // SAFETY: the buffer outlives the call, which writes at most `bytes`.
        let status = unsafe {
            RegGetValueW(
                root,
                &HSTRING::from(key),
                PCWSTR::null(),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        };
        status.is_ok().then(|| {
            let end = text.iter().position(|unit| *unit == 0).unwrap_or(0);
            String::from_utf16_lossy(&text[..end])
        })
    };
    let launchable = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    let command = value(
        HKEY_CLASSES_ROOT,
        format!(r"Applications\{exe}\shell\open\command"),
    )
    .or_else(|| value(HKEY_LOCAL_MACHINE, launchable.clone()))
    .or_else(|| value(HKEY_CURRENT_USER, launchable))?;
    // `"C:\...\app.exe" "%1"`, quoted or not.
    let end = command.to_ascii_lowercase().find(".exe")? + 4;
    Some(PathBuf::from(command[..end].trim_start_matches(['"', ' '])))
}

fn installed() -> Vec<String> {
    let mut paths = Vec::<PathBuf>::new();
    let entries = |dir: PathBuf| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    #[cfg(windows)]
    paths.extend(
        [
            "Photoshop.exe",
            "Affinity.exe",
            "Photo.exe",
            "CaptureOne.exe",
            "gimp-3.0.exe",
            "gimp-2.10.exe",
            "krita.exe",
            "darktable.exe",
            "rawtherapee.exe",
            "DxO.PhotoLab.exe",
            "PaintShopPro.exe",
            "Topaz Photo AI.exe",
        ]
        .into_iter()
        .filter_map(registered),
    );
    #[cfg(windows)]
    for root in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
    {
        for relative in [
            "Affinity/Photo 2/Photo.exe",
            "Affinity/Photo/Photo.exe",
            "Krita (x64)/bin/krita.exe",
            "darktable/bin/darktable.exe",
            "GIMP 3/bin/gimp-3.0.exe",
            "GIMP 2/bin/gimp-2.10.exe",
            "RawTherapee/rawtherapee.exe",
        ] {
            paths.push(root.join(relative));
        }
        for (dir, prefix, exe) in [
            ("Adobe", "Adobe Photoshop", "Photoshop.exe"),
            ("Capture One", "Capture One", "CaptureOne.exe"),
            ("", "RawTherapee", "rawtherapee.exe"),
        ] {
            for path in entries(root.join(dir)) {
                if path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with(prefix))
                {
                    paths.push(path.join(exe));
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    for root in std::iter::once(PathBuf::from("/Applications"))
        .chain(std::env::home_dir().map(|home| home.join("Applications")))
    {
        for path in entries(root) {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if name.starts_with("adobe photoshop") && !name.ends_with(".app") {
                paths.extend(entries(path).filter(|child| {
                    child
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("Adobe Photoshop"))
                }));
            } else if [
                "adobe photoshop",
                "affinity",
                "gimp",
                "krita",
                "capture one",
                "darktable",
                "rawtherapee",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix))
            {
                paths.push(path);
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut roots = vec![
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            PathBuf::from("/var/lib/snapd/desktop/applications"),
        ];
        if let Some(home) = std::env::home_dir() {
            roots.push(home.join(".local/share/applications"));
            roots.push(home.join(".local/share/flatpak/exports/share/applications"));
        }
        for path in roots.into_iter().flat_map(entries) {
            if path.extension().is_none_or(|ext| ext != "desktop") {
                continue;
            }
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if [
                "gimp",
                "krita",
                "darktable",
                "rawtherapee",
                "photoflare",
                "digikam",
            ]
            .iter()
            .any(|editor| name.contains(editor))
                && gtk::gio::DesktopAppInfo::from_filename(&path)
                    .is_some_and(|info| !info.is_hidden())
            {
                paths.push(path);
            }
        }
    }
    // One program can come by both ways, in another case or with other slashes.
    #[cfg(windows)]
    for path in &mut paths {
        *path = path.components().collect();
    }
    paths.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    paths.dedup_by_key(|path| path.to_string_lossy().to_lowercase());
    paths
        .into_iter()
        .filter(|path| validate(path).is_ok())
        .filter_map(|path| path.into_os_string().into_string().ok())
        .collect()
}

/// The editors found on this machine; none at all in a Flatpak, whose sandbox
/// can start no program outside it.
#[tauri::command]
pub async fn installed_external_editors() -> Result<Option<Vec<String>>, String> {
    if Path::new("/.flatpak-info").exists() {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(installed)
        .await
        .map(Some)
        .map_err(|error| error.to_string())
}

/// Only a native file choice or an entry found locally can set the executable.
#[tauri::command]
pub async fn choose_external_editor(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    candidate: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;

    let editor = if let Some(candidate) = candidate {
        let installed = installed_external_editors().await?.unwrap_or_default();
        if !installed.contains(&candidate) {
            return Err(format!("editor unavailable: {candidate}"));
        }
        candidate
    } else {
        let dialog = app.dialog().file();
        #[cfg(windows)]
        let dialog = dialog.add_filter("Applications", &["exe"]);
        #[cfg(target_os = "macos")]
        let dialog = dialog
            .set_directory("/Applications")
            .add_filter("Applications", &["app"]);
        #[cfg(target_os = "linux")]
        let dialog = dialog.set_directory("/usr/bin");
        let Some(picked) = dialog.blocking_pick_file() else {
            return Ok(None);
        };
        picked
            .into_path()
            .map_err(|error| error.to_string())?
            .into_os_string()
            .into_string()
            .map_err(|_| "invalid editor path")?
    };
    validate(Path::new(&editor))?;
    let mut current = state.runtime_settings.lock().map_err(|e| e.to_string())?;
    let mut settings = current.clone();
    settings.external_editor.clone_from(&editor);
    redlnx_app::app_paths::save_runtime_settings(&state.runtime_settings_path, &settings)?;
    *current = settings;
    Ok(Some(editor))
}

#[tauri::command]
pub fn check_external_editor(state: State<'_, AppState>) -> Result<String, String> {
    let editor = state
        .runtime_settings
        .lock()
        .map_err(|e| e.to_string())?
        .external_editor
        .clone();
    validate(Path::new(&editor))?;
    Ok(editor)
}

#[tauri::command]
pub async fn open_in_external_editor(
    path: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let editor = check_external_editor(state)?;
    let photo = Path::new(&path);
    if !photo.is_absolute()
        || !photo.is_file()
        || photo.is_symlink()
        || !photo
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tiff"))
    {
        return Err(format!("editor TIFF unavailable: {path}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new(&editor)
            // The catalog spells paths with `/`, which Photoshop opens but fails to save to.
            .arg(path.replace('/', "\\"))
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("{editor}: {error}"))
    }
    #[cfg(target_os = "linux")]
    if editor.ends_with(".desktop") {
        use gtk::gio::{self, prelude::AppInfoExt};
        // GIO applies desktop field codes, quoting and sandbox launch arguments.
        return gio::DesktopAppInfo::from_filename(&editor)
            .ok_or_else(|| format!("invalid desktop entry: {editor}"))?
            .launch(
                &[gio::File::for_path(photo)],
                None::<&gio::AppLaunchContext>,
            )
            .map_err(|error| format!("{editor}: {error}"));
    }
    #[cfg(not(windows))]
    open::with_detached(photo, &editor).map_err(|error| format!("{editor}: {error}"))
}
