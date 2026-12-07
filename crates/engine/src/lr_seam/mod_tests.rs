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

/// An "arbitrary" develop state: every seam lever off-neutral plus a
/// spread of non-seam fields, so identity checks cover the whole struct.
fn arbitrary_adj() -> DevelopSettings {
    let mut adj = DevelopSettings::user_defaults();
    adj.exposure = -3.7;
    adj.contrast = 88;
    adj.highlights = -100;
    adj.shadows = 45;
    adj.whites = 13;
    adj.blacks = -77;
    adj.temperature = 12000;
    adj.tint = -140;
    adj.vibrance = 66;
    adj.saturation = -20;
    adj.texture = 30;
    adj.clarity = -15;
    adj.dehaze = 5;
    adj.tone_curve = vec![(0.0, 0.0), (0.5, 0.6), (1.0, 1.0)];
    adj.hsl.red.hue = 25;
    adj.rating = Some(4);
    adj.label = Some("Red".to_string());
    adj.calibration.process_version = ProcessVersion::V2012;
    crate::develop_record::stamp(&mut adj, redlnx_common::Writer::Paste, |key| {
        key == "exposure"
    });
    adj
}

/// V0 is identity, bit-exact, on arbitrary structs.
#[test]
fn v0_is_identity_bit_exact() {
    assert_eq!(SeamVersion::default(), SeamVersion::V1Calibrated);
    for adj in [
        DevelopSettings::default(),
        DevelopSettings::user_defaults(),
        arbitrary_adj(),
    ] {
        let (out, report) = translate_for_render(&adj, SeamVersion::V0Identity);
        assert_eq!(out, adj);
        assert_eq!(report.version, SeamVersion::V0Identity);
        assert!(!report.abstained);
        assert!(report.levers.is_empty());
    }
}

/// The included table reproduces the fit: node evaluation returns the golden
/// w's, and spot literals from the fit's report pin the table against
/// accidental edits.
#[test]
fn v1_golden_reproduces_fit_nodes() {
    for (name, _, nodes_v, nodes_w, _, _) in curves::SEAM_V1 {
        let mut n = 1;
        while n < 5 && nodes_v[n] > nodes_v[n - 1] {
            n += 1;
        }
        for i in 0..n {
            let w = curves::eval(name, nodes_v[i]).unwrap().w;
            assert!(
                (w - nodes_w[i]).abs() < 1e-3,
                "{name}: w({}) = {w}, golden node {}",
                nodes_v[i],
                nodes_w[i]
            );
        }
    }
    // Spot literals straight from the report (fit table, human-gated).
    assert!((curves::eval("exposure", 1.0).unwrap().w - 1.51702).abs() < 1e-4);
    assert!((curves::eval("whites", 50.0).unwrap().w - 45.0948).abs() < 1e-4);
    assert!((curves::eval("saturation", 100.0).unwrap().w - 49.6007).abs() < 1e-4);
    assert!((curves::eval("vibrance", -50.0).unwrap().w - -100.0).abs() < 1e-4);
    assert!((curves::eval("temp", 5500.0).unwrap().w - 5350.75).abs() < 1e-2);
    // Off-diagonal terms (zone solver §3.3).
    let shadows = curves::eval("shadows", 100.0).unwrap();
    assert_eq!(shadows.secondary_lever, "exposure");
    assert!((shadows.secondary_w - 0.472987).abs() < 1e-4);
    // Contrast is class (c) in the fit: present in the table, never applied.
    assert_eq!(curves::eval("contrast", 50.0).unwrap().class, 2);
}

/// The writer output is byte-identical with the seam active: the writer
/// never sees the translated view (it is a render-only copy)
/// and the input struct is not mutated. The only wall-clock byte in the
/// sidecar (`xmp:MetadataDate`, stamped at each write) is masked; struct
/// equality carries the exactness the clock hides.
#[test]
fn v1_writer_round_trip_byte_identical() {
    let adj = arbitrary_adj();
    let pristine = adj.clone();
    let dir = tempfile::tempdir().unwrap();
    let before = dir.path().join("before.xmp");
    let after = dir.path().join("after.xmp");
    let writer = redlnx_xmp::xmp_writer::XmpWriter::new();

    writer.write(&before, &adj).unwrap();
    let (translated, report) = translate_for_render(&adj, SeamVersion::V1Calibrated);
    assert_ne!(translated, adj, "seam must actually translate something");
    assert!(report.levers.iter().any(|l| l.applied));
    assert_eq!(adj, pristine, "input must never be mutated");
    writer.write(&after, &adj).unwrap();

    let a = mask_wall_clock(&std::fs::read_to_string(&before).unwrap());
    let b = mask_wall_clock(&std::fs::read_to_string(&after).unwrap());
    assert_eq!(a, b);
}

/// Blank the two write-time wall-clock attrs the writer stamps on every
/// output; everything else must compare byte-for-byte.
fn mask_wall_clock(xmp: &str) -> String {
    let mut masked = xmp.to_string();
    for key in ["xmp:MetadataDate=\"", "xmp:ModifyDate=\""] {
        let mut out = String::new();
        let mut rest = masked.as_str();
        while let Some(i) = rest.find(key) {
            let start = i + key.len();
            out.push_str(&rest[..start]);
            out.push_str("MASKED");
            rest = match rest[start..].find('"') {
                Some(j) => &rest[start + j..],
                None => "",
            };
        }
        out.push_str(rest);
        masked = out;
    }
    masked
}

/// PV < 2012 → the seam abstains (v0 identity + flag).
#[test]
fn v1_abstains_on_pre_2012_process_version() {
    let mut adj = arbitrary_adj();
    adj.calibration.process_version = ProcessVersion::V2010;
    let (out, report) = translate_for_render(&adj, SeamVersion::V1Calibrated);
    assert_eq!(out, adj);
    assert!(report.abstained);
    assert_eq!(report.version, SeamVersion::V0Identity);
    assert!(report.levers.is_empty());
}
