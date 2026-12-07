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

fn adjusted(exposure: f32, contrast: i32) -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.exposure = exposure;
    adj.contrast = contrast;
    adj
}

fn input(untouched: bool, adjustments: DevelopSettings, scope: &str) -> ProvenanceInput {
    input_ts(
        if untouched {
            TouchState::Untouched
        } else {
            TouchState::Adjusted
        },
        adjustments,
        scope,
    )
}

fn input_ts(touch_state: TouchState, adjustments: DevelopSettings, scope: &str) -> ProvenanceInput {
    ProvenanceInput {
        touch_state,
        adjustments,
        scope_key: Some(scope.to_string()),
    }
}

/// Synthetic adaptive-profile fixture: a developed photo whose camera
/// profile name is the adaptive-profile marker.
fn adaptive_input(profile_name: &str, scope: &str) -> ProvenanceInput {
    let mut adj = adjusted(0.5, 10);
    adj.camera_profile = CameraProfile::Custom(profile_name.to_string());
    input(false, adj, scope)
}

/// A bridge-applied photo: a style's write on every lever, none moved since,
/// classifies as non-user — zero weight, excluded from training, never seeds
/// a bulk group.
fn bridge_applied_input(scope: &str) -> ProvenanceInput {
    let mut adj = adjusted(0.5, 10);
    let by = redlnx_common::Writer::Style {
        pack_id: "pack-wedding-airy".to_string(),
        pack_hash: "blake3:deadbeef".to_string(),
        model_id: "00000000-0000-0000-0000-000000000000".to_string(),
        seam_version: "lr-native-v0".to_string(),
        confidence: 0.9,
    };
    crate::develop_record::stamp(&mut adj, by, |_| true);
    input(false, adj, scope)
}

#[test]
fn bridge_applied_is_classified_non_user_and_excluded() {
    // A bulk group of real edits (identical sliders) + one bridge-applied
    // photo with the SAME sliders: it must classify as BridgeApplied, not
    // join (or inflate) the preset-bulk group.
    let mut inputs: Vec<ProvenanceInput> = (0..PRESET_BULK_MIN_GROUP_SIZE)
        .map(|_| input(false, adjusted(0.5, 10), "shoot-a"))
        .collect();
    inputs.push(bridge_applied_input("shoot-a"));

    let provenance = detect_provenance(&inputs);
    assert_eq!(
        provenance[PRESET_BULK_MIN_GROUP_SIZE],
        EditProvenance::BridgeApplied
    );
    assert_eq!(EditProvenance::BridgeApplied.response_weight(), 0.0);
    match &provenance[0] {
        EditProvenance::PresetBulk { group_size, .. } => {
            assert_eq!(*group_size, PRESET_BULK_MIN_GROUP_SIZE)
        }
        other => panic!("expected PresetBulk, got {other:?}"),
    }

    // weigh_samples reports it and zeroes its weight …
    let touch_times = vec![None; inputs.len()];
    let weighting = weigh_samples(&inputs, &touch_times, 0, DEFAULT_RECENCY_HALF_LIFE_DAYS);
    assert_eq!(weighting.excluded_bridge_applied, 1);
    assert_eq!(*weighting.weights.last().unwrap(), 0.0);

    // … and the training filter drops it (the anti-ouroboros gate).
    let samples: Vec<TrainingSample> = weighting
        .provenance
        .iter()
        .zip(weighting.weights.iter())
        .map(|(p, w)| {
            TrainingSample::new(vec![0.5f32; 4], DevelopSettings::default(), None)
                .with_provenance(p.clone())
                .with_sample_weight(*w)
        })
        .collect();
    let kept = filter_samples_by_provenance(&samples);
    assert!(
        !kept
            .iter()
            .any(|s| matches!(s.provenance, Some(EditProvenance::BridgeApplied)))
    );
    assert!(kept.is_empty());
}

