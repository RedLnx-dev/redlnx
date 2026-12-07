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

// Test fixtures build config structs field-by-field for readability.
#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::xmp_parser::parse_xmp_content;
use std::fs;
use tempfile::TempDir;
fn skies(adj: &DevelopSettings) -> Vec<&SkyMask> {
    adj.masks
        .iter()
        .filter_map(|mask| match mask {
            Mask::Sky(sky) => Some(sky),
            _ => None,
        })
        .collect()
}

fn backgrounds(adj: &DevelopSettings) -> Vec<&BackgroundMask> {
    adj.masks
        .iter()
        .filter_map(|mask| match mask {
            Mask::Background(background) => Some(background),
            _ => None,
        })
        .collect()
}

fn first_sky_mut(adj: &mut DevelopSettings) -> &mut SkyMask {
    adj.masks
        .iter_mut()
        .find_map(|mask| match mask {
            Mask::Sky(sky) => Some(sky),
            _ => None,
        })
        .expect("sky mask expected")
}

#[test]
fn unreadable_existing_sidecar_is_left_intact() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("photo.xmp");
    let original = b"\xffexisting-sidecar";
    fs::write(&path, original).unwrap();

    let error = XmpWriter::new()
        .write_capture_time(&path, "2026-07-19T00:00:00+00:00", 0)
        .unwrap_err();

    assert!(matches!(
        error,
        redlnx_common::PhotoStyleError::Io(ref source)
            if source.kind() == std::io::ErrorKind::InvalidData
    ));
    assert_eq!(fs::read(&path).unwrap(), original);
}

// Every RedLnx-native control (soften/bloom/halation, clarity engine, RL
// capture sharpen, NR auto-ISO, grain film type) survives write→parse; a
// default sidecar carries no `redlnx:` attribute.

fn native_fields_fixture() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.colorize_grayscale = true;
    adj.soften.enabled = true;
    adj.soften.size = 73.0;
    adj.soften.saturation = 0.0; // extreme low
    adj.soften.brightness = -2.0; // extreme low (EV)
    adj.soften.mix = 100.0; // extreme high
    adj.bloom.enabled = true;
    adj.bloom.size = 100.0;
    adj.bloom.threshold = 0.0;
    adj.bloom.strength = 42.0;
    adj.halation.enabled = true;
    adj.halation.size = 1.0;
    adj.halation.threshold = 100.0;
    adj.halation.strength = 99.0;
    adj.halation.warmth = 0.0;
    adj.light_wrap.enabled = true;
    adj.light_wrap.strength = 63.5;
    adj.light_wrap.size = 41.25;
    adj.light_wrap.mask_id = "light-wrap-subject".to_string();
    adj.clarity_mode = redlnx_common::ClarityMode::LocalLaplacian;
    adj.colour_mode = redlnx_common::ColourMode::Colorist;
    adj.hsl_perceptual.orange.hue = -7.25;
    adj.hsl_perceptual.cyan.brightness = -0.1;
    adj.colorist.red.range = 37.5;
    adj.colorist.green.hue = -6.1;
    adj.colorist.depth = 33.3;
    adj.contrast_equalizer = redlnx_common::ContrastEqualizerSettings {
        fine: 31,
        coarse: -17,
        edge: 9,
    };
    adj.tonal_zones = redlnx_common::TonalZoneSet {
        version: 1,
        zones: vec![
            redlnx_common::TonalZone {
                id: 3,
                enabled: true,
                center_ev: -5.4,
                half_width_ev: 0.6,
                transition_ev: 1.1,
                chroma: 0.75,
            },
            redlnx_common::TonalZone {
                id: 7,
                enabled: false,
                center_ev: 1.2,
                half_width_ev: 0.2,
                transition_ev: 0.0,
                chroma: -0.4,
            },
        ],
    };
    adj.capture_sharpen.amount = 100;
    adj.capture_sharpen.sigma = 4.0;
    adj.capture_sharpen.iterations = 50;
    adj.capture_sharpen.early_pipeline = true;
    adj.noise_reduction.auto_iso = true;
    adj.grain.film_type = redlnx_common::FilmGrainType::IlfordDelta;
    adj.spots = vec![
        redlnx_common::RetouchSpot {
            id: "retouch-fixture-1".to_string(),
            center: redlnx_common::RetouchPoint { x: 0.25, y: 0.4 },
            source_point: redlnx_common::RetouchPoint { x: 0.5, y: 0.6 },
            radius: 0.04,
            feather: 0.3,
            opacity: 0.8,
            mode: redlnx_common::RetouchMode::Clone,
            source_mode: redlnx_common::RetouchSourceMode::Perspective,
            source_quad: Some([
                redlnx_common::RetouchPoint { x: 0.45, y: 0.5 },
                redlnx_common::RetouchPoint { x: 0.56, y: 0.51 },
                redlnx_common::RetouchPoint { x: 0.55, y: 0.68 },
                redlnx_common::RetouchPoint { x: 0.44, y: 0.67 },
            ]),
            stroke: Some(redlnx_common::RetouchStroke {
                points: vec![
                    redlnx_common::BrushPoint {
                        x: 0.25,
                        y: 0.4,
                        pressure: 0.35,
                        timestamp: 3,
                    },
                    redlnx_common::BrushPoint {
                        x: 0.32,
                        y: 0.48,
                        pressure: 0.9,
                        timestamp: 16,
                    },
                ],
                flow: 64.0,
            }),
            ..Default::default()
        },
        redlnx_common::RetouchSpot {
            id: "retouch-fixture-2".to_string(),
            center: redlnx_common::RetouchPoint { x: 0.7, y: 0.3 },
            source_point: redlnx_common::RetouchPoint { x: 0.55, y: 0.25 },
            radius: 0.025,
            source_mode: redlnx_common::RetouchSourceMode::Aligned,
            ..Default::default()
        },
    ];
    adj
}

