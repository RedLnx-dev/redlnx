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

//! Where a photo's `.redlnx` collateral lives.
//!
//! One sidecar per photo (`DSC_0101.NEF.redlnx` for `DSC_0101.NEF`), never a
//! per-folder container. Two placements, chosen by the privacy setting and
//! passed in by the caller (this crate does not depend on `redlnx-app`):
//! `BesidePhotos` keeps the shoot portable (`redlnx-edits-<Folder>/` inside the
//! RAW folder); `AppStorage` leaves the photo folder untouched and mirrors it
//! under app storage, keyed by the blake3 of its absolute path.
//!
//! Resolution is pure: the sidecar writer creates the directory.
//!
//! The sidecar name keeps the full file name, extension included, so
//! `DSC_001.NEF` and `DSC_001.JPG` in one folder cannot collide.

use std::path::{Path, PathBuf};

use crate::error::{CatalogError, Result};

pub const COLLATERAL_FILE_EXT: &str = "redlnx";
/// The extension of a catalog folder, `<Name>.redlnxcatalog`.
pub const CATALOG_DIR_EXT: &str = "redlnxcatalog";

const BESIDE_DIR_PREFIX: &str = "redlnx-edits-";
const BESIDE_DIR_UNNAMED: &str = "redlnx-edits";
const APP_STORAGE_DIR_NAME: &str = "collateral";
const MASK_ASSET_DIR_NAME: &str = "masks";
const DENOISE_PLANE_DIR_NAME: &str = "denoise";
const RETOUCH_FILL_DIR_NAME: &str = "retouch";
const RETOUCH_FILL_EXT: &str = "rlxfill";

/// Where RedLnx puts the collateral it writes for a photo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CollateralPlacement {
    /// Inside the RAW folder, in `redlnx-edits-<FolderName>/`.
    #[default]
    BesidePhotos,
    /// Under the app storage root held here, in a tree that mirrors the source
    /// folder. Nothing is ever written into the photo folder.
    AppStorage(PathBuf),
}

impl CollateralPlacement {
    /// Build the app-only placement from the app data directory.
    pub fn app_storage(app_data_dir: impl AsRef<Path>) -> Self {
        Self::AppStorage(app_data_dir.as_ref().join(APP_STORAGE_DIR_NAME))
    }
}

/// Directory that holds every sidecar of `photo_path`'s folder.
pub fn collateral_dir(photo_path: &Path, placement: &CollateralPlacement) -> Result<PathBuf> {
    Ok(collateral_dir_of(photo_folder(photo_path)?, placement))
}

/// The same directory addressed from the folder itself; used to recompute it
/// after a folder rename or move.
pub fn collateral_dir_of(folder: &Path, placement: &CollateralPlacement) -> PathBuf {
    match placement {
        CollateralPlacement::BesidePhotos => folder.join(beside_dir_name(folder)),
        CollateralPlacement::AppStorage(root) => root.join(folder_key(folder)),
    }
}

/// Absolute path of the photo's own sidecar. Pure: nothing is created.
pub fn photo_sidecar_path(photo_path: &Path, placement: &CollateralPlacement) -> Result<PathBuf> {
    let name = photo_path.file_name().ok_or_else(|| {
        CatalogError::Invalid(format!("photo has no file name: {}", photo_path.display()))
    })?;
    let mut file_name = name.to_os_string();
    file_name.push(".");
    file_name.push(COLLATERAL_FILE_EXT);
    Ok(collateral_dir(photo_path, placement)?.join(file_name))
}

/// Directory holding the content-addressed mask rasters of `photo_path`'s
/// folder, shared by content across photos. Pure: nothing is created.
pub fn mask_asset_dir(photo_path: &Path, placement: &CollateralPlacement) -> Result<PathBuf> {
    Ok(collateral_dir(photo_path, placement)?.join(MASK_ASSET_DIR_NAME))
}

/// Directory holding the AI-denoised planes of `photo_path`'s folder. Beside
/// the sidecars like the mask assets, but named per photo rather than by
/// content: two photos never share a plane. Pure: nothing is created.
pub fn denoise_plane_dir(photo_path: &Path, placement: &CollateralPlacement) -> Result<PathBuf> {
    Ok(collateral_dir(photo_path, placement)?.join(DENOISE_PLANE_DIR_NAME))
}

/// Absolute path of the photo's own denoised plane. Pure: nothing is created.
pub fn photo_denoise_plane_path(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<PathBuf> {
    let name = photo_path.file_name().ok_or_else(|| {
        CatalogError::Invalid(format!("photo has no file name: {}", photo_path.display()))
    })?;
    Ok(redlnx_common::denoise_plane_path::denoise_plane_path(
        &denoise_plane_dir(photo_path, placement)?,
        name,
    ))
}

/// Absolute path of the photo's kept Remove fills: beside the sidecars like
/// the denoised planes and, like them, named after the photo. Pure: nothing
/// is created.
pub fn photo_retouch_fill_path(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<PathBuf> {
    let name = photo_path.file_name().ok_or_else(|| {
        CatalogError::Invalid(format!("photo has no file name: {}", photo_path.display()))
    })?;
    let mut file_name = name.to_os_string();
    file_name.push(".");
    file_name.push(RETOUCH_FILL_EXT);
    Ok(collateral_dir(photo_path, placement)?
        .join(RETOUCH_FILL_DIR_NAME)
        .join(file_name))
}

/// The folder the photo itself sits in — the one that must be reachable before
/// collateral is written for it.
pub fn photo_folder(photo_path: &Path) -> Result<&Path> {
    photo_path.parent().ok_or_else(|| {
        CatalogError::Invalid(format!(
            "photo has no parent folder: {}",
            photo_path.display()
        ))
    })
}

/// Whether `path` lies inside a `BesidePhotos` directory, whose mask rasters
/// are PNG files and never photos. Matched by its prefix: a folder renamed or
/// copied keeps the directory named after its old name.
pub fn in_beside_collateral(path: &Path) -> bool {
    path.ancestors().skip(1).any(is_beside_dir)
}

fn is_beside_dir(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(BESIDE_DIR_UNNAMED))
}

/// Remove the `BesidePhotos` directory the collateral `left` was in, and its
/// own subfolder there (planes, fills), once nothing is left inside. The photo
/// folder above is never touched.
pub(crate) fn remove_emptied_beside_dir(left: &Path) {
    let parents = || left.ancestors().skip(1).take(2);
    let Some(depth) = parents().position(is_beside_dir) else {
        return;
    };
    for dir in parents().take(depth + 1) {
        // Refused on a directory that still holds something, which stays.
        if std::fs::remove_dir(dir).is_err() {
            return;
        }
    }
}

/// Whether `path` lies inside a catalog folder, whose previews and files are
/// the catalog's own and never photos.
pub fn in_catalog_folder(path: &Path) -> bool {
    path.ancestors().skip(1).any(|dir| {
        dir.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(CATALOG_DIR_EXT))
    })
}

fn beside_dir_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || BESIDE_DIR_UNNAMED.to_string(),
        |name| format!("{BESIDE_DIR_PREFIX}{}", name.to_string_lossy()),
    )
}

fn folder_key(folder: &Path) -> String {
    let absolute = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    let text = absolute.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let text = text.to_lowercase();
    blake3::hash(text.as_bytes()).to_hex().to_string()
}
