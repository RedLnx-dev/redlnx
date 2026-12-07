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

//! App storage path helpers + runtime-settings persistence.
//!
//! Shared by the desktop app and the headless bins, so both use one storage
//! layout.

use crate::types::RuntimeSettings;
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub fn default_app_data_dir() -> PathBuf {
    data_storage_root()
}

pub fn default_app_config_dir() -> PathBuf {
    config_storage_root()
}

/// The user's styles belong to the catalog (`catalog_dir`).
pub fn default_style_library_path() -> PathBuf {
    crate::catalog_dir::style_library_path()
}

pub fn default_log_file_path() -> PathBuf {
    data_storage_root().join("logs").join("client.log")
}

pub fn default_runtime_settings_path() -> PathBuf {
    redlnx_ml::default_runtime_settings_path()
}

pub fn default_runtime_assets_dir() -> PathBuf {
    data_storage_root().join("runtime")
}

pub fn default_benchmark_manifests_dir() -> PathBuf {
    data_storage_root().join("benchmarks")
}

/// Owned by `redlnx_ml`, as the config root: the headless binaries resolve the
/// same stores, and a second definition of a directory means one side reads a
/// file the other never writes.
fn data_storage_root() -> PathBuf {
    redlnx_ml::default_app_data_dir()
}

fn config_storage_root() -> PathBuf {
    redlnx_ml::default_app_config_dir()
}

/// A settings file of this machine in app data, read once and kept in memory;
/// a write replaces it atomically. A missing or unreadable file reads as the
/// default; one that does not parse is set aside first
/// ([`set_aside_unreadable`]). `label` names it in a write error.
pub struct JsonConfig<T> {
    file_name: &'static str,
    label: &'static str,
    cell: OnceLock<Mutex<T>>,
}

impl<T: Clone + Default + Serialize + DeserializeOwned> JsonConfig<T> {
    pub const fn new(file_name: &'static str, label: &'static str) -> Self {
        Self {
            file_name,
            label,
            cell: OnceLock::new(),
        }
    }

    fn path(&self) -> PathBuf {
        data_storage_root().join(self.file_name)
    }

    fn cell(&self) -> &Mutex<T> {
        self.cell.get_or_init(|| {
            let path = self.path();
            let loaded = match std::fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                    // Set aside, so the next persist does not replace it.
                    if let Err(error) = set_aside_unreadable(&path, &error.to_string()) {
                        crate::logging::log_error(error);
                    }
                    T::default()
                }),
                Err(_) => T::default(),
            };
            Mutex::new(loaded)
        })
    }

    pub fn snapshot(&self) -> T {
        self.cell()
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn persist(&self, config: &T) -> Result<(), String> {
        let json = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
        let path = self.path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        redlnx_common::canonical_io::atomic_write_canonical(&path, json.as_bytes())
            .map_err(|error| format!("write {}: {error}", self.label))?;
        if let Ok(mut guard) = self.cell().lock() {
            *guard = config.clone();
        }
        Ok(())
    }
}

/// Resolve a profile's `model_path` against the library directory.
///
/// `None` for an empty path — the state of every profile the trainer writes,
/// since no `.onnx` is produced per profile. Joining an empty path would yield
/// the library directory, which exists and is not a model: callers derive
/// `model_exists` and the delete-on-remove step from this, so the empty case
/// must not resolve to a directory.
pub fn resolve_style_model_path(model_path: &Path, style_library_path: &Path) -> Option<PathBuf> {
    if model_path.as_os_str().is_empty() {
        return None;
    }

    if model_path.is_absolute() {
        return Some(model_path.to_path_buf());
    }

    if let Some(base_dir) = style_library_path.parent() {
        return Some(base_dir.join(model_path));
    }

    Some(model_path.to_path_buf())
}

/// Where the style library keeps a style's cover, relative to its folder (the
/// catalog root): a file inside the catalog is named relative to it in every
/// JSON, so a moved catalog keeps its covers.
pub fn style_cover_relative(style_id: uuid::Uuid) -> PathBuf {
    Path::new("covers").join(format!("{style_id}.jpg"))
}

/// A cover the style library names: a relative one under the library's
/// folder, an absolute one (written before covers were relative) as it is.
pub fn resolve_style_cover_path(cover: &Path, style_library_path: &Path) -> PathBuf {
    resolve_style_model_path(cover, style_library_path).unwrap_or_else(|| cover.to_path_buf())
}

pub fn save_runtime_settings(path: &Path, settings: &RuntimeSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create settings directory: {}", e))?;
    }

    let payload = serde_json::to_vec_pretty(settings)
        .map_err(|e| format!("Failed to serialize runtime settings: {}", e))?;
    redlnx_common::canonical_io::atomic_write_canonical(path, &payload)
        .map_err(|e| format!("Failed to save runtime settings: {}", e))
}

