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

//! Everything on disk that belongs to one photo.
//!
//! A move or a rename that leaves one of these files behind replaces the
//! photographer's work in silence, so the list has to be exact and has to come
//! from one place. Every rule is owned elsewhere and only called here: the XMP
//! name by `redlnx-xmp`, the collateral directory and sidecar name by
//! [`crate::collateral_path`], the raster name by `redlnx-common`. Read-only —
//! nothing here creates, moves or deletes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use redlnx_common::mask_asset_path::{mask_asset_path_for, valid_mask_asset_key};
use redlnx_common::media::{RAW_EXTENSIONS, RENDERED_EXTENSIONS};
use redlnx_xmp::resolve_sidecar_path;

use crate::collateral_path::{
    CollateralPlacement, mask_asset_dir, photo_denoise_plane_path, photo_retouch_fill_path,
    photo_sidecar_path,
};
use crate::error::Result;
use crate::mask_selection_file::read_mask_selections;

/// What a resolved path is, for a caller that treats the kinds differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollateralKind {
    /// The RAW or JPEG itself — the file the rest hang off.
    Photo,
    /// The XMP sidecar, named by convention and owned by the photographer.
    Xmp,
    /// The `.redlnx` sidecar: history, variants, click selections.
    Sidecar,
    /// A weight raster referenced by a click selection in the sidecar.
    MaskRaster,
    /// The photo's AI-denoised camera-linear plane.
    DenoisePlane,
    /// The photo's kept Remove fills.
    RetouchFill,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collateral {
    pub kind: CollateralKind,
    pub path: PathBuf,
    /// False for a path the naming rules predict but disk does not hold. The
    /// photo, its XMP and its sidecar are always listed so a caller can plan a
    /// destination for them; a raster listed as absent is a broken reference.
    pub exists: bool,
}

/// Ownership priority for plain `<stem>.xmp` sidecars, matching `redlnx_core::files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SidecarRank {
    Other,
    Dng,
    CameraRaw,
}

pub(crate) fn photo_sidecar_rank(path: &Path) -> Option<SidecarRank> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if ext == "dng" {
        Some(SidecarRank::Dng)
    } else if RAW_EXTENSIONS.contains(&ext.as_str()) {
        Some(SidecarRank::CameraRaw)
    } else if RENDERED_EXTENSIONS.contains(&ext.as_str()) {
        Some(SidecarRank::Other)
    } else {
        None
    }
}

/// The photos and XMP files of a folder, spelled as on disk, by their lowercase
/// name without the extension (`img` for `IMG.XMP`, `img.dng` for
/// `IMG.DNG.xmp`).
type FolderFiles = HashMap<String, Vec<PathBuf>>;

/// The listing of `folder`, kept while the folder's modification time stands:
/// an import, a move or a rename asks once per photo, and a shoot has thousands
/// in one folder. A folder that changed within the last timestamp tick (2 s on
/// FAT) is listed again.
fn folder_files(folder: &Path) -> Option<Arc<FolderFiles>> {
    type Listings = HashMap<PathBuf, (SystemTime, Arc<FolderFiles>)>;
    static LISTED: LazyLock<Mutex<Listings>> = LazyLock::new(Mutex::default);
    const KEPT_FOLDERS: usize = 32;
    const SETTLED: Duration = Duration::from_secs(2);

    let modified = std::fs::metadata(folder)
        .and_then(|meta| meta.modified())
        .ok();
    if let Some(modified) = modified
        && let Ok(listed) = LISTED.lock()
        && let Some((seen, files)) = listed.get(folder)
        && *seen == modified
    {
        return Some(Arc::clone(files));
    }
    let mut files = FolderFiles::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((stem, extension)) = name.rsplit_once('.') else {
            continue;
        };
        let path = entry.path();
        if !extension.eq_ignore_ascii_case("xmp") && photo_sidecar_rank(&path).is_none() {
            continue;
        }
        if entry
            .file_type()
            .is_ok_and(|kind| kind.is_file() || kind.is_symlink())
        {
            files.entry(stem.to_lowercase()).or_default().push(path);
        }
    }
    let files = Arc::new(files);
    if let Some(modified) = modified
        && modified.elapsed().is_ok_and(|age| age >= SETTLED)
        && let Ok(mut listed) = LISTED.lock()
    {
        if listed.len() >= KEPT_FOLDERS {
            listed.clear();
        }
        listed.insert(folder.to_path_buf(), (modified, Arc::clone(&files)));
    }
    Some(files)
}

/// The `<stem>.xmp` that `photo_path` shares with another photo of its rank
/// (`IMG.JPG` and `IMG.HEIC`) and that names neither: no one owns it, so
/// [`collaterals_of`] leaves it out.
pub fn shared_xmp(photo_path: &Path) -> Option<PathBuf> {
    resolve_xmp_collaterals(photo_path).ambiguous_plain_xmp
}

