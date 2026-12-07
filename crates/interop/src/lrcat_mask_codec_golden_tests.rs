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

//! Golden tests for the lrcat leg of the shared MaskAdjustments codec: the
//! catalog blob decoder must produce the same model values as the XMP
//! group-based decoder for the same logical correction, and a mask ingested
//! from a catalog must survive the write-to-XMP → re-parse round-trip
//! without losing any slider.

use super::*;
use redlnx_common::DevelopSettings;
use redlnx_common::mask_codec::MASK_ADJUSTMENT_FIELDS;
use redlnx_common::masking::MaskAdjustments;
use redlnx_xmp::{XmpWriter, parse_xmp};
fn lrcat_blob_full_fields() -> &'static str {
    r#"s = {
        MaskGroupBasedCorrections = {
            {
                CorrectionActive = true,
                CorrectionAmount = 1,
                CorrectionID = "corr-full",
                CorrectionMasks = {
                    {
                        MaskActive = true,
                        MaskID = "mask-linear-full",
                        MaskName = "Sfumatura lineare 1",
                        MaskValue = 1,
                        What = "Mask/Gradient",
                        ZeroX = 0.1,
                        ZeroY = 0.2,
                        FullX = 0.8,
                        FullY = 0.9
                    }
                },
                LocalTemperature = 0.18,
                LocalTint = -0.22,
                LocalExposure2012 = 0.6,
                LocalContrast2012 = 0.14,
                LocalHighlights2012 = -0.55,
                LocalShadows2012 = 0.33,
                LocalWhites2012 = 0.12,
                LocalBlacks2012 = -0.19,
                LocalClarity2012 = 0.27,
                LocalTexture = 0.425,
                LocalDehaze = 0.16,
                LocalVibrance = -0.09,
                LocalSaturation = 0.21,
                LocalSharpness = 0.48,
                LocalLuminanceNoise = 0.35,
                LocalMoire = 0.07,
                LocalDefringe = 0.11,
                LocalHue = -0.155,
                LocalToningHue = 210,
                LocalToningSaturation = 0.6,
                LocalGrain = -0.28,
                LocalCurveRefineSaturation = 90,
                What = "Correction"
            }
        }
    }"#
}

fn assert_adjustments_close(got: &MaskAdjustments, want: &MaskAdjustments, context: &str) {
    for spec in MASK_ADJUSTMENT_FIELDS {
        let g = (spec.get)(got);
        let w = (spec.get)(want);
        assert!(
            (g - w).abs() < 0.01,
            "{context}: field `{}` lost: got {g}, want {w}",
            spec.field
        );
    }
}

fn single_linear_adjustments(parsed: &DevelopSettings) -> &MaskAdjustments {
    assert_eq!(parsed.masks.len(), 1, "expected exactly one mask");
    match &parsed.masks[0] {
        Mask::Linear(mask) => &mask.adjustments,
        other => panic!("expected linear mask, got {other:?}"),
    }
}

#[test]
fn golden_lrcat_mask_survives_xmp_write_reparse_roundtrip() {
    let parsed = parse_adjustments(lrcat_blob_full_fields()).expect("full-field blob parses");
    let want = single_linear_adjustments(&parsed).clone();

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("redlnx-mask-codec-golden-{nanos}.xmp"));
    XmpWriter::new()
        .write(&path, &parsed)
        .expect("write sidecar");
    let reparsed = parse_xmp(&path).expect("re-parse written sidecar");
    let _ = std::fs::remove_file(&path);

    assert_adjustments_close(
        single_linear_adjustments(&reparsed),
        &want,
        "lrcat→xmp→parse",
    );
    // `Full` selects fully and `Zero` not at all (a reference export of a
    // gradient is untouched past `Zero`): the full end is `start`.
    for (adjustments, context) in [(&parsed, "lrcat"), (&reparsed, "lrcat→xmp→parse")] {
        let Mask::Linear(linear) = &adjustments.masks[0] else {
            panic!("{context}: expected linear mask");
        };
        let ends = [linear.start_x, linear.start_y, linear.end_x, linear.end_y];
        for (got, want) in ends.into_iter().zip([0.8, 0.9, 0.1, 0.2]) {
            assert!(
                (got - want).abs() < 1e-4,
                "{context}: gradient ends {ends:?}"
            );
        }
    }
}