fn assert_native_fields_preserved(parsed: &DevelopSettings, expected: &DevelopSettings) {
    assert_eq!(
        parsed.colorize_grayscale, expected.colorize_grayscale,
        "toned treatment round-trip"
    );
    assert_eq!(parsed.soften, expected.soften, "soften round-trip");
    assert_eq!(parsed.bloom, expected.bloom, "bloom round-trip");
    assert_eq!(parsed.halation, expected.halation, "halation round-trip");
    assert_eq!(
        parsed.light_wrap, expected.light_wrap,
        "light wrap round-trip"
    );
    assert_eq!(
        parsed.clarity_mode, expected.clarity_mode,
        "clarity_mode round-trip"
    );
    assert_eq!(
        parsed.colour_mode, expected.colour_mode,
        "colour_mode round-trip"
    );
    assert_eq!(
        parsed.hsl_perceptual, expected.hsl_perceptual,
        "perceptual HSL round-trip"
    );
    assert_eq!(parsed.colorist, expected.colorist, "colorist round-trip");
    assert_eq!(
        parsed.contrast_equalizer, expected.contrast_equalizer,
        "contrast equalizer"
    );
    assert_eq!(
        parsed.tonal_zones, expected.tonal_zones,
        "tonal zones round-trip"
    );
    assert_eq!(
        parsed.capture_sharpen, expected.capture_sharpen,
        "capture_sharpen round-trip"
    );
    assert_eq!(
        parsed.noise_reduction.auto_iso, expected.noise_reduction.auto_iso,
        "nr.auto_iso round-trip"
    );
    assert_eq!(
        parsed.grain.film_type, expected.grain.film_type,
        "grain.film_type round-trip"
    );
    assert_eq!(parsed.spots, expected.spots, "retouch spots round-trip");
}

#[test]
fn native_fields_round_trip_through_merge_and_strip_on_default() {
    let writer = XmpWriter::new();
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("photo.xmp");

    // Create a sidecar (defaults), then merge the native controls into it.
    writer
        .write(&path, &DevelopSettings::default())
        .expect("initial write");
    let adj = native_fields_fixture();
    writer.write(&path, &adj).expect("merge write");
    let merged = fs::read_to_string(&path).expect("read merged");
    let parsed = parse_xmp_content(&merged).expect("merged parses");
    assert_native_fields_preserved(&parsed, &adj);

    let mut exposure_edit = adj.clone();
    exposure_edit.exposure = 1.25;
    writer.write(&path, &exposure_edit).expect("unrelated edit");
    let edited = fs::read_to_string(&path).expect("read unrelated edit");
    let edited = parse_xmp_content(&edited).expect("unrelated edit parses");
    assert_eq!(
        edited.light_wrap, adj.light_wrap,
        "unrelated edit preserves light wrap"
    );
    assert_eq!(
        edited.spots, adj.spots,
        "unrelated edit preserves extensions"
    );

    // Restoring the defaults strips every native attr from the existing file.
    writer
        .write(&path, &DevelopSettings::default())
        .expect("clear write");
    let cleared = fs::read_to_string(&path).expect("read cleared");
    assert!(
        !cleared.contains("redlnx:Soften")
            && !cleared.contains("redlnx:LightWrap")
            && !cleared.contains("redlnx:GrainFilmType")
            && !cleared.contains("redlnx:RetouchSources")
            && !cleared.contains("redlnx:RetouchStrokes")
            && !cleared.contains("redlnx:ColourMode")
            && !cleared.contains("redlnx:HslPerceptual")
            && !cleared.contains("redlnx:Colorist"),
        "restored-to-default sidecar keeps no native attrs"
    );
    let reparsed = parse_xmp_content(&cleared).expect("cleared parses");
    assert_native_fields_preserved(&reparsed, &DevelopSettings::default());

    // A fresh edit records its clarity engine, so it reopens on it.
    writer
        .write(&path, &DevelopSettings::user_defaults())
        .expect("fresh write");
    let fresh = fs::read_to_string(&path).expect("read fresh");
    assert_eq!(
        parse_xmp_content(&fresh)
            .expect("fresh parses")
            .clarity_mode,
        redlnx_common::ClarityMode::HybridGate
    );
}

