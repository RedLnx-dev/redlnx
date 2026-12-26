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

use std::path::Path;

use redlnx_catalog::{CollateralKind, CollateralPlacement, MovedFile, SourceDisposal};
use redlnx_core::content_identity::{copy_verified, fingerprint_file};

use super::import_manifest::ImportManifestItem;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ImportCollateral {
    file: MovedFile,
    source_fingerprint: Vec<u8>,
    target_fingerprint: Vec<u8>,
}

pub(super) fn copy_collaterals(
    item: &mut ImportManifestItem,
    placement: &CollateralPlacement,
) -> Result<(), String> {
    if !item.collaterals.is_empty() {
        return Ok(());
    }
    let source = Path::new(&item.source);
    let target = Path::new(&item.target);
    if source == target {
        return Ok(());
    }
    let files = redlnx_catalog::collaterals::collaterals_of(source, placement)
        .map_err(|error| error.to_string())?;
    let mut copied = Vec::new();
    for collateral in files
        .into_iter()
        .filter(|file| file.exists && file.kind != CollateralKind::Photo)
    {
        use redlnx_catalog::collateral_path::{
            mask_asset_dir, photo_denoise_plane_path, photo_retouch_fill_path, photo_sidecar_path,
        };
        let destination = match collateral.kind {
            CollateralKind::Photo => unreachable!(),
            // The naming the source sidecar was found in (`IMG.xmp` or
            // `IMG.JPG.xmp`): a copy's photos are not at their targets yet, so
            // the rule cannot be read beside them, but for a namesake that is
            // there already.
            CollateralKind::Xmp => redlnx_xmp::landing_sidecar(
                target,
                target.with_file_name(
                    redlnx_catalog::renamed_xmp(&collateral.path, source, target)
                        .file_name()
                        .ok_or("collateral has no filename")?,
                ),
                &collateral.path,
            ),
            CollateralKind::Sidecar => {
                photo_sidecar_path(target, placement).map_err(|error| error.to_string())?
            }
            CollateralKind::DenoisePlane => {
                photo_denoise_plane_path(target, placement).map_err(|error| error.to_string())?
            }
            CollateralKind::RetouchFill => {
                photo_retouch_fill_path(target, placement).map_err(|error| error.to_string())?
            }
            CollateralKind::MaskRaster => mask_asset_dir(target, placement)
                .map_err(|error| error.to_string())?
                .join(
                    collateral
                        .path
                        .file_name()
                        .ok_or("collateral has no filename")?,
                ),
        };
        let (_, fingerprint) = copy_verified(&collateral.path, &destination, None)?;
        copied.push(ImportCollateral {
            file: MovedFile {
                kind: collateral.kind,
                source: collateral.path,
                target: destination,
            },
            source_fingerprint: fingerprint.clone(),
            target_fingerprint: fingerprint,
        });
    }
    // The first of two photos that share an XMP takes it along for both.
    if let Some(shared) = redlnx_catalog::collaterals::shared_xmp(source) {
        let destination = target.with_file_name(
            redlnx_catalog::renamed_xmp(&shared, source, target)
                .file_name()
                .ok_or("collateral has no filename")?,
        );
        if !destination.exists() {
            let (_, fingerprint) = copy_verified(&shared, &destination, None)?;
            copied.push(ImportCollateral {
                file: MovedFile {
                    kind: CollateralKind::Xmp,
                    source: shared,
                    target: destination,
                },
                source_fingerprint: fingerprint.clone(),
                target_fingerprint: fingerprint,
            });
        }
    }
    item.collaterals = copied;
    Ok(())
}

/// Import grading may intentionally change the destination XMP. Persist that
/// identity together with the unmodified source identity before cleanup.
pub(super) fn record_target_identities(item: &mut ImportManifestItem) -> Result<(), String> {
    for collateral in &mut item.collaterals {
        collateral.target_fingerprint =
            fingerprint_file(&collateral.file.target).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn remove_originals(
    item: &ImportManifestItem,
    policy: SourceDisposal,
) -> Result<(), String> {
    let expected = item
        .fingerprint
        .as_deref()
        .and_then(redlnx_common::fingerprint::parse_fingerprint)
        .ok_or("source cleanup has no verified identity")?;
    remove_verified(
        Path::new(&item.source),
        Path::new(&item.target),
        &expected,
        &expected,
        policy,
    )?;
    for collateral in item
        .collaterals
        .iter()
        .filter(|file| file.file.kind != CollateralKind::MaskRaster)
    {
        remove_verified(
            &collateral.file.source,
            &collateral.file.target,
            &collateral.source_fingerprint,
            &collateral.target_fingerprint,
            policy,
        )?;
    }
    Ok(())
}

fn remove_verified(
    source: &Path,
    target: &Path,
    source_identity: &[u8],
    target_identity: &[u8],
    policy: SourceDisposal,
) -> Result<(), String> {
    if source == target {
        return Err("source and destination are the same file".into());
    }
    if !source
        .try_exists()
        .map_err(|error| super::folder_access::access_error(source, error))?
    {
        return Ok(());
    }
    if !std::fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_file()) {
        return Err(format!(
            "verified destination is missing or is a link: {}",
            target.display()
        ));
    }
    if fingerprint_file(source).map_err(|error| error.to_string())? != source_identity
        || fingerprint_file(target).map_err(|error| error.to_string())? != target_identity
    {
        return Err(format!(
            "source kept because a transferred file changed: {}",
            source.display()
        ));
    }
    match policy {
        SourceDisposal::Trash => super::library_trash::send_to_trash(source),
        SourceDisposal::Delete => std::fs::remove_file(source)
            .map_err(|error| super::folder_access::access_error(source, error)),
    }
}
