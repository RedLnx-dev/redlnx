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

//! Golden round-trip tests for the MaskAdjustments codec.
//!
//! The XMP-side contracts of the shared codec table
//! (`redlnx_common::mask_codec`):
//!  1. the writer emits the scaled `crs:Local*` vocabulary;
//!  2. slot-based `<crs:Mask>` items round-trip parse→write→parse to identity;
//!  3. `MaskGroupBasedCorrections` sidecars round-trip without losing a slider;
//!  4. sidecars with raw un-scaled tags (`crs:Temperature`, `crs:Sharpness`),
//!     which other readers do not read back, keep parsing losslessly.

use super::*;
use crate::xmp_parser::parse_xmp_content;
use redlnx_common::DevelopSettings;
use redlnx_common::mask_codec::MASK_ADJUSTMENT_FIELDS;
use redlnx_common::masking::{Mask, MaskAdjustments};
fn full_field_adjustments() -> MaskAdjustments {
    MaskAdjustments {
        temperature: 18.0,
        tint: -22.0,
        exposure: 0.6,
        contrast: 14.0,
        highlights: -55.0,
        shadows: 33.0,
        whites: 12.0,
        blacks: -19.0,
        clarity: 27.0,
        texture: 42.5,
        dehaze: 16.0,
        vibrance: -9.0,
        saturation: 21.0,
        sharpness: 48.0,
        noise_reduction: 35.0,
        moire: 7.0,
        defringe: 11.0,
        hue_shift: -15.5,
        toning_hue: 210.0,
        toning_saturation: 60.0,
        grain: -28.0,
        curve_refine_saturation: 90.0,
        ..MaskAdjustments::default()
    }
}

fn linear_mask_with(adjustments: MaskAdjustments) -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.masks
        .push(Mask::Linear(redlnx_common::masking::LinearMask {
            start_x: 0.1,
            start_y: 0.2,
            end_x: 0.8,
            end_y: 0.9,
            width: 0.35,
            angle: 15.0,
            adjustments,
            ..Default::default()
        }));
    adj
}

fn mask_block_of(xmp: &str) -> &str {
    let start = xmp
        .find("<crs:MaskGroupBasedCorrections>")
        .expect("mask correction present");
    let end = xmp
        .find("</crs:MaskGroupBasedCorrections>")
        .expect("mask correction closed");
    &xmp[start..end]
}

fn assert_adjustments_close(got: &MaskAdjustments, want: &MaskAdjustments, context: &str) {
    for spec in MASK_ADJUSTMENT_FIELDS {
        let g = (spec.get)(got);
        let w = (spec.get)(want);
        assert!(
            (g - w).abs() < 0.01,
            "{context}: field `{}` lost in round-trip: got {g}, want {w}",
            spec.field
        );
    }
}

fn single_mask_adjustments(parsed: &DevelopSettings) -> &MaskAdjustments {
    assert_eq!(parsed.masks.len(), 1, "expected exactly one mask");
    match &parsed.masks[0] {
        Mask::Linear(mask) => &mask.adjustments,
        other => panic!("expected linear mask, got {other:?}"),
    }
}

// ── 1. Writer emits the crs:Local* vocabulary ─────────────────────────────────

// ── 2. Slot-based round-trip identity ────────────────────────────────────────

#[test]
fn golden_slot_mask_roundtrip_identity_all_fields() {
    let writer = XmpWriter::new();
    let want = full_field_adjustments();
    let xmp = writer.generate_xmp(&linear_mask_with(want.clone()));
    let parsed = parse_xmp_content(&xmp).expect("slot round-trip parses");
    assert_adjustments_close(single_mask_adjustments(&parsed), &want, "slot path");
}

// ── 3. Group-based round-trip identity ──────────────────────────────────────

// ── 4. Raw-tag sidecars stay lossless ───────────────────────────────────────
fn legacy_redlnx_sidecar_raw_tags() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    crs:Exposure2012="0.00">
   <crs:Mask>
    <rdf:Seq>
      <rdf:li><rdf:Description crs:What="Linear Gradient" crs:MaskID="legacy-1" crs:MaskName="Linear" crs:MaskValue="1" crs:GradientStartX="0.1000" crs:GradientStartY="0.2000" crs:GradientEndX="0.8000" crs:GradientEndY="0.9000" crs:GradientWidth="0.3500" crs:GradientAngle="15.00" crs:Invert="0" crs:Temperature="18.00" crs:Tint="-22.00" crs:Exposure="0.6000" crs:Contrast="14.00" crs:Highlights="-55.00" crs:Shadows="33.00" crs:Whites="12.00" crs:Blacks="-19.00" crs:Clarity2012="27.00" crs:LocalTexture="0.42500" crs:Dehaze="16.00" crs:Vibrance="-9.00" crs:Saturation="21.00" crs:Sharpness="48.00" crs:LuminanceSmoothing="35.00" crs:Moire="7.00" crs:Defringe="11.00" crs:LocalHue="-0.155000" crs:LocalToningHue="210.00" crs:LocalToningSaturation="0.60000" crs:LocalGrain="-0.28000" crs:LocalCurveRefineSaturation="90.00" /></rdf:li>
    </rdf:Seq>
   </crs:Mask>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#
}

#[test]
fn golden_legacy_sidecar_rewrites_to_lr_vocabulary_losslessly() {
    // A raw-tag sidecar re-written comes out in `crs:Local*` vocabulary with
    // every value kept.
    let parsed =
        parse_xmp_content(legacy_redlnx_sidecar_raw_tags()).expect("legacy RedLnx sidecar parses");
    let writer = XmpWriter::new();
    let xmp = writer.generate_xmp(&parsed);
    assert!(mask_block_of(&xmp).contains(r#"crs:LocalTemperature="0.18000""#));
    let reparsed = parse_xmp_content(&xmp).expect("upgraded sidecar parses");
    assert_adjustments_close(
        single_mask_adjustments(&reparsed),
        &full_field_adjustments(),
        "legacy→upgrade",
    );
}
