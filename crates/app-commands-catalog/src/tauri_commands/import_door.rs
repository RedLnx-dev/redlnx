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

//! One entry for what the Import takes:
//! given a picked or dropped path, it says what the path is and which flow
//! takes it, without walking it: the scan does that, once. The photos already
//! developed, for the before-import line, are counted after the scan.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::{CollateralPlacement, collateral_dir_of};
use redlnx_catalog::collection_file::scan_collection_dir;
use redlnx_catalog::ingress::is_ingress_photo;
use redlnx_catalog::photo_sidecar_path;
use redlnx_catalog::workspaces::WORKSPACE_FILE_EXT;
use serde::Serialize;
use uuid::Uuid;

use super::library_import::{PREFLIGHTS, begin_scan, scan_superseded};
use super::library_import_duplicate_scan::is_active;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDoor {
    pub path: String,
    /// `photos`, `catalog` (a `.redlnxcatalog` folder), `lrcat`, `workspace`,
    /// `unknown`.
    pub kind: &'static str,
    /// The flow that takes it: `scan` (`library_import_scan` over `scan`, then
    /// `library_import_start`), `lrcat` (the lrcat import, whole catalog or
    /// as a new workspace), `workspace` (`library_workspace_import` of `path`),
    /// `none`.
    pub route: &'static str,
    /// What the photo scan walks: the path itself, or for a catalog folder its
    /// photos and photo folders without what the catalog keeps for itself.
    pub scan: Vec<String>,
    /// For a workspace, the photos its collections name; `None` where the route
    /// counts them itself.
    pub photos: Option<usize>,
}

/// `Ok(None)`: superseded by another scan or cancelled, like the scan.
#[tauri::command]
pub async fn library_import_inspect(path: String) -> Result<Option<ImportDoor>, String> {
    let generation = begin_scan();
    let door = tauri::async_runtime::spawn_blocking(move || inspect(Path::new(&path)))
        .await
        .map_err(|error| format!("import inspect failed: {error}"))??;
    Ok((!scan_superseded(generation)).then_some(door))
}

fn inspect(path: &Path) -> Result<ImportDoor, String> {
    let door = |kind: &'static str, route: &'static str, scan: Vec<PathBuf>| ImportDoor {
        path: path.to_string_lossy().into_owned(),
        kind,
        route,
        scan: scan
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        photos: None,
    };
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if path.is_file() {
        return Ok(match extension.as_deref() {
            Some("lrcat") => door("lrcat", "lrcat", Vec::new()),
            Some(WORKSPACE_FILE_EXT) => workspace_door(path.parent().unwrap_or(path), door),
            _ if is_ingress_photo(path) => door("photos", "scan", vec![path.to_path_buf()]),
            _ => door("unknown", "none", Vec::new()),
        });
    }
    if !path.is_dir() {
        return Ok(door("unknown", "none", Vec::new()));
    }
    if extension.as_deref() == Some(redlnx_app::catalog_dir::CATALOG_EXT) {
        let scan: Vec<PathBuf> = std::fs::read_dir(path)
            .map_err(|error| error.to_string())?
            .flatten()
            .map(|entry| entry.path())
            .filter(|child| {
                let name = child.file_name().map(|name| name.to_string_lossy());
                let inside = name.is_some_and(|name| {
                    name.starts_with('.')
                        || redlnx_app::catalog_dir::CATALOG_INSIDE.contains(&&*name)
                });
                !inside && (child.is_dir() || is_ingress_photo(child))
            })
            .collect();
        return Ok(door("catalog", "scan", scan));
    }
    // A folder that cannot be listed goes to the scan, which reports it as
    // unreadable.
    let holds_workspace = std::fs::read_dir(path).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == WORKSPACE_FILE_EXT)
            })
        })
    });
    if holds_workspace {
        return Ok(workspace_door(path, door));
    }
    Ok(door("photos", "scan", vec![path.to_path_buf()]))
}

/// An exported workspace: the photos are the members its collection files name.
fn workspace_door(
    dir: &Path,
    door: impl Fn(&'static str, &'static str, Vec<PathBuf>) -> ImportDoor,
) -> ImportDoor {
    let (collections, _) = scan_collection_dir(dir);
    let photos: HashSet<&str> = collections
        .iter()
        .flat_map(|file| file.members.iter())
        .filter(|member| !member.is_tombstoned())
        .map(|member| member.fingerprint.as_deref().unwrap_or(&member.path_hint))
        .collect();
    let mut found = door("workspace", "workspace", Vec::new());
    found.photos = Some(photos.len());
    found
}

/// The scan's photos with an XMP or a RedLnx sidecar beside them. Several
/// requests per photo on a network folder, so it runs beside an open grid.
/// `Ok(None)`: the scan was replaced or its import started.
#[tauri::command]
pub async fn library_import_developed(preflight_id: String) -> Result<Option<usize>, String> {
    let id: Uuid = preflight_id
        .parse()
        .map_err(|error| format!("bad preflight id: {error}"))?;
    let photos: Vec<PathBuf> = {
        let preflights = PREFLIGHTS
            .lock()
            .map_err(|_| "preflight cache unavailable".to_string())?;
        let Some(cache) = preflights.get(&id) else {
            return Ok(None);
        };
        cache
            .items
            .iter()
            .map(|item| PathBuf::from(&item.wire.path))
            .collect()
    };
    tauri::async_runtime::spawn_blocking(move || count_developed(id, &photos))
        .await
        .map_err(|error| format!("import developed count failed: {error}"))?
}

fn count_developed(id: Uuid, photos: &[PathBuf]) -> Result<Option<usize>, String> {
    let beside = CollateralPlacement::BesidePhotos;
    let mut edits: HashMap<&Path, bool> = HashMap::new();
    let mut developed = 0;
    for photo in photos {
        if !is_active(id)? {
            return Ok(None);
        }
        let Some(folder) = photo.parent() else {
            continue;
        };
        let has_edits = *edits
            .entry(folder)
            .or_insert_with(|| collateral_dir_of(folder, &beside).is_dir());
        let redlnx =
            has_edits && photo_sidecar_path(photo, &beside).is_ok_and(|sidecar| sidecar.is_file());
        if redlnx || redlnx_xmp::existing_sidecar_path(photo).is_some() {
            developed += 1;
        }
    }
    Ok(Some(developed))
}
