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

fn img(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    let height = (pixels.len() as u32) / width;
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn pt(i: f32, o: f32) -> ToneCurvePoint {
    ToneCurvePoint::new(i, o)
}

#[test]
fn natural_cubic_matches_the_editor_contract() {
    let points = [pt(0.0, 0.0), pt(0.5, 0.8), pt(1.0, 1.0)];
    let spline =
        crate::spline::NaturalSpline::new(points.iter().map(|p| [p.input, p.output]).collect());
    assert!((spline.sample_flat(0.25) - 0.45625).abs() < 1e-6);
    assert!((spline.sample_flat(0.75) - 0.95625).abs() < 1e-6);
    let reference: serde_json::Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/point_curve_spline.json"
    ))
    .unwrap();
    for case in reference["cases"].as_array().unwrap() {
        let points = case["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32])
            .collect();
        let spline = crate::spline::NaturalSpline::new(points);
        for sample in case["samples"].as_array().unwrap() {
            let actual = spline.sample_flat(sample[0].as_f64().unwrap() as f32);
            assert!(
                (actual - sample[1].as_f64().unwrap() as f32).abs() < 2e-6,
                "{} at {}: {actual}",
                case["name"],
                sample[0]
            );
        }
    }
}

/// A matte curve as an XMP sidecar stores it: the black point lifted off x=0
/// and the white point pulled in from x=255.
const LR_MATTE_SIDECAR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 9.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    crs:Version="17.4">
   <crs:ToneCurvePV2012>
    <rdf:Seq>
     <rdf:li>29, 31</rdf:li>
     <rdf:li>119, 128</rdf:li>
     <rdf:li>206, 218</rdf:li>
     <rdf:li>245, 250</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

/// The pedestal, end to end: XMP -> parse -> render. Below the black point
/// the output is constant at that point's output, not a ramp climbing out of
/// the origin, and above the white point it holds flat the same way.
/// Re-inserting (0,0)/(1,1) in `protect_tone_curve_endpoints` turns both
/// plateaus back into ramps.
#[test]
fn matte_curve_pedestals_outside_its_endpoints() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("matte.xmp");
    std::fs::write(&path, LR_MATTE_SIDECAR).expect("seed sidecar");
    let settings = redlnx_xmp::parse_xmp(&path)
        .expect("parse the sidecar")
        .tone_curve_settings;

    let black = &settings.point_curve.points[0];
    assert!(
        (black.input - 29.0 / 255.0).abs() < 1e-6 && (black.output - 31.0 / 255.0).abs() < 1e-6,
        "the parsed black point must keep the x the photographer gave it: {black:?}"
    );

    let floor = srgb_decode(31.0 / 255.0);
    for encoded in [0.0_f32, 0.02, 0.06, 0.10] {
        let mut image = img(vec![[srgb_decode(encoded); 3]], 1);
        apply(&mut image, &settings, false);
        assert!(
            (image.pixels[0][0] - floor).abs() < 1e-5,
            "display {encoded} sits under the black point: want the pedestal {floor}, got {}",
            image.pixels[0][0]
        );
    }

    let ceiling = srgb_decode(250.0 / 255.0);
    for encoded in [0.97_f32, 0.99, 1.0] {
        let mut image = img(vec![[srgb_decode(encoded); 3]], 1);
        apply(&mut image, &settings, false);
        assert!(
            (image.pixels[0][0] - ceiling).abs() < 1e-5,
            "display {encoded} sits over the white point: want {ceiling}, got {}",
            image.pixels[0][0]
        );
    }
}
