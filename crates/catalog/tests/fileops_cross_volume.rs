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

//! Goldens of a move that crosses a volume.
//!
//! `fs::rename` cannot cross one, so the bytes are copied and the sources are
//! erased afterwards. These lock the two orderings whose failure is silent: a
//! source erased before the catalog points at the copy, and a resume that
//! copies a file a killed run had already delivered.
//!
//! The other volume arrives as data (`DestinationVolume.key`), never as a
//! second filesystem, so the goldens need no particular mount.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use redlnx_catalog::collateral_path::mask_asset_dir;
use redlnx_catalog::mask_selection_file::{MaskSelectionRecord, write_mask_selections};
use redlnx_catalog::{
    CarryOps, CollateralKind, CollateralPlacement, DestinationChoice, DestinationVolume, FileOp,
    FileOpJournal, FileOpPhase, FileOpsPlan, MovePlanRequest, PlanInput, collaterals_of,
    discard_carried_sources, discard_undone_sources, mark_phase, mark_undo_catalog_done,
    move_planned_files, photo_sidecar_path, plan_move, read_journal, resume_move, undo_moved_files,
    write_journal,
};
use redlnx_common::DevelopSettings;
use redlnx_core::content_identity::{copy_verified, fingerprint_file, fingerprint_file_tagged};
use redlnx_engine::mask_asset::{quantize, write_asset};
use redlnx_engine::raster_store::RasterStore;
use redlnx_xmp::XmpWriter;
use uuid::Uuid;
struct Bin {
    dir: PathBuf,
    taken: RefCell<Vec<PathBuf>>,
}

impl Bin {
    fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            taken: RefCell::new(Vec::new()),
        }
    }

    fn take(&self, path: &Path) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|error| error.to_string())?;
        let name = path.file_name().ok_or("path has no name")?;
        std::fs::rename(path, self.dir.join(name)).map_err(|error| error.to_string())?;
        self.taken.borrow_mut().push(path.to_path_buf());
        Ok(())
    }
}