/// XMP sidecars resolved for a photo, including both `<stem>.xmp` and
/// `<stem>.<ext>.xmp` forms and any ambiguous same-rank ownership.
#[derive(Debug, Clone)]
pub(crate) struct XmpResolution {
    pub entries: Vec<Collateral>,
    /// Set when `<stem>.xmp` exists on disk alongside another photo of the
    /// exact same [`SidecarRank`] sharing `<stem>` in the same folder, and does
    /// not say which of them it is of.
    pub ambiguous_plain_xmp: Option<PathBuf>,
}

/// Resolve every XMP sidecar owned by `photo_path`, detecting dual sidecars
/// (`a.xmp` + `a.CR3.xmp`) and ambiguous plain-stem ownership.
pub(crate) fn resolve_xmp_collaterals(photo_path: &Path) -> XmpResolution {
    let primary = resolve_sidecar_path(photo_path);
    let (Some(folder), Some(photo_name), Some(photo_stem)) = (
        photo_path.parent(),
        photo_path.file_name(),
        photo_path.file_stem(),
    ) else {
        return XmpResolution {
            entries: vec![resolved(CollateralKind::Xmp, primary)],
            ambiguous_plain_xmp: None,
        };
    };

    let photo_name_str = photo_name.to_string_lossy();
    let photo_stem_str = photo_stem.to_string_lossy();
    let photo_name_lower = photo_name_str.to_lowercase();
    let photo_stem_lower = photo_stem_str.to_lowercase();
    let my_rank = photo_sidecar_rank(photo_path).unwrap_or(SidecarRank::Other);

    let mut whole_xmps: Vec<PathBuf> = Vec::new();
    let mut plain_xmps: Vec<PathBuf> = Vec::new();
    let mut has_higher_rank = false;
    let mut has_same_rank = false;

    if let Some(files) = folder_files(folder) {
        let is_xmp = |path: &&PathBuf| photo_sidecar_rank(path).is_none();
        if let Some(named) = files.get(&photo_name_lower) {
            whole_xmps.extend(named.iter().filter(is_xmp).cloned());
        }
        for path in files.get(&photo_stem_lower).into_iter().flatten() {
            let Some(sibling_rank) = photo_sidecar_rank(path) else {
                plain_xmps.push(path.clone());
                continue;
            };
            if path == photo_path || crate::fileops_plan::same_directory_entry(path, photo_path) {
                continue;
            }
            has_higher_rank |= sibling_rank > my_rank;
            has_same_rank |= sibling_rank == my_rank;
        }
    }

    whole_xmps.sort();
    plain_xmps.sort();

    let mut owned: Vec<PathBuf> = Vec::new();
    let mut ambiguous_plain_xmp = None;
    let push_unique = |list: &mut Vec<PathBuf>, candidate: PathBuf| {
        if !list.iter().any(|kept| {
            kept == &candidate || crate::fileops_plan::same_directory_entry(kept, &candidate)
        }) {
            list.push(candidate);
        }
    };

    let primary_is_plain = primary
        .file_stem()
        .is_some_and(|stem| stem.to_string_lossy().to_lowercase() == photo_stem_lower);
    if std::fs::symlink_metadata(&primary).is_ok() {
        if primary_is_plain
            && !has_higher_rank
            && has_same_rank
            && !redlnx_xmp::states_photo(&primary, photo_path)
        {
            ambiguous_plain_xmp = Some(primary.clone());
        } else {
            push_unique(&mut owned, primary.clone());
        }
    }

    for xmp in whole_xmps {
        push_unique(&mut owned, xmp);
    }

    if !has_higher_rank {
        for xmp in plain_xmps {
            if has_same_rank {
                // Of a photo with a sidecar of its own, or that this one names,
                // it is no more in doubt.
                if primary_is_plain && !redlnx_xmp::states_photo(&xmp, photo_path) {
                    ambiguous_plain_xmp.get_or_insert(xmp);
                }
            } else {
                push_unique(&mut owned, xmp);
            }
        }
    }

    let entries = if owned.is_empty() {
        vec![resolved(CollateralKind::Xmp, primary)]
    } else {
        owned
            .into_iter()
            .map(|path| resolved(CollateralKind::Xmp, path))
            .collect()
    };
    XmpResolution {
        entries,
        ambiguous_plain_xmp,
    }
}

