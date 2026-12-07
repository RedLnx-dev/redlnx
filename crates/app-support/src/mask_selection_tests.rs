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

use super::*;
use redlnx_catalog::mask_selection_file::write_mask_selections;
use redlnx_common::{CombinedMask, DepthRangeMask, MaskCombinationMode, SkyMask, SubjectMask};
use redlnx_render::operators::masks_semantic::MaskRasterSource;

fn selection_mask(id: &str, skin_tone: f32) -> Mask {
    let mut subject = SubjectMask {
        id: id.to_string(),
        name: "Person 1".to_string(),
        ..SubjectMask::default()
    };
    subject.adjustments.skin_tone = skin_tone;
    Mask::Subject(subject)
}

fn ramp(width: u32, height: u32) -> Vec<f32> {
    let count = (width * height) as usize;
    mask_asset::quantize(
        (0..count)
            .map(|i| i as f32 / (count - 1) as f32)
            .collect::<Vec<_>>(),
    )
}
#[test]
fn a_saved_selection_reopens_onto_the_same_pixels() {
    let folder = tempfile::tempdir().expect("tempdir");
    let photo = folder.path().join("DSC_0001.NEF");
    std::fs::write(&photo, b"raw").expect("photo");
    let placement = CollateralPlacement::BesidePhotos;
    let geometry = "blake3:test-geometry";

    // --- the session that clicks and saves
    let saved_store = RasterStore::new();
    let raster = saved_store.upload(9, 7, ramp(9, 7));
    saved_store.bind_mask("ed17ed00-0000-0000-0000-000000000001", raster.clone());
    saved_store.bind_mask("ed17ed00-0000-0000-0000-000000000002", raster.clone());
    let depth_weights = (0..63).map(|index| index as f32 / 62.0).collect::<Vec<_>>();
    let depth_raster = saved_store.upload(9, 7, depth_weights.clone());
    saved_store.bind_kind_with_geometry(SemanticMaskKind::Depth, depth_raster.clone(), geometry);
    saved_store.bind_mask_with_geometry("depth-stored", depth_raster.clone(), geometry);
    let mut saved = DevelopSettings::default();
    let Mask::Subject(top_level) = selection_mask("ed17ed00-0000-0000-0000-000000000002", 27.0)
    else {
        unreachable!()
    };
    let top_level_id = top_level.id.clone();
    saved.subject_masks.push(top_level);
    saved.masks.push(Mask::Combined(CombinedMask {
        id: "outer".into(),
        mode: MaskCombinationMode::Subtract,
        components: vec![Mask::Combined(CombinedMask {
            id: "inner".into(),
            components: vec![
                selection_mask("ed17ed00-0000-0000-0000-000000000001", 63.0),
                Mask::DepthRange(DepthRangeMask {
                    depth_ref: "depth-stored".into(),
                    ..DepthRangeMask::default()
                }),
            ],
            ..CombinedMask::default()
        })],
        ..CombinedMask::default()
    }));
    assert_eq!(
        persist_owner(
            &photo,
            &placement,
            &saved_store,
            &saved,
            None,
            Some(geometry)
        )
        .expect("persisted"),
        4
    );
    assert!(
        has_persisted_generated_rasters_owner(&photo, &placement, &saved, None, Some(geometry))
            .expect("metadata preflight")
    );

    // --- the reopen: a fresh store, and the mask back from the XMP in the
    // typed slot, exactly as the parser leaves it.
    let reopened_store = RasterStore::new();
    let mut reopened = DevelopSettings::default();
    let mut from_xmp = saved.masks[0].clone();
    if let Mask::Combined(outer) = &mut from_xmp
        && let Mask::Combined(inner) = &mut outer.components[0]
        && let Mask::Subject(subject) = &mut inner.components[0]
    {
        subject.adjustments.skin_tone = 0.0;
    }
    reopened.masks.push(from_xmp);
    let Mask::Subject(from_slot) = selection_mask("ed17ed00-0000-0000-0000-000000000002", 0.0)
    else {
        unreachable!()
    };
    reopened.subject_masks.push(from_slot);

    assert_eq!(
        restore_master_with_geometry(
            &photo,
            &placement,
            &reopened_store,
            &mut reopened,
            Some(geometry)
        )
        .expect("restored"),
        4
    );
    assert!(
        reopened.subject_masks.is_empty(),
        "top-level click must leave the inert XMP slot"
    );
    let Some(Mask::Subject(restored_top_level)) = reopened.masks.get(1) else {
        panic!("top-level click must enter the render list");
    };
    assert_eq!(restored_top_level.adjustments.skin_tone, 27.0);

    let Some(Mask::Combined(outer)) = reopened.masks.first() else {
        panic!("the outer combined mask must retain its position");
    };
    let Some(Mask::Combined(inner)) = outer.components.first() else {
        panic!("the nested combined mask must retain its position");
    };
    let Some(Mask::Subject(restored)) = inner.components.first() else {
        panic!("the selection must remain nested in the render tree");
    };
    assert_eq!((outer.id.as_str(), inner.id.as_str()), ("outer", "inner"));
    assert_eq!(restored.adjustments.skin_tone, 63.0, "amount must survive");

    let (_, before) = saved_store
        .bound_mask_entry("ed17ed00-0000-0000-0000-000000000001")
        .expect("bound before the save");
    let (_, after) = reopened_store
        .bound_mask_entry("ed17ed00-0000-0000-0000-000000000001")
        .expect("bound after the reopen");
    assert_eq!(
        (after.width, after.height),
        (before.width, before.height),
        "the selection must reopen at the same resolution"
    );
    assert_eq!(
        after.weights, before.weights,
        "the reopened mask must select the same pixels"
    );
    let (_, restored_depth) = reopened_store
        .bound_mask_entry("depth-stored")
        .expect("exact depth ref restored");
    assert_eq!(
        restored_depth
            .weights
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        depth_weights
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
    assert!(
        reopened_store
            .kind_binding(SemanticMaskKind::Depth)
            .is_some()
    );

    let owner = Uuid::new_v4();
    assert_eq!(clone_owner(&photo, &placement, None, owner).unwrap(), 4);
    let mut native = saved.clone();
    native.subject_masks[0].adjustments.skin_tone = 15.0;
    if let Mask::Combined(outer) = &mut native.masks[0]
        && let Mask::Combined(inner) = &mut outer.components[0]
        && let Mask::Subject(subject) = &mut inner.components[0]
    {
        subject.adjustments.skin_tone = 15.0;
    }
    let owner_store = RasterStore::new();
    assert_eq!(
        restore_owner(
            &photo,
            &placement,
            &owner_store,
            &mut native,
            Some(owner),
            Some(geometry)
        )
        .unwrap(),
        4
    );
    assert_eq!(
        subject_in_tree(native.masks.last().unwrap(), &top_level_id)
            .unwrap()
            .adjustments
            .skin_tone,
        15.0,
        "native slot amount must not be replaced by current collateral"
    );
    let Mask::Combined(outer) = &native.masks[0] else {
        unreachable!()
    };
    let Mask::Combined(inner) = &outer.components[0] else {
        unreachable!()
    };
    let Mask::Subject(subject) = &inner.components[0] else {
        unreachable!()
    };
    assert_eq!(
        subject.adjustments.skin_tone, 15.0,
        "native historical amounts stay authoritative"
    );
    persist_owner(
        &photo,
        &placement,
        &owner_store,
        &native,
        Some(owner),
        Some(geometry),
    )
    .unwrap();
    let sidecar = photo_sidecar_path(&photo, &placement).unwrap();
    assert_eq!(
        read_mask_selections(&sidecar)
            .unwrap()
            .iter()
            .filter(|record| record.variant_id.is_none())
            .count(),
        4
    );
    assert!(
        !has_persisted_generated_rasters_owner(
            &photo,
            &placement,
            &native,
            Some(owner),
            Some("blake3:new-geometry")
        )
        .unwrap()
    );
    assert_eq!(
        restore_owner(
            &photo,
            &placement,
            &owner_store,
            &mut native,
            Some(owner),
            Some("blake3:new-geometry")
        )
        .unwrap(),
        2
    );
    assert!(owner_store.kind_binding(SemanticMaskKind::Depth).is_none());
    let Mask::Combined(outer) = &native.masks[0] else {
        unreachable!()
    };
    let Mask::Combined(inner) = &outer.components[0] else {
        unreachable!()
    };
    let Mask::DepthRange(depth) = &inner.components[1] else {
        unreachable!()
    };
    assert!(
        depth.depth_ref.is_empty(),
        "mismatched depth must be rebound by the producer"
    );

    let asset_dir = mask_asset_dir(&photo, &placement).expect("asset dir");
    std::fs::remove_file(mask_asset_path_for(
        &asset_dir,
        depth_raster.as_str(),
        MaskAssetEncoding::F32Le,
    ))
    .expect("remove exact depth");
    let missing_store = RasterStore::new();
    let unrelated = missing_store.upload(9, 7, vec![1.0; 63]);
    missing_store.bind_kind(SemanticMaskKind::Depth, unrelated);
    let mut missing_adjustments = saved.clone();
    restore_owner(
        &photo,
        &placement,
        &missing_store,
        &mut missing_adjustments,
        None,
        Some(geometry),
    )
    .expect("a mask problem stays on its mask");
    assert!(
        missing_store
            .unavailable_mask_reason("depth-stored")
            .is_some(),
        "the exact depth reference must reopen unavailable, with its reason"
    );
    assert!(
        missing_store
            .snapshot()
            .raster("depth-stored", SemanticMaskKind::Depth)
            .is_none(),
        "missing exact depth must not fall back to a different map"
    );

    let sidecar = photo_sidecar_path(&photo, &placement).expect("sidecar");
    let mut incomplete = read_mask_selections(&sidecar).expect("records");
    incomplete.retain(|record| record.mask_id != "depth-stored");
    write_mask_selections(&sidecar, &incomplete).expect("partial records");
    assert!(
        !has_persisted_generated_rasters_owner(&photo, &placement, &saved, None, Some(geometry))
            .expect("metadata preflight"),
        "an exact depth reference must be present"
    );
    mask_asset::write_f32_asset(
        &asset_dir,
        depth_raster.as_str(),
        &saved_store.get(&depth_raster).expect("original depth"),
    )
    .expect("restore depth asset");
    let partial_store = RasterStore::new();
    let mut partial_adjustments = saved.clone();
    restore_owner(
        &photo,
        &placement,
        &partial_store,
        &mut partial_adjustments,
        None,
        Some(geometry),
    )
    .expect("a mask problem stays on its mask");
    assert!(
        partial_store
            .unavailable_mask_reason("depth-stored")
            .is_some(),
        "the exact depth reference must reopen unavailable, with its reason"
    );
    assert!(
        partial_store
            .snapshot()
            .raster("depth-stored", SemanticMaskKind::Depth)
            .is_none(),
        "the persisted kind map must not cover a missing exact depth ref"
    );
    for record in &mut incomplete {
        if record.semantic_kind == Some(SemanticRasterKind::Depth) {
            record.asset_encoding = MaskAssetEncoding::Png8;
        }
    }
    write_mask_selections(&sidecar, &incomplete).expect("invalid encoding record");
    let invalid_store = RasterStore::new();
    let mut invalid_adjustments = saved.clone();
    restore_owner(
        &photo,
        &placement,
        &invalid_store,
        &mut invalid_adjustments,
        None,
        Some(geometry),
    )
    .expect("a mask problem stays on its mask");
    assert!(
        invalid_store
            .unavailable_mask_reason("depth-stored")
            .is_some(),
        "the exact depth reference must reopen unavailable, with its reason"
    );
    assert!(
        invalid_store
            .kind_binding(SemanticMaskKind::Depth)
            .is_none()
    );
    saved_store.bind_mask_with_geometry("ed17ed00-0000-0000-0000-000000000001", raster, geometry);
    assert!(validate_required_rasters_for_geometry(&saved_store, &saved, Some(geometry)).is_ok());
    assert!(
        validate_required_rasters_for_geometry(&saved_store, &saved, Some("blake3:new-geometry"))
            .is_err()
    );
}
#[test]
fn an_unavailable_selection_survives_reopen_and_save() {
    let folder = tempfile::tempdir().expect("tempdir");
    let photo = folder.path().join("DSC_0003.NEF");
    std::fs::write(&photo, b"raw").expect("photo");
    let placement = CollateralPlacement::BesidePhotos;
    let (made, other) = ("blake3:geometry-made", "blake3:geometry-other");
    let clicked = "ed17ed00-0000-0000-0000-000000000003";
    let lost = "ed17ed00-0000-0000-0000-000000000004";
    let store = RasterStore::new();
    store.bind_mask_with_geometry(clicked, store.upload(9, 7, ramp(9, 7)), made);
    let lost_raster = store.upload(9, 7, mask_asset::quantize(vec![0.5; 63]));
    store.bind_mask_with_geometry(lost, lost_raster.clone(), made);
    let mut adjustments = DevelopSettings::default();
    adjustments.masks.push(selection_mask(clicked, 10.0));
    adjustments.masks.push(selection_mask(lost, 20.0));
    adjustments.masks.push(Mask::Sky(SkyMask::default()));
    assert_eq!(
        persist_owner(&photo, &placement, &store, &adjustments, None, Some(made))
            .expect("a sky still being produced does not block the save"),
        2
    );
    let asset_dir = mask_asset_dir(&photo, &placement).expect("asset dir");
    std::fs::remove_file(mask_asset_path_for(
        &asset_dir,
        lost_raster.as_str(),
        MaskAssetEncoding::Png8,
    ))
    .expect("remove one asset");

    let reopened = RasterStore::new();
    reopened.bind_kind(
        SemanticMaskKind::Subject,
        reopened.upload(9, 7, vec![1.0; 63]),
    );
    let mut edit = adjustments.clone();
    restore_owner(&photo, &placement, &reopened, &mut edit, None, Some(other))
        .expect("a mask problem never keeps the photo closed");
    assert_eq!(
        reopened.unavailable_mask_reason(clicked).as_deref(),
        Some(GEOMETRY_CHANGED)
    );
    assert!(reopened.unavailable_mask_reason(lost).is_some());
    let snapshot = reopened.snapshot();
    for id in [clicked, lost] {
        assert!(
            snapshot.raster(id, SemanticMaskKind::Subject).is_none(),
            "an unavailable selection applies nothing, never the editorial Subject"
        );
    }
    assert!(require_resolved_exact_masks(&reopened, &edit).is_err());

    persist_owner(&photo, &placement, &reopened, &edit, None, Some(other))
        .expect("saving with unavailable selections");
    assert!(reopened.restore_held_mask(clicked, made));
    let back = RasterStore::new();
    let mut edit_back = adjustments.clone();
    restore_owner(&photo, &placement, &back, &mut edit_back, None, Some(made))
        .expect("reopen on the original geometry");
    let (_, entry) = back
        .bound_mask_entry(clicked)
        .expect("the held selection was saved with its own geometry");
    assert_eq!(entry.weights, ramp(9, 7));
    assert!(
        back.unavailable_mask_reason(lost).is_some(),
        "a missing asset stays unavailable rather than silently dropped"
    );
    let sidecar = photo_sidecar_path(&photo, &placement).expect("sidecar");
    assert!(
        read_mask_selections(&sidecar)
            .expect("records")
            .iter()
            .any(|record| record.mask_id == lost),
        "the save keeps the record of a selection it could not resolve"
    );
}
