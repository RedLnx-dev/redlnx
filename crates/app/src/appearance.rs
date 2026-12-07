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

//! The user's own appearance files from Settings > Appearance: a logo for the top
//! bar and fonts for the interface. Each picked file is copied into
//! `<app data>/appearance/<kind>/`, which the asset protocol serves; a kind
//! keeps one file, so a new pick replaces the old one.

use std::path::{Path, PathBuf};
use tauri_plugin_dialog::DialogExt;

/// A logo or a font has no reason to be bigger; larger files are refused.
const MAX_ASSET_BYTES: u64 = 16 * 1024 * 1024;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceAsset {
    pub path: String,
    pub name: String,
}

pub fn appearance_dir() -> PathBuf {
    crate::state::default_app_data_dir().join("appearance")
}

fn kind_filter(kind: &str) -> Result<(&'static str, &'static [&'static str]), String> {
    match kind {
        // SVG is shown through <img>, which never runs its scripts.
        "logo" => Ok(("Logo", &["svg", "png", "webp"])),
        "font-ui" | "font-mono" => Ok(("Font", &["ttf", "otf", "woff2"])),
        _ => Err(format!("unknown appearance file kind: {kind}")),
    }
}

#[tauri::command]
pub async fn import_appearance_asset(
    app: tauri::AppHandle,
    kind: String,
) -> Result<Option<AppearanceAsset>, String> {
    let (label, extensions) = kind_filter(&kind)?;
    let Some(picked) = app
        .dialog()
        .file()
        .add_filter(label, extensions)
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let source = picked.into_path().map_err(|error| error.to_string())?;
    copy_asset(&source, &kind, extensions).map(Some)
}

fn copy_asset(source: &Path, kind: &str, extensions: &[&str]) -> Result<AppearanceAsset, String> {
    // The dialog filter is a hint on some platforms, so the extension is checked here.
    let extension = source
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !extensions.contains(&extension.as_str()) {
        return Err(format!("unsupported {kind} file: .{extension}"));
    }
    let size = std::fs::metadata(source)
        .map_err(|error| error.to_string())?
        .len();
    if size > MAX_ASSET_BYTES {
        return Err(format!("the {kind} file is larger than 16 MB"));
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("the file name is not valid UTF-8")?
        .to_string();
    let dir = appearance_dir().join(kind);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let target = dir.join(&name);
    std::fs::copy(source, &target).map_err(|error| error.to_string())?;
    Ok(AppearanceAsset {
        path: target.to_string_lossy().into_owned(),
        name,
    })
}

#[tauri::command]
pub async fn remove_appearance_asset(kind: String) -> Result<(), String> {
    kind_filter(&kind)?;
    let dir = appearance_dir().join(&kind);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Saves the personal theme where the user picks; `json` is the payload the
/// frontend builds, checked to be JSON before it is written.
#[tauri::command]
pub async fn export_appearance_theme(app: tauri::AppHandle, json: String) -> Result<bool, String> {
    serde_json::from_str::<serde_json::Value>(&json).map_err(|error| error.to_string())?;
    let Some(picked) = app
        .dialog()
        .file()
        .add_filter("RedLnx theme", &["json"])
        .set_file_name("redlnx-theme.json")
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = picked.into_path().map_err(|error| error.to_string())?;
    std::fs::write(path, json).map_err(|error| error.to_string())?;
    Ok(true)
}