/// Detect an orphan XMP sidecar already on disk at `target_photo`'s destination
/// (either `<name>.xmp` or `<stem>.xmp`) that `target_photo` would silently
/// adopt after moving or renaming without bringing a source XMP of its own.
pub(crate) fn destination_orphan_xmp(
    target_photo: &Path,
    moved_xmp_targets: &[PathBuf],
    source_files: &[PathBuf],
    pair_has_higher_rank: bool,
) -> Option<PathBuf> {
    let folder = target_photo.parent()?;
    let files = folder_files(folder)?;
    let target_name_lower = target_photo.file_name()?.to_string_lossy().to_lowercase();
    let target_stem_lower = target_photo.file_stem()?.to_string_lossy().to_lowercase();
    let my_rank = photo_sidecar_rank(target_photo).unwrap_or(SidecarRank::Other);

    let mut whole_xmps: Vec<PathBuf> = files
        .get(&target_name_lower)
        .into_iter()
        .flatten()
        .filter(|path| photo_sidecar_rank(path).is_none())
        .cloned()
        .collect();
    let mut plain_xmps = Vec::new();
    let mut has_higher_rank = pair_has_higher_rank;
    for path in files.get(&target_stem_lower).into_iter().flatten() {
        let Some(rank) = photo_sidecar_rank(path) else {
            plain_xmps.push(path.clone());
            continue;
        };
        if !has_higher_rank
            && rank > my_rank
            && !source_files
                .iter()
                .any(|src| src == path || crate::fileops_plan::same_directory_entry(src, path))
        {
            has_higher_rank = true;
        }
    }

    let is_known = |candidate: &Path| {
        moved_xmp_targets.iter().any(|target| {
            target == candidate || crate::fileops_plan::same_directory_entry(target, candidate)
        }) || source_files.iter().any(|src| {
            src == candidate || crate::fileops_plan::same_directory_entry(src, candidate)
        })
    };

    whole_xmps.sort();
    if let Some(orphan) = whole_xmps.into_iter().find(|path| !is_known(path)) {
        return Some(orphan);
    }
    if !has_higher_rank {
        // One that names a photo of the same name already there is that photo's.
        let of_another = |xmp: &Path| {
            files
                .get(&target_stem_lower)
                .into_iter()
                .flatten()
                .filter(|path| photo_sidecar_rank(path) == Some(my_rank))
                .any(|photo| redlnx_xmp::states_photo(xmp, photo))
        };
        plain_xmps.sort();
        if let Some(orphan) = plain_xmps
            .into_iter()
            .find(|path| !is_known(path) && !of_another(path))
        {
            return Some(orphan);
        }
    }
    None
}

/// Every file `photo_path` owns under `placement`, in a stable order: the photo
/// first, then its XMP sidecar(s) and `.redlnx` sidecar, then its denoised
/// plane and its Remove fills, then the mask rasters sorted by content address.
/// Rasters are content-addressed, so two selections sharing one raster yield
/// one entry; the plane and the fills are named after the photo, so they need
/// no record to be attributed, and they are listed only when they are there — a
/// photo nobody denoised is not a photo with a broken reference.
pub fn collaterals_of(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<Vec<Collateral>> {
    collaterals_with_xmp(photo_path, placement).map(|(collaterals, _)| collaterals)
}

pub(crate) fn collaterals_with_xmp(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<(Vec<Collateral>, Option<PathBuf>)> {
    let sidecar = photo_sidecar_path(photo_path, placement)?;
    let asset_dir = mask_asset_dir(photo_path, placement)?;

    let mut assets = read_mask_selections(&sidecar)?
        .into_iter()
        .map(|record| {
            if !valid_mask_asset_key(&record.raster_key) {
                return Err(crate::error::CatalogError::Invalid(
                    "invalid mask asset content key".into(),
                ));
            }
            Ok(mask_asset_path_for(
                &asset_dir,
                &record.raster_key,
                record.asset_encoding,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    assets.sort();
    assets.dedup();

    let xmp = resolve_xmp_collaterals(photo_path);
    let mut collaterals = Vec::with_capacity(4 + xmp.entries.len() + assets.len());
    collaterals.push(resolved(CollateralKind::Photo, photo_path.to_path_buf()));
    collaterals.extend(xmp.entries);
    collaterals.push(resolved(CollateralKind::Sidecar, sidecar));
    for (kind, path) in [
        (
            CollateralKind::DenoisePlane,
            photo_denoise_plane_path(photo_path, placement)?,
        ),
        (
            CollateralKind::RetouchFill,
            photo_retouch_fill_path(photo_path, placement)?,
        ),
    ] {
        let derived = resolved(kind, path);
        if derived.exists {
            collaterals.push(derived);
        }
    }
    collaterals.extend(
        assets
            .into_iter()
            .map(|path| resolved(CollateralKind::MaskRaster, path)),
    );
    Ok((collaterals, xmp.ambiguous_plain_xmp))
}

fn resolved(kind: CollateralKind, path: PathBuf) -> Collateral {
    let exists = path.is_file();
    Collateral { kind, path, exists }
}
