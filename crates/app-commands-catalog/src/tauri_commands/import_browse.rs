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

//! Source browsing for the import modal: the roots, then one directory level
//! per call, at one `read_dir` per listed folder (no per-file stat, no content
//! read, no recursion) so a node expands on click. The photo count is the
//! folder's own; the recursive walk is the preflight's, once a folder is chosen.

use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::{CollateralPlacement, collateral_dir_of};
use redlnx_catalog::ingress::is_ingress_photo;
use redlnx_catalog::media_watcher::mounted_volumes;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImportEntryKind {
    Home,
    Volume,
    Folder,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDirEntry {
    pub path: String,
    pub name: String,
    pub kind: ImportEntryKind,
    pub photo_count: usize,
    pub has_children: bool,
    /// Its photos carry RedLnx work (a `redlnx-edits-<Folder>` beside them).
    pub redlnx_work: bool,
    /// A RedLnx catalog folder: the Import takes its photos, not its insides.
    pub catalog: bool,
}

/// `path: None` answers the roots, `Some(dir)` the sub-folders of `dir`.
#[tauri::command]
pub async fn import_list_dir(path: Option<String>) -> Result<Vec<ImportDirEntry>, String> {
    let target = path
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty());
    tauri::async_runtime::spawn_blocking(move || match target {
        Some(dir) => child_folders(&dir),
        None => Ok(roots()),
    })
    .await
    .map_err(|error| format!("import browse task failed: {error}"))?
}

/// Whether a destination folder is already on disk. Copy and move create a
/// missing one on their own, so this answers a label and never gates an import.
#[tauri::command]
pub async fn import_dir_exists(path: String) -> Result<bool, String> {
    let target = PathBuf::from(path);
    if target.as_os_str().is_empty() {
        return Ok(true);
    }
    tauri::async_runtime::spawn_blocking(move || target.is_dir())
        .await
        .map_err(|error| format!("import probe task failed: {error}"))
}

fn roots() -> Vec<ImportDirEntry> {
    let home = dirs::home_dir();
    let mut entries: Vec<ImportDirEntry> = home
        .iter()
        .map(|path| describe(path, ImportEntryKind::Home, None))
        .collect();
    for volume in mounted_volumes() {
        if !is_browsable_volume(&volume.mount_path) {
            continue;
        }
        if home.as_deref() == Some(volume.mount_path.as_path()) {
            continue;
        }
        entries.push(describe(
            &volume.mount_path,
            ImportEntryKind::Volume,
            Some(volume.label),
        ));
    }
    entries
}

/// Windows exposes every volume as a drive letter, all of them worth listing.
/// A Linux root list of every mount point would be kernel plumbing, so it is
/// cut to where removable media and extra disks are mounted; anything else is
/// reachable through the system dialog.
#[cfg(windows)]
fn is_browsable_volume(_mount_path: &Path) -> bool {
    true
}

#[cfg(not(windows))]
fn is_browsable_volume(mount_path: &Path) -> bool {
    const MEDIA_PREFIXES: [&str; 4] = ["/run/media", "/media", "/mnt", "/Volumes"];
    MEDIA_PREFIXES
        .iter()
        .any(|prefix| mount_path.starts_with(prefix))
}

fn describe(path: &Path, kind: ImportEntryKind, label: Option<String>) -> ImportDirEntry {
    let (photo_count, has_children, redlnx_work) = shallow_scan(path);
    let name = label
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| display_name(path));
    ImportDirEntry {
        path: path.to_string_lossy().to_string(),
        name,
        kind,
        photo_count,
        has_children,
        redlnx_work,
        catalog: path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case(redlnx_app::catalog_dir::CATALOG_EXT)
        }),
    }
}

fn child_folders(dir: &Path) -> Result<Vec<ImportDirEntry>, String> {
    let entries =
        std::fs::read_dir(dir).map_err(|error| super::folder_access::access_error(dir, error))?;
    let mut folders: Vec<ImportDirEntry> = entries
        .flatten()
        .filter(is_visible_dir)
        .map(|entry| describe(&entry.path(), ImportEntryKind::Folder, None))
        .collect();
    folders.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(folders)
}

/// Photos, sub-folders and RedLnx work of one directory, from the directory
/// entries alone. An unreadable directory reports empty rather than failing
/// the listing: a permission-denied folder still has to appear in the tree.
fn shallow_scan(dir: &Path) -> (usize, bool, bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, false, false);
    };
    let edits = collateral_dir_of(dir, &CollateralPlacement::BesidePhotos);
    let mut photos = 0;
    let mut has_children = false;
    let mut work = false;
    for entry in entries.flatten() {
        if is_visible_dir(&entry) {
            has_children = true;
            work |= edits.file_name() == Some(entry.file_name().as_os_str());
        } else if is_ingress_photo(&entry.path()) {
            photos += 1;
        }
    }
    (photos, has_children, work)
}

/// Dot-prefixed entries are configuration, caches and version control on every
/// platform this ships to; a photo library under one would be an accident.
fn is_visible_dir(entry: &std::fs::DirEntry) -> bool {
    if entry.file_name().to_string_lossy().starts_with('.') {
        return false;
    }
    match entry.file_type() {
        Ok(file_type) if file_type.is_dir() => true,
        Ok(file_type) if file_type.is_symlink() => entry.path().is_dir(),
        _ => false,
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}
