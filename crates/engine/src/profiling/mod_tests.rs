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

/// `camera_make` selects the bridge applied to a target of another brand, so a
/// corpus with no dominant body must stamp no source brand at all.
#[test]
fn camera_metadata_abstains_without_a_dominant_body() {
    let mut mixed = ProfilingAccumulator::default();
    for _ in 0..12 {
        let mut adjustments = DevelopSettings::default();
        adjustments.camera_make = Some("FUJIFILM".to_string());
        adjustments.camera_model = Some("X-H2".to_string());
        mixed.add(&adjustments);
    }
    for _ in 0..8 {
        let mut adjustments = DevelopSettings::default();
        adjustments.camera_make = Some("SONY".to_string());
        adjustments.camera_model = Some("A7IV".to_string());
        mixed.add(&adjustments);
    }
    let baked = mixed.to_adjustments();
    assert_eq!(baked.camera_make, None, "60/40 is not a source brand");
    assert_eq!(baked.camera_model, None);

    let mut single = ProfilingAccumulator::default();
    for _ in 0..20 {
        let mut adjustments = DevelopSettings::default();
        adjustments.camera_make = Some("FUJIFILM".to_string());
        adjustments.camera_model = Some("X-H2".to_string());
        single.add(&adjustments);
    }
    let baked = single.to_adjustments();
    assert_eq!(baked.camera_make.as_deref(), Some("FUJIFILM"));
    assert_eq!(baked.camera_model.as_deref(), Some("X-H2"));
}

#[test]
fn mask_delta_gate_drops_contradictory_keeps_consistent() {
    use redlnx_common::masking::{BackgroundMask, MaskAdjustments};

    let mut acc = ProfilingAccumulator::default();
    // Four photos, each one background mask. `contrast` is used with
    // opposite signs (no consistent intent); `highlights` is always
    // strongly negative (consistent intent with spread).
    for (contrast, highlights) in [(50.0, -60.0), (-50.0, -58.0), (48.0, -62.0), (-52.0, -59.0)] {
        let mut r = DevelopSettings::default();
        r.background_mask = Some(BackgroundMask {
            adjustments: MaskAdjustments {
                contrast,
                highlights,
                ..MaskAdjustments::default()
            },
            ..Default::default()
        });
        acc.add(&r);
    }

    let patterns = acc.extract_mask_patterns(0.0);
    let bg = patterns
        .iter()
        .find(|p| matches!(p.mask_type, MaskType::Background))
        .expect("background pattern");

    // Contradictory field → explicit 0, NOT the misleading mean (~ -1).
    assert!(
        bg.adjustments.contrast.abs() < 0.01,
        "contradictory contrast must gate to 0, got {}",
        bg.adjustments.contrast
    );
    // Consistent field → robust (median) negative value, not cancelled.
    assert!(
        bg.adjustments.highlights < -50.0,
        "consistent highlights must survive, got {}",
        bg.adjustments.highlights
    );
}
