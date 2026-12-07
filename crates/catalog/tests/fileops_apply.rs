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

//! Goldens of the file operation that writes.
//!
//! Invariant: after the operation the app still finds every file the photo
//! owns. Each trap below breaks that without losing a byte and without raising
//! an error.

use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::mask_asset_dir;
use redlnx_catalog::mask_selection_file::{MaskSelectionRecord, write_mask_selections};
use redlnx_catalog::{
    CarryOps, CollateralPlacement, DestinationChoice, DestinationVolume, FileOp, FileOpPhase,
    FileOpsPlan, MovePlanRequest, PlanInput, collaterals_of, journal_path, move_planned_files,
    photo_sidecar_path, plan_move, read_journal, undo_moved_files,
};
use redlnx_common::DevelopSettings;
use redlnx_engine::mask_asset::{quantize, write_asset};
use redlnx_engine::raster_store::RasterStore;
use redlnx_xmp::XmpWriter;
use uuid::Uuid;
fn never_copies(_: &Path, _: &Path, _: Option<&[u8]>) -> Result<(), String> {
    unreachable!("a same-volume carry copied a file")
}

fn never_discards(_: &Path) -> Result<(), String> {
    unreachable!("a same-volume carry discarded a source")
}

fn rename_ops<'a>() -> CarryOps<'a> {
    CarryOps {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        progress: &|_, _| {},
        copy: &never_copies,
        trash: &never_discards,
    }
}

fn photo_with_collaterals(folder: &Path, stem: &str, placement: &CollateralPlacement) -> PathBuf {
    std::fs::create_dir_all(folder).expect("folder");
    let photo = folder.join(format!("{stem}.NEF"));
    std::fs::write(&photo, b"not a real raw").expect("photo");
    XmpWriter::new()
        .write(
            &folder.join(format!("{stem}.xmp")),
            &DevelopSettings::default(),
        )
        .expect("xmp");

    let sidecar = photo_sidecar_path(&photo, placement).expect("sidecar path");
    let asset_dir = mask_asset_dir(&photo, placement).expect("asset dir");
    let store = RasterStore::new();
    let key = store.upload(8, 4, quantize((0..32).map(|i| i as f32 / 31.0).collect()));
    let entry = store.get(&key).expect("raster");
    write_asset(&asset_dir, key.as_str(), &entry).expect("raster written");
    write_mask_selections(
        &sidecar,
        &[MaskSelectionRecord::new(
            format!("{stem}-mask"),
            key.as_str().into(),
            8,
            4,
            12.0,
        )],
    )
    .expect("selections");
    photo
}
fn all_collaterals_present(photo: &Path, placement: &CollateralPlacement) -> bool {
    collaterals_of(photo, placement)
        .expect("resolve collaterals")
        .iter()
        .all(|collateral| collateral.exists)
}

fn plan_for(
    photos: &[&Path],
    destination: &Path,
    roots: &[PathBuf],
    placement: &CollateralPlacement,
) -> FileOpsPlan {
    let inputs: Vec<PlanInput> = photos
        .iter()
        .map(|photo| PlanInput {
            asset_id: Uuid::now_v7(),
            photo_path: photo.to_path_buf(),
            content_fingerprint: Some("blake3:deadbeef".to_string()),
        })
        .collect();
    plan_move(MovePlanRequest {
        photos: &inputs,
        destination,
        destination_choice: DestinationChoice::Chosen,
        roots,
        placement,
        volume: &DestinationVolume::probe(destination),
    })
    .expect("plan")
}

#[test]
fn a_moved_photo_keeps_every_collateral_and_an_undo_puts_them_all_back() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let source = root.path().join("2026-08-09 Shoot");
    let destination = root.path().join("2026 Archive");
    std::fs::create_dir_all(&destination).expect("destination");
    let photo = photo_with_collaterals(&source, "DSC_0001", &placement);

    let plan = plan_for(
        &[&photo],
        &destination,
        std::slice::from_ref(&source),
        &placement,
    );
    let outcome =
        move_planned_files(&plan, FileOp::Move, &journal_dir, &rename_ops()).expect("move");

    assert!(outcome.refused.is_empty(), "{:?}", outcome.refused);
    let moved = destination.join("DSC_0001.NEF");
    assert!(moved.is_file(), "the photo itself did not arrive");
    assert!(
        all_collaterals_present(&moved, &placement),
        "a collateral did not follow the photo: {:?}",
        collaterals_of(&moved, &placement).expect("resolve")
    );
    assert_eq!(outcome.journal.photos[0].phase, FileOpPhase::FilesDone);

    let undone = undo_moved_files(&outcome.journal, &journal_dir, &rename_ops()).expect("undo");
    assert_eq!(undone.photos[0].phase, FileOpPhase::RolledBack);
    assert!(
        all_collaterals_present(&photo, &placement),
        "the undo did not restore every collateral"
    );
    assert!(!moved.exists(), "the photo is still at the destination");
}
#[test]
fn an_interrupted_run_leaves_a_journal_that_says_which_photo_died() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let source = root.path().join("Shoot");
    let destination = root.path().join("Archive");
    std::fs::create_dir_all(&destination).expect("destination");
    let first = photo_with_collaterals(&source, "DSC_0001", &placement);
    let second = photo_with_collaterals(&source, "DSC_0002", &placement);

    let plan = plan_for(
        &[&first, &second],
        &destination,
        std::slice::from_ref(&source),
        &placement,
    );
    // The photo goes out from under the run, exactly as a kill would leave it.
    std::fs::remove_file(&second).expect("remove the second photo");

    let outcome =
        move_planned_files(&plan, FileOp::Move, &journal_dir, &rename_ops()).expect("move");

    let on_disk = read_journal(&journal_dir, outcome.journal.op_id).expect("journal on disk");
    assert!(
        journal_path(&journal_dir, outcome.journal.op_id).is_file(),
        "no journal was written"
    );
    let died: Vec<_> = on_disk
        .photos
        .iter()
        .filter(|record| record.phase == FileOpPhase::Failed)
        .collect();
    assert_eq!(died.len(), 1, "{:?}", on_disk.photos);
    assert_eq!(died[0].source, second);
    assert!(died[0].error.is_some(), "the failure has no reason");

    // The photo that failed part-way is back where it started: its XMP and
    // sidecar were not left at the destination without it.
    assert!(
        !destination.join("DSC_0002.xmp").exists(),
        "a collateral of the failed photo was left at the destination"
    );
    assert!(
        all_collaterals_present(&destination.join("DSC_0001.NEF"), &placement),
        "the photo that succeeded is incomplete"
    );
}
