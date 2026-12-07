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

//! Golden of the file-operation plan: what it would move, and what it refuses.
//!
//! The accepted plan is guarded as tightly as the refusals: the collateral
//! directory is named after the folder holding it, so a target computed from
//! the source folder lands a photo's history where nothing resolves it.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::{mask_asset_dir, photo_denoise_plane_path};
use redlnx_catalog::mask_selection_file::{MaskSelectionRecord, write_mask_selections};
use redlnx_catalog::{
    CollateralPlacement, DestinationChoice, DestinationVolume, FileOpsPlan, MovePlanRequest,
    PlanInput, RefusalReason, plan_move,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::mask_asset::{quantize, write_asset};
use redlnx_engine::raster_store::RasterStore;
use redlnx_xmp::XmpWriter;
use uuid::Uuid;

const PLACEMENT: CollateralPlacement = CollateralPlacement::BesidePhotos;

struct Shoot {
    photo: PathBuf,
}
fn shoot(folder: &Path) -> Shoot {
    std::fs::create_dir_all(folder).expect("shoot folder");
    let photo = folder.join("DSC_0001.NEF");
    std::fs::write(&photo, b"not a real raw").expect("photo stub");

    let xmp = folder.join("DSC_0001.xmp");
    XmpWriter::new()
        .write(&xmp, &DevelopSettings::default())
        .expect("xmp written");

    let sidecar = redlnx_catalog::photo_sidecar_path(&photo, &PLACEMENT).expect("sidecar path");
    let asset_dir = mask_asset_dir(&photo, &PLACEMENT).expect("asset dir");
    let store = RasterStore::new();
    let key = store.upload(
        12,
        5,
        quantize((0..12 * 5).map(|i| i as f32 / 59.0).collect()),
    );
    let entry = store.get(&key).expect("uploaded raster");
    write_asset(&asset_dir, key.as_str(), &entry).expect("asset written");
    write_mask_selections(
        &sidecar,
        &[MaskSelectionRecord::new(
            "mask-a".into(),
            key.as_str().into(),
            12,
            5,
            30.0,
        )],
    )
    .expect("selections written");

    let plane = photo_denoise_plane_path(&photo, &PLACEMENT).expect("plane path");
    std::fs::create_dir_all(plane.parent().expect("plane dir")).expect("plane dir");
    std::fs::write(&plane, b"not a real denoised plane").expect("plane stub");

    Shoot { photo }
}

fn input(photo: &Path) -> PlanInput {
    PlanInput {
        asset_id: Uuid::now_v7(),
        photo_path: photo.to_path_buf(),
        content_fingerprint: Some("blake3:deadbeef".to_string()),
    }
}

fn plan(
    photos: &[PlanInput],
    destination: &Path,
    roots: &[PathBuf],
    volume: &DestinationVolume,
) -> FileOpsPlan {
    plan_move(MovePlanRequest {
        photos,
        destination,
        destination_choice: DestinationChoice::Chosen,
        roots,
        placement: &PLACEMENT,
        volume,
    })
    .expect("plan")
}

#[test]
fn a_symlinked_source_is_refused_and_never_followed() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("shoot");
    let destination = root.path().join("destination");
    std::fs::create_dir_all(&destination).expect("destination");
    let shoot = shoot(&source);

    let link = source.join("DSC_0002.NEF");
    std::os::unix::fs::symlink(&shoot.photo, &link).expect("symlink");

    let plan = plan(
        &[input(&link)],
        &destination,
        std::slice::from_ref(&source),
        &DestinationVolume::probe(&destination),
    );

    assert!(plan.photos.is_empty(), "{:?}", plan.photos);
    assert_eq!(
        plan.refusals
            .iter()
            .map(|refusal| refusal.reason.clone())
            .collect::<Vec<_>>(),
        vec![RefusalReason::SourceIsSymlink { path: link }]
    );
}