#[test]
fn test_roundtrip_preserves_multiple_same_type_semantic_masks_in_order() {
    // Two Sky and two Background masks (e.g. two corrections that both resolve
    // to Background) keep the invariant through write→parse: first → slot,
    // rest → `masks` overflow, in order.
    let writer = XmpWriter::new();
    let mut adjustments = DevelopSettings::default();

    adjustments.sky_mask = Some(SkyMask {
        adjustments: MaskAdjustments {
            exposure: -0.80,
            highlights: -60.0,
            ..MaskAdjustments::default()
        },
        ..Default::default()
    });
    adjustments.masks.push(Mask::Sky(SkyMask {
        adjustments: MaskAdjustments {
            exposure: 0.50,
            highlights: 30.0,
            ..MaskAdjustments::default()
        },
        ..Default::default()
    }));
    adjustments.background_mask = Some(BackgroundMask {
        adjustments: MaskAdjustments {
            contrast: 47.594,
            ..MaskAdjustments::default()
        },
        linked_subject_id: None,
        ..Default::default()
    });
    adjustments.masks.push(Mask::Background(BackgroundMask {
        adjustments: MaskAdjustments {
            contrast: -60.428,
            ..MaskAdjustments::default()
        },
        linked_subject_id: Some("subj-xyz".to_string()),
        ..Default::default()
    }));
    let water = SkyMask {
        name: "Lake".to_string(),
        region: redlnx_common::masking::LandscapeRegion::Water,
        adjustments: MaskAdjustments {
            exposure: 0.35,
            saturation: -20.0,
            ..SkyMask::default().adjustments
        },
        ..Default::default()
    };
    adjustments.masks.push(Mask::Sky(water.clone()));

    let xmp = writer.generate_xmp(&adjustments);
    let parsed = parse_xmp_content(&xmp).expect("roundtrip parse should succeed");

    // Both of each type survive, in order, NOT collapsed.
    let sky = skies(&parsed);
    assert_eq!(
        sky.len(),
        3,
        "both skies and the landscape region must survive"
    );
    assert!((sky[0].adjustments.exposure + 0.80).abs() < 0.01);
    assert!((sky[1].adjustments.exposure - 0.50).abs() < 0.01);
    // A landscape region travels as the `crs:` Mask/Image water category.
    assert!(xmp.contains(r#"crs:MaskSubCategoryID="50007""#));
    assert_eq!(*sky[2], water, "landscape region round-trip");

    let bg = backgrounds(&parsed);
    assert_eq!(bg.len(), 2, "both backgrounds must survive");
    assert!((bg[0].adjustments.contrast - 47.594).abs() < 0.1);
    assert!(bg[0].linked_subject_id.is_none());
    assert!((bg[1].adjustments.contrast + 60.428).abs() < 0.1);
    assert_eq!(
        bg[1].linked_subject_id.as_deref(),
        Some("subj-xyz"),
        "subject↔background link on the overflow mask must survive"
    );
}

#[test]
fn test_merge_preserves_existing_mask_block_when_adjustments_have_none() {
    let writer = XmpWriter::new();
    let mut adjustments = DevelopSettings::default();
    adjustments.exposure = 0.75;

    let existing = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
crs:Exposure2012="0.00">
<crs:Mask>
 <rdf:Seq>
  <rdf:li><rdf:Description crs:What="Sky" crs:MaskID="sky-1" crs:MaskValue="1" crs:Exposure="-0.5" /></rdf:li>
 </rdf:Seq>
</crs:Mask>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    let merged = writer.merge_or_generate(existing, &adjustments);
    assert!(merged.contains("crs:Exposure2012=\"+0.75\""));
    assert!(merged.contains("crs:MaskID=\"sky-1\""));
    assert_eq!(merged.matches("<crs:Mask>").count(), 1);
}

#[test]
fn test_merge_preserves_nonowned_range_mask_while_replacing_owned_sky() {
    // An owned Sky (replaced by id) beside a non-owned Range mask whose payload
    // the writer cannot re-emit (crs:PointModels): the Range item survives
    // verbatim while the Sky is replaced (`upsert_masks`).
    let writer = XmpWriter::new();
    let existing = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
crs:Exposure2012="0.00">
<crs:Mask>
 <rdf:Seq>
  <rdf:li><rdf:Description crs:What="Sky" crs:MaskID="sky-1" crs:MaskValue="1" crs:Exposure="-0.50" /></rdf:li>
  <rdf:li><rdf:Description crs:What="Color Range" crs:MaskID="range-1" crs:MaskValue="1" crs:ColorAmount="0.50" crs:PointModels="1 0.1 0.2 0.3" /></rdf:li>
 </rdf:Seq>
</crs:Mask>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    let mut adjustments = parse_xmp_content(existing).expect("existing xmp should parse");
    // Mutate ONLY the owned sky → forces an upsert-by-id of sky-1.
    let sky = first_sky_mut(&mut adjustments);
    sky.adjustments.exposure = -1.10;

    let merged = writer.merge_or_generate(existing, &adjustments);

    // Owned sky replaced by id (new value in, old value gone), as a
    // `crs:` correction.
    assert!(merged.contains("crs:CorrectionSyncID=\"sky-1\""));
    assert!(merged.contains("crs:LocalExposure2012=\"-1.1000\""));
    assert!(!merged.contains("crs:Exposure=\"-0.50\""));
    // Non-owned range mask + its un-reencodable payload preserved verbatim.
    assert!(merged.contains("crs:MaskID=\"range-1\""));
    assert!(merged.contains("crs:PointModels=\"1 0.1 0.2 0.3\""));
    // Still exactly one mask block.
    assert_eq!(merged.matches("<crs:Mask>").count(), 1);
}

#[test]
fn test_merge_preserves_existing_metadata_blocks() {
    let writer = XmpWriter::new();
    let mut adjustments = DevelopSettings::default();
    adjustments.exposure = 1.1;
    adjustments.contrast = 22;
    adjustments.camera_profile = CameraProfile::FujifilmRealaAce;
    adjustments.tone_curve = vec![(0.0, 10.0), (255.0, 245.0)];

    let existing = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
xmlns:xmp="http://ns.adobe.com/xap/1.0/"
crs:Exposure2012="0.00"
crs:CameraProfile="Old Profile"
xmp:MetadataDate="2020-01-01T00:00:00Z">
<crs:FilterList rdf:parseType="Resource"><crs:Filters><rdf:Seq></rdf:Seq></crs:Filters></crs:FilterList>
<crs:ToneCurvePV2012><rdf:Seq><rdf:li>0, 0</rdf:li><rdf:li>255, 255</rdf:li></rdf:Seq></crs:ToneCurvePV2012>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    let merged = writer.merge_or_generate(existing, &adjustments);

    assert!(merged.contains("crs:Exposure2012=\"+1.10\""));
    assert!(merged.contains("crs:Contrast2012=\"+22\""));
    assert!(merged.contains("crs:CameraProfile=\"Camera REALA ACE v2\""));
    assert!(merged.contains("<crs:FilterList"));
    assert!(merged.contains("<crs:ToneCurvePV2012>"));
    assert!(merged.contains("<rdf:li>0, 10</rdf:li>"));
    assert!(merged.contains("<rdf:li>255, 245</rdf:li>"));
}

#[test]
fn concurrent_grading_axes_preserve_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("写真.xmp");
    for _ in 0..16 {
        XmpWriter::new()
            .write_grading(&path, Some(0), Some(None), Some(0))
            .unwrap();
        let barrier = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for axis in 0..3 {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    XmpWriter::new()
                        .write_grading(
                            path,
                            (axis == 0).then_some(4),
                            (axis == 1).then_some(Some("Green")),
                            (axis == 2).then_some(1),
                        )
                        .unwrap();
                });
            }
        });
        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("xmp:Rating=\"4\""));
        assert!(content.contains("xmp:Label=\"Green\""));
        assert!(content.contains("xmp:Pick=\"1\""));
    }
}
