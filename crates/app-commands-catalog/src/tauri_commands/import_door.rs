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
//! given a picked or dropped path, it says what the path is, which flow takes
//! it, and, for the before-import line, how many photos it holds and how many
//! are already developed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::{CollateralPlacement, collateral_dir_of};
use redlnx_catalog::collection_file::scan_collection_dir;
use redlnx_catalog::ingress::is_ingress_photo;
use redlnx_catalog::workspaces::WORKSPACE_FILE_EXT;
use redlnx_catalog::{WalkOptions, photo_sidecar_path, walk_photo_paths};
use serde::Serialize;

use super::library_import::{begin_scan, scan_superseded};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDoor {
    pub path: String,
    /// `photos`, `redlnx-work` (photos with RedLnx work beside them),
    /// `catalog` (a `.redlnxcatalog` folder), `lrcat`, `workspace`, `unknown`.
    pub kind: &'static str,
    /// The flow that takes it: `scan` (`library_import_scan` over `scan`, then
    /// `library_import_start`), `lrcat` (the lrcat import, whole catalog or
    /// as a new workspace), `workspace` (`library_workspace_import` of `path`),
    /// `none`.
    pub route: &'static str,
    /// What the photo scan walks: the path itself, or for a catalog folder its
    /// photos and photo folders without what the catalog keeps for itself.
    pub scan: Vec<String>,
    /// Photos it holds; for a workspace, the photos its collections name.
    /// `None` where the route counts them itself (`lrcat`).
    pub photos: Option<usize>,
    /// Photos with an XMP or a RedLnx sidecar beside them.
    pub developed: Option<usize>,
}

/// `Ok(None)`: superseded by another scan or cancelled, like the scan.
#[tauri::command]
pub async fn library_import_inspect(path: String) -> Result<Option<ImportDoor>, String> {
    let generation = begin_scan();
    tauri::async_runtime::spawn_blocking(move || {
        inspect(Path::new(&path), &|| scan_superseded(generation))
    })
    .await
    .map_err(|error| format!("import inspect failed: {error}"))
}

fn inspect(path: &Path, cancelled: &dyn Fn() -> bool) -> Option<ImportDoor> {
    let door = |kind: &'static str,
                route: &'static str,
                scan: Vec<PathBuf>,
                counted: Option<Counted>| ImportDoor {
        path: path.to_string_lossy().into_owned(),
        kind,
        route,
        scan: scan
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        photos: counted.as_ref().map(|counted| counted.photos),
        developed: counted.as_ref().map(|counted| counted.developed),
    };
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    if path.is_file() {
        return Some(match extension.as_deref() {
            Some("lrcat") => door("lrcat", "lrcat", Vec::new(), None),
            Some(WORKSPACE_FILE_EXT) => workspace_door(path.parent()?, door),
            _ if is_ingress_photo(path) => {
                let scan = vec![path.to_path_buf()];
                let counted = count(&scan, cancelled)?;
                door("photos", "scan", scan, Some(counted))
            }
            _ => door("unknown", "none", Vec::new(), None),
        });
    }
    if !path.is_dir() {
        return Some(door("unknown", "none", Vec::new(), None));
    }
    if extension.as_deref() == Some(redlnx_app::catalog_dir::CATALOG_EXT) {
        let scan: Vec<PathBuf> = std::fs::read_dir(path)
            .ok()?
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
        let counted = count(&scan, cancelled)?;
        return Some(door("catalog", "scan", scan, Some(counted)));
    }
    let holds_workspace = std::fs::read_dir(path).ok()?.flatten().any(|entry| {
        entry
            .path()
            .extension()
            .is_some_and(|extension| extension == WORKSPACE_FILE_EXT)
    });
    if holds_workspace {
        return Some(workspace_door(path, door));
    }
    let scan = vec![path.to_path_buf()];
    let counted = count(&scan, cancelled)?;
    let kind = if counted.work {
        "redlnx-work"
    } else {
        "photos"
    };
    Some(door(kind, "scan", scan, Some(counted)))
}

/// An exported workspace: the photos are the members its collection files name.
fn workspace_door(
    dir: &Path,
    door: impl Fn(&'static str, &'static str, Vec<PathBuf>, Option<Counted>) -> ImportDoor,
) -> ImportDoor {
    let (collections, _) = scan_collection_dir(dir);
    let photos: HashSet<&str> = collections
        .iter()
        .flat_map(|file| file.members.iter())
        .filter(|member| !member.is_tombstoned())
        .map(|member| member.fingerprint.as_deref().unwrap_or(&member.path_hint))
        .collect();
    let mut found = door("workspace", "workspace", Vec::new(), None);
    found.photos = Some(photos.len());
    found
}

struct Counted {
    photos: usize,
    developed: usize,
    /// A RedLnx edits folder beside the photos or at an input.
    work: bool,
}

/// The photos under `inputs`, walked like the scan walks them; `None` when
/// the walk was superseded.
fn count(inputs: &[PathBuf], cancelled: &dyn Fn() -> bool) -> Option<Counted> {
    let walk = walk_photo_paths(
        inputs,
        WalkOptions {
            skip_hidden_dirs: true,
            cancelled,
            on_entry: &mut |_, _| {},
        },
    );
    if walk.cancelled {
        return None;
    }
    let beside = CollateralPlacement::BesidePhotos;
    let mut edits: HashMap<PathBuf, bool> = HashMap::new();
    let mut developed = 0;
    for photo in &walk.candidates {
        if cancelled() {
            return None;
        }
        let Some(folder) = photo.parent() else {
            continue;
        };
        let has_edits = *edits
            .entry(folder.to_path_buf())
            .or_insert_with(|| collateral_dir_of(folder, &beside).is_dir());
        let redlnx =
            has_edits && photo_sidecar_path(photo, &beside).is_ok_and(|sidecar| sidecar.is_file());
        if redlnx || redlnx_xmp::existing_sidecar_path(photo).is_some() {
            developed += 1;
        }
    }
    let work = edits.values().any(|has| *has)
        || inputs
            .iter()
            .any(|input| input.is_dir() && collateral_dir_of(input, &beside).is_dir());
    Some(Counted {
        photos: walk.candidates.len(),
        developed,
        work,
    })
}