fn copy(source: &Path, target: &Path, expected: Option<&[u8]>) -> Result<(), String> {
    copy_verified(source, target, expected).map(|_| ())
}
fn photo_with_collaterals(folder: &Path, stem: &str, placement: &CollateralPlacement) -> PathBuf {
    std::fs::create_dir_all(folder).expect("folder");
    let photo = folder.join(format!("{stem}.NEF"));
    std::fs::write(&photo, format!("raw bytes of {stem}").repeat(64)).expect("photo");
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
fn crossing_plan(
    photo: &Path,
    destination: &Path,
    roots: &[PathBuf],
    placement: &CollateralPlacement,
    available_bytes: Option<u64>,
) -> FileOpsPlan {
    let plan = plan_move(MovePlanRequest {
        photos: &[PlanInput {
            asset_id: Uuid::now_v7(),
            photo_path: photo.to_path_buf(),
            content_fingerprint: Some(fingerprint_file_tagged(photo).expect("fingerprint")),
        }],
        destination,
        destination_choice: DestinationChoice::Chosen,
        roots,
        placement,
        volume: &DestinationVolume {
            key: "dev:another-disk".to_string(),
            available_bytes,
        },
    })
    .expect("plan");
    assert!(plan.refusals.is_empty(), "{:?}", plan.refusals);
    assert!(!plan.photos[0].same_volume, "the plan calls this a rename");
    plan
}

fn target_of(journal: &FileOpJournal, kind: CollateralKind) -> PathBuf {
    journal.photos[0]
        .files
        .iter()
        .find(|file| file.kind == kind)
        .expect("carried file of that kind")
        .target
        .clone()
}
#[test]
fn an_interrupted_crossing_resumes_without_a_duplicate_or_an_orphan_part_file() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let source = root.path().join("Shoot");
    let destination = root.path().join("Archive");
    let photo = photo_with_collaterals(&source, "DSC_0001", &placement);
    let bin = Bin::new(root.path().join("bin"));
    let ops = CarryOps {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        progress: &|_, _| {},
        copy: &copy,
        trash: &|path| bin.take(path),
    };

    let plan = crossing_plan(
        &photo,
        &destination,
        std::slice::from_ref(&source),
        &placement,
        Some(1 << 30),
    );
    let carried = move_planned_files(&plan, FileOp::Move, &journal_dir, &ops).expect("carry");

    // Rewind to what a kill leaves: the photo and its XMP are across, the
    // sidecar never finished and left its part file, and the journal — the only
    // thing a resume can read — still says nothing was done.
    let sidecar_target = target_of(&carried.journal, CollateralKind::Sidecar);
    let orphan = sidecar_target.with_file_name(format!(
        ".{}.redlnx-part",
        sidecar_target.file_name().unwrap().to_string_lossy()
    ));
    std::fs::remove_file(&sidecar_target).expect("undo the sidecar copy");
    std::fs::write(&orphan, b"half a sidecar").expect("orphan part file");
    let mut killed = carried.journal.clone();
    killed.photos[0].phase = FileOpPhase::Planned;
    write_journal(&journal_dir, &killed).expect("rewind the journal");

    let from_disk = read_journal(&journal_dir, killed.op_id).expect("journal on disk");
    assert!(
        from_disk.photos[0].crossed_volume,
        "the journal on disk forgot the crossing"
    );
    let resumed = resume_move(&from_disk, &journal_dir, Some(1 << 30), &ops).expect("resume");

    let moved = destination.join("DSC_0001.NEF");
    assert_eq!(resumed.journal.photos[0].phase, FileOpPhase::FilesDone);
    assert!(
        all_collaterals_present(&moved, &placement),
        "the resume did not finish the crossing"
    );
    assert!(!orphan.exists(), "the orphan part file survived the resume");
    assert_eq!(
        fingerprint_file(&moved).expect("hash"),
        fingerprint_file(&photo).expect("hash"),
        "the photo across is not the photo here"
    );
    let landed: Vec<_> = std::fs::read_dir(&destination)
        .expect("destination")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(
        landed.len(),
        3,
        "the resume wrote something twice: {landed:?}"
    );
}
#[test]
fn undoing_a_committed_crossing_copies_the_photo_back_and_drops_the_copy() {
    let placement = CollateralPlacement::BesidePhotos;
    let root = tempfile::tempdir().expect("tempdir");
    let journal_dir = root.path().join("journal");
    let source = root.path().join("Shoot");
    let destination = root.path().join("Archive");
    let photo = photo_with_collaterals(&source, "DSC_0001", &placement);
    let bin = Bin::new(root.path().join("bin"));
    let ops = CarryOps {
        source_disposal: Default::default(),
        transfer_mode: Default::default(),
        progress: &|_, _| {},
        copy: &copy,
        trash: &|path| bin.take(path),
    };

    let plan = crossing_plan(
        &photo,
        &destination,
        std::slice::from_ref(&source),
        &placement,
        Some(1 << 30),
    );
    let mut journal = move_planned_files(&plan, FileOp::Move, &journal_dir, &ops)
        .expect("carry")
        .journal;
    mark_phase(&mut journal, FileOpPhase::CatalogDone, &journal_dir).expect("catalog done");
    discard_carried_sources(&mut journal, &journal_dir, &ops).expect("discard");
    mark_phase(&mut journal, FileOpPhase::Committed, &journal_dir).expect("committed");
    assert!(!photo.exists(), "precondition: the source is gone");

    let mut undone = undo_moved_files(&journal, &journal_dir, &ops).expect("undo");
    assert_eq!(undone.photos[0].phase, FileOpPhase::UndoFilesDone);
    assert!(
        destination.join("DSC_0001.NEF").exists(),
        "undo erased the catalog's current file"
    );
    assert_eq!(
        discard_undone_sources(&mut undone, &journal_dir, &ops)
            .unwrap()
            .files,
        0
    );
    mark_undo_catalog_done(&mut undone, &journal_dir).unwrap();
    discard_undone_sources(&mut undone, &journal_dir, &ops).unwrap();

    assert_eq!(undone.photos[0].phase, FileOpPhase::RolledBack);
    assert!(
        all_collaterals_present(&photo, &placement),
        "the undo did not bring every collateral back: {:?}",
        collaterals_of(&photo, &placement).expect("resolve")
    );
    assert!(
        !destination.join("DSC_0001.NEF").exists(),
        "the copy is still at the destination"
    );
    assert!(
        !destination.join("DSC_0001.xmp").exists(),
        "the copied XMP is still at the destination"
    );
}