/// The saved settings, or the first-run ones when none are saved. A file that
/// does not parse is set aside ([`set_aside_unreadable`]) before the defaults
/// apply, so the next save cannot replace it.
pub fn load_runtime_settings(path: &Path) -> RuntimeSettings {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                crate::logging::log_error(format!("read {}: {error}", path.display()));
            }
            return first_run_settings(path);
        }
    };
    match serde_json::from_slice::<RuntimeSettings>(&bytes) {
        Ok(settings) => settings.normalized(),
        Err(error) => {
            if let Err(set_aside) = set_aside_unreadable(path, &error.to_string()) {
                crate::logging::log_error(set_aside);
            }
            first_run_settings(path)
        }
    }
}

/// Moves a user file that could not be read as its format into a sibling
/// named `<stem>.unreadable-<UTC time>.<ext>`, so nothing written in its place
/// replaces it, and logs both paths. Returns where it went.
pub fn set_aside_unreadable(path: &Path, error: &str) -> Result<PathBuf, String> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    let name = match path.extension() {
        Some(extension) => format!("{stem}.unreadable-{stamp}.{}", extension.to_string_lossy()),
        None => format!("{stem}.unreadable-{stamp}"),
    };
    let aside = path.with_file_name(name);
    std::fs::rename(path, &aside).map_err(|e| {
        format!(
            "{} unreadable ({error}), not set aside: {e}",
            path.display()
        )
    })?;
    crate::logging::log_error(format!(
        "{} unreadable ({error}): kept as {}",
        path.display(),
        aside.display()
    ));
    crate::command_support::security_block::record_unreadable(path, Some(&aside), error);
    Ok(aside)
}

/// No settings yet: the language picked in the Windows installer, which its
/// post-install hook leaves beside the settings file as an NSIS language id;
/// elsewhere the first language of the OS preferences RedLnx has.
fn first_run_settings(path: &Path) -> RuntimeSettings {
    let language = std::fs::read_to_string(path.with_file_name("installer-language"))
        .ok()
        .and_then(|id| match id.trim() {
            "1033" => Some("en"),
            "1040" => Some("it"),
            "1036" => Some("fr"),
            "1031" => Some("de"),
            "2052" => Some("zh-CN"),
            "1046" => Some("pt-BR"),
            "1034" | "3082" => Some("es"),
            "1041" => Some("ja"),
            "1042" => Some("ko"),
            "1043" => Some("nl"),
            "1045" => Some("pl"),
            "1049" => Some("ru"),
            "1028" => Some("zh-TW"),
            "1053" => Some("sv"),
            "1044" => Some("nb"),
            "1054" => Some("th"),
            "1055" => Some("tr"),
            "1057" => Some("id"),
            "1066" => Some("vi"),
            "1058" => Some("uk"),
            "1081" => Some("hi"),
            "1025" => Some("ar"),
            _ => None,
        })
        .or_else(os_language);
    let mut settings = RuntimeSettings::default();
    if let Some(language) = language {
        settings.language = language.to_string();
    }
    settings
}

/// The first of the user's preferred OS languages the UI has, read once.
/// Windows has none here: its installer asks.
fn os_language() -> Option<&'static str> {
    static LANGUAGE: OnceLock<Option<&'static str>> = OnceLock::new();
    *LANGUAGE.get_or_init(|| {
        if cfg!(windows) {
            return None;
        }
        preferred_locales()
            .iter()
            .map(String::as_str)
            .find_map(ui_language)
    })
}

/// macOS keeps the order in `AppleLanguages` (`defaults` prints it one
/// quoted tag per line); Linux in the gettext variables, `LANGUAGE` a
/// colon-separated list ahead of the others.
fn preferred_locales() -> Vec<String> {
    let mut tags = Vec::new();
    if cfg!(target_os = "macos")
        && let Ok(output) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
    {
        tags.extend(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(|line| {
                    line.trim()
                        .trim_end_matches(',')
                        .trim_matches('"')
                        .to_string()
                })
                .filter(|tag| !tag.is_empty() && tag != "(" && tag != ")"),
        );
    }
    for name in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name) {
            tags.extend(value.split(':').map(str::to_string));
        }
    }
    tags
}

/// A locale tag (`de_DE.UTF-8`, `pt-BR`, `zh-Hant-TW`) as a UI language.
fn ui_language(tag: &str) -> Option<&'static str> {
    let tag = tag
        .split(['.', '@'])
        .next()?
        .replace('_', "-")
        .to_ascii_lowercase();
    let mut parts = tag.split('-');
    let language = parts.next()?;
    let traditional = parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo"));
    Some(match language {
        "zh" if traditional => "zh-TW",
        "zh" => "zh-CN",
        "pt" => "pt-BR",
        "nb" | "no" | "nn" => "nb",
        "en" => "en",
        "it" => "it",
        "fr" => "fr",
        "de" => "de",
        "es" => "es",
        "ja" => "ja",
        "ko" => "ko",
        "nl" => "nl",
        "pl" => "pl",
        "ru" => "ru",
        "sv" => "sv",
        "th" => "th",
        "tr" => "tr",
        "id" => "id",
        "vi" => "vi",
        "uk" => "uk",
        "hi" => "hi",
        "ar" => "ar",
        _ => return None,
    })
}

#[cfg(test)]
#[path = "app_paths_tests.rs"]
mod tests;
