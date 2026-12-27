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

//! File I/O helpers: model path resolution.

use std::path::{Path, PathBuf};

const APP_DATA_DIR_ENV: &str = "REDLNX_APP_DATA_DIR";
const SCENE_MODEL_PATH_ENV: &str = "REDLNX_SCENE_MODEL_PATH";

/// Resolve a model reference to a filesystem path.
///
/// An empty reference means "no model" and resolves to itself: joined onto a
/// candidate root it would name the root directory, and a directory that exists
/// reads to the caller as a model that loads.
pub(crate) fn resolve_model_path(path: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }

    if path.is_absolute() {
        return path.to_path_buf();
    }

    if let Some(explicit_path) = resolve_explicit_model_path(path) {
        return explicit_path;
    }

    for root in candidate_model_roots() {
        let joined = root.join(path);
        if joined.exists() {
            return joined;
        }
    }

    path.to_path_buf()
}

fn resolve_explicit_model_path(path: &Path) -> Option<PathBuf> {
    let file_name = path.file_name()?.to_str()?;
    if !file_name.eq_ignore_ascii_case("scene_classifier.onnx") {
        return None;
    }

    let explicit_path = std::env::var_os(SCENE_MODEL_PATH_ENV).map(PathBuf::from)?;
    explicit_path.exists().then_some(explicit_path)
}

fn candidate_model_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Ok(cwd) = std::env::current_dir() {
        push_unique_root(&mut roots, cwd);
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        push_unique_root(&mut roots, parent.to_path_buf());
        push_unique_root(&mut roots, parent.join("resources"));
        push_unique_root(&mut roots, parent.join("resources").join("models"));

        // A Linux package installs the resources in `<prefix>/lib/<productName>`.
        #[cfg(target_os = "linux")]
        push_unique_root(&mut roots, parent.join("../lib/RedLnx"));

        #[cfg(target_os = "macos")]
        {
            push_unique_root(&mut roots, parent.join("../Resources"));
            push_unique_root(&mut roots, parent.join("../Resources/models"));
        }
    }

    if let Some(app_data_dir) = std::env::var_os(APP_DATA_DIR_ENV).map(PathBuf::from) {
        push_unique_root(&mut roots, app_data_dir.clone());
        push_unique_root(&mut roots, app_data_dir.join("models"));
    }

    roots
}

fn push_unique_root(roots: &mut Vec<PathBuf>, candidate: PathBuf) {
    if roots.iter().any(|root| root == &candidate) {
        return;
    }
    roots.push(candidate);
}
