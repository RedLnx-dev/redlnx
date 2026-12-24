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
use crate::tauri_commands::checkpoint_slots::{CheckpointSlot, TonescaleCheckpointSlot};

#[test]
fn nr_export_uses_the_photos_saved_instruction() {
    let (mut session, _) = session_all_slots(0);
    session.denoise_strength = 1.0;
    let mut adjustments = DevelopSettings::default();
    assert_eq!(session.export_denoise_strength(&adjustments), 0.0);
    for model in [
        redlnx_common::AiDenoiseModel::TreeNet,
        redlnx_common::AiDenoiseModel::Ansel,
        redlnx_common::AiDenoiseModel::RawNind,
    ] {
        adjustments.ai_denoise.model = model;
        adjustments.ai_denoise.enabled = true;
        adjustments.ai_denoise.strength = 35.0;
        assert_eq!(session.export_denoise_strength(&adjustments), 0.35);
    }
}

#[test]
fn changing_saved_denoise_model_rejects_an_old_preview_base() {
    let (session, _) = session_all_slots(0);
    let mut base = session.preview_base.as_ref().unwrap().as_ref().clone();
    base.denoise_strength = 0.35;
    base.denoise_model = Some(redlnx_common::AiDenoiseModel::TreeNet);
    let mut adjustments = DevelopSettings {
        hl_recon_mode: base.hl_recon_mode,
        ..Default::default()
    };
    adjustments
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = base.raw_auto_ca;
    adjustments.ai_denoise.model = redlnx_common::AiDenoiseModel::TreeNet;
    let tree =
        super::super::base_identity::BakedIdentity::resolve(&session.frame, &adjustments, 0.35);
    assert!(tree.matches(&base));
    adjustments.ai_denoise.model = redlnx_common::AiDenoiseModel::Ansel;
    let ansel =
        super::super::base_identity::BakedIdentity::resolve(&session.frame, &adjustments, 0.35);
    assert!(!ansel.matches(&base));
}

// ---- session-cache RAM budget (audit risorse #1) --------------------

fn synthetic_frame(w: usize, h: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(w * h * 3);
    for _ in 0..w * h {
        rgb.extend_from_slice(&[0.2, 0.3, 0.4]);
    }
    RawLinearFrame::new_synthetic_for_test(
        w,
        h,
        rgb,
        [
            [0.4124, 0.3576, 0.1805, 0.0],
            [0.2126, 0.7152, 0.0722, 0.0],
            [0.0193, 0.1192, 0.9505, 0.0],
        ],
        [2.0, 1.0, 1.5, 1.0],
        "TestCam",
    )
}
pub(in crate::tauri_commands) fn session_all_slots(budget: usize) -> (EditSession, usize) {
    let frame = synthetic_frame(64, 48);
    let ctx = RenderContext {
        iso: None,
        camera_make: None,
        camera_model: None,
        exif_orientation: Some(1),
        max_dimension: None,
        denoise: false,
        lens_profile: None,
        denoise_plane: None,
        nr_plan: None,
        nr_model: None,
        source_path: None,
    };
    let base = redlnx_render::prepare_preview_base(&frame, &ctx).expect("base");
    let s = base.image.resident_bytes();
    let slots = |max_dim: u32| {
        let mut slots = CheckpointSlots::default();
        slots.insert(
            max_dim,
            CheckpointSlot {
                params_hash: 0,
                checkpoint: redlnx_render::preview::PreviewCheckpoint::from_host(
                    base.image.to_host().expect("host base"),
                ),
            },
        );
        slots
    };
    let tonescale = {
        let mut slots = TonescaleCheckpointSlots::default();
        slots.insert(
            64,
            TonescaleCheckpointSlot {
                params_hash: 0,
                checkpoint: redlnx_render::preview::PreviewCheckpoint::from_host(
                    base.image.to_host().expect("host base"),
                ),
                local_curves: None,
                analysis: None,
                #[cfg(feature = "gpu")]
                device_twin: None,
            },
        );
        slots
    };
    let session = EditSession {
        session_id: next_edit_session_id(),
        checkpoint_context_revision: 0,
        photo_path: PathBuf::from("test.raf"),
        frame: std::sync::Arc::new(frame),
        active_dcp_path: None,
        exif_orientation: Some(1),
        exif: redlnx_common::ExifMetadata::default(),
        image_aspect: 64.0 / 48.0,
        xmp_loaded: false,
        xmp_load_error: None,
        xmp_adjustments: DevelopSettings::default(),
        xmp_render_version: None,
        base_adjustments: DevelopSettings::default(),
        initial_provisional_pending: false,
        preview_base: Some(std::sync::Arc::new(base.clone())),
        denoise_strength: 0.0,
        denoise_held: None,
        denoise_planes: Default::default(),
        bayer_source_decode_count: 0,
        current_base_max_dim: Some(64),
        derived_bases: {
            let mut derived = DerivedBases::default();
            derived.insert(48, std::sync::Arc::new(base.clone()));
            derived
        },
        scene_key: None,
        phase_key: None,
        job_scores: Default::default(),
        checkpoint: slots(64),
        economic: slots(64),
        tonescale,
        settled_display: None,
        compare_baseline: None,
        #[cfg(not(feature = "gpu"))]
        look_thumb_develop: None,
        preview_dirty: false,
        preview_settled: false,
        catalog_develop: false,
        sharpening_native: Default::default(),
        checkpoint_warm_wanted: false,
        lens_profile: None,
        raster_store: std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new()),
        active_mask_owner: None,
        mask_source_fingerprint: Default::default(),
        mask_producer_status: std::sync::Arc::new(std::sync::Mutex::new(
            MaskProducerStatus::NotStarted,
        )),
        sky_producer_status: std::sync::Arc::new(std::sync::Mutex::new(
            MaskProducerStatus::NotStarted,
        )),
        depth_producer_status: std::sync::Arc::new(std::sync::Mutex::new(
            MaskProducerStatus::NotStarted,
        )),
        depth_lens: Default::default(),
        cache_budget_bytes: budget,
        edit_cost: EditCostTrail::default(),
        point_color_source: None,
    };
    (session, s)
}

