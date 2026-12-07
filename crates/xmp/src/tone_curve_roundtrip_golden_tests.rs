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

//! Golden round-trip tests for point-curve control points on the sidecar.
//!
//! A `crs:` point curve places its black and white points anywhere on the
//! input axis; that x IS the edit (below the black point the render pedestals
//! flat). A save that snapped those points back to 0/255, or dropped them,
//! would rewrite the photographer's curve on every reopen, so these cases pin
//! the coordinates that survive parse -> write -> parse.

use super::*;
use crate::xmp_parser::parse_xmp;
use redlnx_common::ToneCurvePoint;
use std::path::{Path, PathBuf};
const MATTE_SIDECAR: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
   <crs:ToneCurvePV2012Red>
    <rdf:Seq>
     <rdf:li>1, 0</rdf:li>
     <rdf:li>255, 255</rdf:li>
    </rdf:Seq>
   </crs:ToneCurvePV2012Red>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

fn seed_sidecar(dir: &Path, content: Option<&str>) -> PathBuf {
    let path = dir.join("photo.xmp");
    if let Some(content) = content {
        std::fs::write(&path, content).expect("seed sidecar");
    }
    path
}

#[track_caller]
fn assert_points(actual: &[ToneCurvePoint], expected: &[(f32, f32)]) {
    let got: Vec<(f32, f32)> = actual
        .iter()
        .map(|p| ((p.input * 255.0).round(), (p.output * 255.0).round()))
        .collect();
    let want: Vec<(f32, f32)> = expected.to_vec();
    assert_eq!(got, want, "curve points diverged over the round-trip");
}

#[test]
fn matte_curve_survives_parse_write_parse() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = seed_sidecar(dir.path(), Some(MATTE_SIDECAR));

    let parsed = parse_xmp(&path).expect("parse the Lightroom sidecar");
    let expected = [(29.0, 31.0), (119.0, 128.0), (206.0, 218.0), (245.0, 250.0)];
    let red = [(1.0, 0.0), (255.0, 255.0)];
    assert_points(&parsed.tone_curve_settings.point_curve.points, &expected);
    assert_points(&parsed.tone_curve_settings.rgb_curves.red, &red);

    XmpWriter::new()
        .write(&path, &parsed)
        .expect("save over the Lightroom sidecar");
    let reopened = parse_xmp(&path).expect("reopen");
    assert_points(&reopened.tone_curve_settings.point_curve.points, &expected);
    assert_points(&reopened.tone_curve_settings.rgb_curves.red, &red);
}
