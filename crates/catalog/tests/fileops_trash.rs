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

//! Goldens of the delete.
//!
//! Three ways it can lose work without raising anything, and each one is closed
//! here: leaving a photo's sidecars on disk once its bytes are gone, erasing
//! permanently after the trash turned out to be unavailable, and taking a mask
//! raster away from a photo that stays. The fourth is the purge's filter on
//! where an item came from — the only thing standing between the auto-purge and
//! documents that are not ours.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::mask_asset_dir;
use redlnx_catalog::mask_selection_file::{MaskSelectionRecord, write_mask_selections};
use redlnx_catalog::{
    CollateralPlacement, DeleteMode, DeletePlan, FileOpPhase, PlanInput, collaterals_of,
    delete_planned, erased_assets, photo_sidecar_path, plan_delete,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::mask_asset::{quantize, write_asset};
use redlnx_engine::raster_store::RasterStore;
use redlnx_xmp::XmpWriter;
use uuid::Uuid;
fn photo_with_collaterals(
    folder: &Path,
    stem: &str,
    placement: &CollateralPlacement,
    raster_key: &str,
) -> PathBuf {
    std::fs::create_dir_all(folder).expect("folder");
    let photo = folder.join(format!("{stem}.NEF"));
    std::fs::write(&photo, b"not a real raw").expect("photo");
    XmpWriter::new()
        .write(
            &folder.join(format!("{stem}.xmp")),
            &DevelopSettings::default(),
        )
        .expect("xmp");
    write_mask_selections(
        &photo_sidecar_path(&photo, placement).expect("sidecar path"),
        &[MaskSelectionRecord::new(
            format!("{stem}-mask"),
            raster_key.to_string(),
            8,
            4,
            12.0,
        )],
    )
    .expect("selections");
    photo
}
fn shared_raster(folder: &Path, placement: &CollateralPlacement) -> String {
    let photo = folder.join("anchor.NEF");
    let asset_dir = mask_asset_dir(&photo, placement).expect("asset dir");
    let store = RasterStore::new();
    let key = store.upload(8, 4, quantize((0..32).map(|i| i as f32 / 31.0).collect()));
    let entry = store.get(&key).expect("raster");
    write_asset(&asset_dir, key.as_str(), &entry).expect("raster written");
    key.as_str().to_string()
}

fn plan_for(photos: &[&Path], placement: &CollateralPlacement) -> DeletePlan {
    let inputs: Vec<PlanInput> = photos
        .iter()
        .map(|photo| PlanInput {
            asset_id: Uuid::now_v7(),
            photo_path: photo.to_path_buf(),
            content_fingerprint: Some("blake3:deadbeef".to_string()),
        })
        .collect();
    plan_delete(&inputs, placement).expect("plan")
}

fn resolved_paths(photo: &Path, placement: &CollateralPlacement) -> Vec<PathBuf> {
    collaterals_of(photo, placement)
        .expect("resolve collaterals")
        .into_iter()
        .map(|collateral| collateral.path)
        .collect()
}
#[test]
fn a_deleted_photo_takes_every_collateral_and_frees_exactly_what_the_plan_promised() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let shoot = root.path().join("2026-08-09 Shoot");
    let key = {
        std::fs::create_dir_all(&shoot).expect("shoot");
        shared_raster(&shoot, &placement)
    };
    let photo = photo_with_collaterals(&shoot, "DSC_0001", &placement, &key);
    let expected = resolved_paths(&photo, &placement);
    assert_eq!(expected.len(), 4, "fixture: {expected:?}");

    let plan = plan_for(&[&photo], &placement);
    let sent = RefCell::new(Vec::new());
    let outcome = delete_planned(&plan, DeleteMode::Trash, &journal_dir, |path| {
        sent.borrow_mut().push(path.to_path_buf());
        std::fs::remove_file(path).map_err(|error| error.to_string())
    })
    .expect("delete");

    assert_eq!(outcome.stopped, None);
    assert_eq!(
        sent.borrow().len(),
        expected.len(),
        "not every collateral was sent: {:?}",
        sent.borrow()
    );
    for path in &expected {
        assert!(
            sent.borrow().contains(path),
            "{} was left behind",
            path.display()
        );
        assert!(!path.exists(), "{} is still on disk", path.display());
    }
    assert_eq!(
        outcome.freed_bytes, plan.totals.bytes,
        "the dialog's number and what left disagree"
    );
    assert_eq!(outcome.journal.photos[0].phase, FileOpPhase::FilesDone);
    assert_eq!(erased_assets(&outcome.journal).len(), 1);
}
#[test]
fn a_volume_with_no_trash_refuses_and_leaves_every_file_where_it_is() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let shoot = root.path().join("Shoot");
    std::fs::create_dir_all(&shoot).expect("shoot");
    let key = shared_raster(&shoot, &placement);
    let photo = photo_with_collaterals(&shoot, "DSC_0001", &placement, &key);

    let plan = plan_for(&[&photo], &placement);
    let outcome = delete_planned(&plan, DeleteMode::Trash, &journal_dir, |_| {
        Err("no recycle bin on this volume".to_string())
    })
    .expect("delete");

    let stopped = outcome.stopped.expect("the refusal was not reported");
    assert_eq!(stopped.path, photo);
    assert!(stopped.reason.contains("recycle bin"));
    assert_eq!(outcome.deleted_files, 0);
    assert_eq!(outcome.freed_bytes, 0);
    for path in resolved_paths(&photo, &placement) {
        assert!(
            path.exists(),
            "{} was erased after the trash refused",
            path.display()
        );
    }
    assert!(
        erased_assets(&outcome.journal).is_empty(),
        "a row would have been dropped for files that are still on disk"
    );
}
