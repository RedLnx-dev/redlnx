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

use crate::style_extract::signature::synth_look_pixels;
use crate::style_extract::{lut_fit, pairs};
use image::{DynamicImage, Rgb, RgbImage};
use redlnx_render::color::srgb_encode;

/// A synthetic SOOC gradient covering the cube widely, as linear pixels.
fn sooc_linear(width: u32, height: u32) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width - 1) as f32;
            let fy = y as f32 / (height - 1) as f32;
            out.push([fx, fy, (fx + fy) / 2.0]);
        }
    }
    out
}

/// The KNOWN transformation the fixture edit applies, in the fit's
/// display-linear domain: per-channel gain + lift, clamped.
fn known_edit(px: [f32; 3]) -> [f32; 3] {
    let gain = [1.15, 1.0, 0.88];
    let lift = 0.02;
    [
        (px[0] * gain[0] + lift).clamp(0.0, 1.0),
        (px[1] * gain[1] + lift).clamp(0.0, 1.0),
        (px[2] * gain[2] + lift).clamp(0.0, 1.0),
    ]
}

fn encode_srgb_image(pixels: &[[f32; 3]], width: u32, height: u32) -> DynamicImage {
    let mut img = RgbImage::new(width, height);
    for (index, px) in pixels.iter().enumerate() {
        let x = index as u32 % width;
        let y = index as u32 / width;
        img.put_pixel(
            x,
            y,
            Rgb([
                (srgb_encode(px[0]) * 255.0).round() as u8,
                (srgb_encode(px[1]) * 255.0).round() as u8,
                (srgb_encode(px[2]) * 255.0).round() as u8,
            ]),
        );
    }
    DynamicImage::ImageRgb8(img)
}

/// Fidelity on the fixture: SOOC and edit both go through the real ingest
/// (sRGB u8 encode → decode + inverse OETF), `lut_fit` learns SOOC→edit, and
/// the fitted LUT must recover the known transformation within the declared
/// ΔE, in-sample and on held-out inputs.
#[test]
fn fitted_lut_recovers_a_known_sooc_to_edit_transformation() {
    let (width, height) = (256u32, 192u32);
    let sooc = sooc_linear(width, height);
    let edited: Vec<[f32; 3]> = sooc.iter().map(|px| known_edit(*px)).collect();
    let sooc_img = encode_srgb_image(&sooc, width, height);
    let edit_img = encode_srgb_image(&edited, width, height);

    // The C2 seam: linearise the SOOC side, pair against the edit.
    let neutral = pairs::linear_image_from_srgb(&sooc_img, 256);
    let pixel_pairs = pairs::pairs_from_jpeg(&neutral, &edit_img).expect("same geometry");
    assert!(
        pixel_pairs.len() >= lut_fit::MIN_PAIRS,
        "fixture must clear the pixel gate: {}",
        pixel_pairs.len()
    );

    let report = lut_fit::fit_lut_report(&pixel_pairs, 17, &Default::default());

    // In-sample residual: the shipped-LUT fidelity number (F12).
    let inputs: Vec<[f32; 3]> = pixel_pairs.iter().map(|p| p.0).collect();
    let targets: Vec<[f32; 3]> = pixel_pairs.iter().map(|p| p.1).collect();
    let (in_p50, in_p95) =
        lut_fit::delta_e_percentiles(&lut_fit::apply_lut(&report.lut, &inputs), &targets);

    // Held-out recovery: fresh inputs (synthetic look pixels, a different
    // distribution than the training gradient) through the KNOWN edit vs
    // the fitted LUT.
    let held_out = synth_look_pixels(4000, 0.05, 0.02, 1.1);
    let expected: Vec<[f32; 3]> = held_out.iter().map(|px| known_edit(*px)).collect();
    let (out_p50, out_p95) =
        lut_fit::delta_e_percentiles(&lut_fit::apply_lut(&report.lut, &held_out), &expected);

    eprintln!(
        "C2 fixture ΔE OkLab — in-sample p50 {in_p50:.4} p95 {in_p95:.4} · \
held-out p50 {out_p50:.4} p95 {out_p95:.4} · pairs {} · trim {:.2}%",
        pixel_pairs.len(),
        report.trim_fraction() * 100.0
    );
    // Declared gate: the ΔE bound of call G (gold residual bound) —
    // the fit must sit comfortably inside it on a clean fixture.
    assert!(in_p95 < 0.05, "in-sample p95 {in_p95:.4} over the gate");
    assert!(out_p95 < 0.05, "held-out p95 {out_p95:.4} over the gate");
}