fn plan_input(
    image_id: i64,
    touch_state: TouchState,
    adjustments: DevelopSettings,
    scope: &str,
) -> ProvenancePlanInput {
    ProvenancePlanInput {
        provenance: input_ts(touch_state, adjustments, scope),
        identity: ProvenanceIdentity {
            image_id,
            raw_path: Some(format!("/photos/{image_id:04}.raw")),
            copy_identity: None,
        },
    }
}

#[test]
fn plan_collapses_600_bulk_members_into_look_only_representative() {
    let inputs: Vec<_> = (0..600)
        .rev()
        .map(|image_id| plan_input(image_id, TouchState::Adjusted, adjusted(0.5, 10), "shoot-a"))
        .collect();
    let plan = plan_provenance(&inputs);

    assert_eq!(plan.preset_bulk_groups.len(), 1);
    assert_eq!(plan.preset_bulk_members, 600);
    assert_eq!(plan.collapsed_members, 599);
    assert_eq!(plan.look_deep_indices.len(), 1);
    assert!(plan.response_indices.is_empty());
    let representative = plan.preset_bulk_groups[0].representative_index;
    assert_eq!(inputs[representative].identity.image_id, 0);
}

#[test]
fn bulk_only_has_no_response_model_and_individuals_train_without_bulk() {
    let bulk_provenance = EditProvenance::PresetBulk {
        group_id: 7,
        group_size: 600,
    };
    let mut samples: Vec<TrainingSample> = (0..600)
        .map(|_| {
            TrainingSample::new(vec![0.0, 0.0, 0.0, 0.0], adjusted(0.5, 10), None)
                .with_provenance(bulk_provenance.clone())
                .with_sample_weight(0.0)
        })
        .collect();
    assert!(crate::adaptive_model::train_adaptive_model(&samples).is_none());

    samples.extend((0..24).map(|index| {
        TrainingSample::new(
            vec![index as f32 / 24.0, 0.2, 0.4, 0.6],
            adjusted(index as f32 / 20.0, index),
            None,
        )
        .with_provenance(EditProvenance::Adjusted {
            delta_from_preset: None,
        })
        .with_sample_weight(1.0)
    }));
    let response = filter_samples_by_provenance(&samples);
    assert_eq!(response.len(), 24);
    assert!(
        response
            .iter()
            .all(|sample| matches!(sample.provenance, Some(EditProvenance::Adjusted { .. })))
    );
    assert!(crate::adaptive_model::train_adaptive_model(&samples).is_some());
}

#[test]
fn weigh_samples_counts_and_filter_drops_adaptive_profile() {
    let inputs = vec![
        input(false, adjusted(1.5, 30), "shoot-a"), // real individual edit
        adaptive_input("Adobe Adaptive", "shoot-a"),
        adaptive_input("adobe adaptive", "shoot-b"),
    ];
    let touch_times = vec![None; inputs.len()];
    let weighting = weigh_samples(&inputs, &touch_times, 0, DEFAULT_RECENCY_HALF_LIFE_DAYS);

    assert_eq!(weighting.excluded_adaptive_profile, 2);
    assert_eq!(weighting.excluded_untouched, 0);
    assert_eq!(weighting.weights[1], 0.0);
    assert_eq!(weighting.weights[2], 0.0);
    assert!((weighting.weights[0] - 1.0).abs() < 1e-6);

    // End-to-end: attach + filter drops both adaptive-profile samples.
    let samples: Vec<TrainingSample> = weighting
        .provenance
        .iter()
        .zip(weighting.weights.iter())
        .map(|(p, w)| {
            TrainingSample::new(vec![0.5f32; 4], DevelopSettings::default(), None)
                .with_provenance(p.clone())
                .with_sample_weight(*w)
        })
        .collect();
    let kept = filter_samples_by_provenance(&samples);
    assert_eq!(kept.len(), 1, "only the real individual edit survives");
    assert!(
        !kept
            .iter()
            .any(|s| matches!(s.provenance, Some(EditProvenance::AdaptiveProfile)))
    );
}
