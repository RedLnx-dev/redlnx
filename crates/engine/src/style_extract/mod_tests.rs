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
use signature::synth_look_pixels;

fn labeled(key: &str, black: f32, warm: f32, sat: f32) -> LabeledImage {
    LabeledImage {
        key: key.to_string(),
        pixels: synth_look_pixels(3000, black, warm, sat),
        source: None,
        provenance_weight: 1.0,
    }
}

// The STEP-4 seam: a pair-rich group gets the CAPTURE fit, a thin
// one falls back to a LUT byte-identical to the plain bake (the old
// path literally remains).
#[test]
fn capture_seam_fits_rich_groups_and_bakes_thin_ones() {
    let images = vec![
        labeled("rich", 0.1, 0.04, 1.2),
        labeled("rich", 0.1, 0.041, 1.2),
        labeled("thin", 0.0, -0.05, 1.5),
    ];
    // Rich group: index-aligned synthetic pairs above MIN_PAIRS;
    // thin group: a token handful far below it.
    let inputs = synth_look_pixels(lut_fit::MIN_PAIRS + 2000, 0.0, 0.0, 1.0);
    let targets = synth_look_pixels(lut_fit::MIN_PAIRS + 2000, 0.1, 0.04, 1.2);
    let mut pairs_by_key: BTreeMap<String, Vec<lut_fit::PixelPair>> = BTreeMap::new();
    pairs_by_key.insert("rich".into(), inputs.into_iter().zip(targets).collect());
    pairs_by_key.insert("thin".into(), vec![([0.5; 3], [0.6; 3]); 10]);

    let opts = ExtractOptions::default();
    let (prior, fits) = build_prior_with_pairs(images, &pairs_by_key, &opts);
    assert_eq!(prior.clusters.len(), 2);

    let fit_for = |k: &str| fits.iter().find(|f| f.key == k).unwrap();
    assert!(fit_for("rich").fitted, "rich group must use the fit");
    assert!(!fit_for("thin").fitted, "thin group must fall back");
    assert!(
        fit_for("rich").residual_p95 < 0.05,
        "fitted residual too high: {:?}",
        fit_for("rich")
    );

    let thin = prior.clusters.iter().find(|c| c.key == "thin").unwrap();
    let baked = lut::bake_look_lut(&prior.neutral, &thin.cluster.signature, opts.lut_size);
    assert_eq!(thin.lut.data, baked.data, "fallback must BE the bake");
}