#[test]
fn replaced_session_rejects_save_commit() {
    let (mut first, _) = session_all_slots(0);
    first.session_id = 100;
    let state = ManualEditState(Mutex::new(Some(first)));

    let (mut replacement, _) = session_all_slots(0);
    replacement.session_id = 101;
    replacement.xmp_adjustments.exposure = 0.25;
    *state.0.lock().unwrap() = Some(replacement);

    let saved = DevelopSettings {
        exposure: 1.5,
        ..Default::default()
    };
    assert!(!commit_xmp_save(&state, 100, saved, None));

    let guard = state.0.lock().unwrap();
    let current = guard.as_ref().unwrap();
    assert_eq!(current.session_id, 101);
    assert_eq!(current.xmp_adjustments.exposure, 0.25);
}

#[test]
fn invalid_xmp_blocks_save_snapshot() {
    let (mut session, _) = session_all_slots(0);
    session.xmp_load_error = Some("malformed XML".to_string());
    let state = ManualEditState(Mutex::new(Some(session)));

    let error = snapshot_xmp_save(&state)
        .err()
        .expect("invalid XMP must block save");
    assert!(error.contains("cannot save XMP"));
    assert!(error.contains("malformed XML"));
}

#[test]
fn autosave_flush_round_trips_session_adjustments_through_shared_xmp_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let photo_path = dir.path().join("photo.raf");
    let (mut session, _) = session_all_slots(0);
    session.photo_path = photo_path.clone();
    let state = ManualEditState(Mutex::new(Some(session)));
    let snapshot = snapshot_xmp_save(&state).expect("snapshot");
    let adjustments = DevelopSettings {
        exposure: 1.25,
        contrast: 18,
        ..Default::default()
    };

    let xmp_path = write_xmp_sidecar(
        &snapshot.photo_path,
        &adjustments,
        &snapshot.baseline,
        Some(redlnx_common::RENDER_VERSION),
    )
    .expect("flush");
    assert!(commit_xmp_save(
        &state,
        snapshot.session_id,
        adjustments,
        Some(redlnx_common::RENDER_VERSION)
    ));
    let reread = redlnx_xmp::parse_xmp(&xmp_path).expect("reread sidecar");
    let guard = state.0.lock().expect("session");
    let saved = &guard.as_ref().expect("open session").xmp_adjustments;

    assert_eq!(reread.exposure, saved.exposure);
    assert_eq!(reread.contrast, saved.contrast);
}
