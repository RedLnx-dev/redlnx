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

use std::path::{Path, PathBuf};

use redlnx_common::mask_asset_path::{mask_asset_path_for, valid_mask_asset_key};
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

/// Every file `photo_path` owns under `placement`, in a stable order: the photo
/// first, then its two sidecars, then its denoised plane and its Remove fills,
/// then the mask rasters sorted by content address. Rasters are
/// content-addressed, so two selections sharing one raster yield one entry; the
/// plane and the fills are named after the photo, so they need no record to be
/// attributed, and they are listed only when they are there — a photo nobody
/// denoised is not a photo with a broken reference.
pub fn collaterals_of(
    photo_path: &Path,
    placement: &CollateralPlacement,
) -> Result<Vec<Collateral>> {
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

    let mut collaterals = vec![
        resolved(CollateralKind::Photo, photo_path.to_path_buf()),
        resolved(CollateralKind::Xmp, resolve_sidecar_path(photo_path)),
        resolved(CollateralKind::Sidecar, sidecar),
    ];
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
    Ok(collaterals)
}

fn resolved(kind: CollateralKind, path: PathBuf) -> Collateral {
    let exists = path.is_file();
    Collateral { kind, path, exists }
}
