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

fn chroma_rb(p: [f32; 3]) -> (f32, f32) {
    (p[0] / p[1].max(1e-6), p[2] / p[1].max(1e-6))
}

#[test]
fn xmp_temperature_renders_like_the_reference() {
    // An XMP with crs:Temperature=3200 on a frame metered ~5500K must render
    // cooler than 5500, not warmer (the inverted convention).
    let base = [0.40_f32, 0.40, 0.40];
    let mut at_3200 = img(vec![base; 4], 2);
    let mut at_5500 = img(vec![base; 4], 2);
    apply(&mut at_3200, 3200, 0, 5500.0, 0.0);
    apply(&mut at_5500, 5500, 0, 5500.0, 0.0);
    let (r32, _) = chroma_rb(at_3200.pixels[0]);
    let (r55, _) = chroma_rb(at_5500.pixels[0]);
    assert!(
        r32 < r55,
        "LR 3200 must be cooler (less red) than 5500: {r32} vs {r55}"
    );
}

/// The patch a `(kelvin, tint)` slider pair maps exactly onto neutral:
/// p = M⁻¹·[g,g,g] with M = CAT(slider → as-shot).
fn patch_neutralized_by(kelvin: f32, tint: f32, as_shot_cct: f32, as_shot_tint: f32) -> [f32; 3] {
    let m_inv = cat16_adapt_rgb(
        illuminant_white_xyz(as_shot_cct, -as_shot_tint),
        illuminant_white_xyz(kelvin, -tint),
    );
    mat3_mul_vec3(&m_inv, [0.18, 0.18, 0.18])
}

#[test]
fn wb_picker_fit_recovers_known_slider_pair() {
    // Round-trip: construct the patch that (K*, t*) neutralizes exactly,
    // then fit — the solver must recover (K*, t*).
    let as_shot = (5200.0_f32, 4.0_f32);
    for (k, t) in [
        (3200.0_f32, 20.0_f32),
        (5500.0, 0.0),
        (7500.0, -15.0),
        (2600.0, 20.0),
    ] {
        let p = patch_neutralized_by(k, t, as_shot.0, as_shot.1);
        let (fk, ft) = fit_neutralizing_wb_with_white(p, as_shot.0, as_shot.1, None)
            .expect("fit must succeed");
        assert!(
            (fk - k).abs() / k < 0.005,
            "kelvin: expected {k}, fitted {fk}"
        );
        assert!((ft - t).abs() < 0.5, "tint: expected {t}, fitted {ft}");
    }
}
