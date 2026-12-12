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

/// Salt-and-pepper-ish luma noise on a flat grey, plus chroma
/// speckle, so NR has something to remove.
fn noisy(w: usize, h: usize) -> LinearImage {
    let mut px = vec![[0.0_f32; 3]; w * h];
    for (i, p) in px.iter_mut().enumerate() {
        let n = if i % 2 == 0 { 0.06 } else { -0.06 };
        let cn = if i % 3 == 0 { 0.05 } else { -0.04 };
        *p = [0.5 + n + cn, 0.5 + n, 0.5 + n - cn];
    }
    img(px, w as u32)
}

fn cnr(amount: i32, detail: i32, smoothness: i32) -> ColorNoiseReduction {
    ColorNoiseReduction {
        amount,
        detail,
        smoothness,
    }
}

/// Std-dev of one derived plane over the frame inset by `margin` px. The
/// inset is not cosmetic: `gaussian_blur` clamps at the edges, so a border
/// as wide as the sigma keeps a residue the interior does not have, and a
/// whole-frame std-dev reads that residue as un-removed noise.
fn plane_rms(im: &LinearImage, margin: usize, plane: impl Fn([f32; 3]) -> f32) -> f32 {
    let (w, h) = (im.width as usize, im.height as usize);
    let v: Vec<f32> = (margin..h - margin)
        .flat_map(|y| (margin..w - margin).map(move |x| y * w + x))
        .map(|i| plane(im.pixels[i]))
        .collect();
    let m = v.iter().sum::<f32>() / v.len() as f32;
    (v.iter().map(|&x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
}

fn rec709_luma(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

fn luma_var(im: &LinearImage) -> f32 {
    let r = plane_rms(im, 0, rec709_luma);
    r * r
}

fn chroma_var(im: &LinearImage) -> f32 {
    let c: Vec<f32> = im
        .pixels
        .iter()
        .map(|p| {
            let (_, cb, cr) = rgb_to_ycbcr(*p);
            cb * cb + cr * cr
        })
        .collect();
    let m = c.iter().sum::<f32>() / c.len() as f32;
    c.iter().map(|&v| (v - m) * (v - m)).sum::<f32>() / c.len() as f32
}

// ── ISO-aware noise-model wiring (explicit sliders only) ─────────────
fn nr_explicit(luminance: i32) -> NoiseReduction {
    NoiseReduction {
        luminance,
        luminance_detail: 50,
        luminance_contrast: 0,
        smoothness: 0,
    }
}

#[test]
fn high_iso_auto_seed_reduces_noise() {
    // Untouched sliders stay identity even at high ISO; explicit sliders engage
    // using the ISO noise model and reduce both luma and chroma variance.
    let mut untouched = noisy(48, 48);
    let before = untouched.pixels.clone();
    apply_scaled_iso(
        &mut untouched,
        &nr_explicit(0),
        &cnr(0, 50, 0),
        DetailScale::NATIVE,
        None,
        None,
        Some(12800),
        None,
    );
    assert_eq!(
        untouched.pixels, before,
        "zero NR sliders must stay identity at high ISO"
    );

    let mut image = noisy(48, 48);
    let v0 = luma_var(&image);
    let cv0 = chroma_var(&image);
    apply_scaled_iso(
        &mut image,
        &nr_explicit(40),
        &cnr(25, 50, 0),
        DetailScale::NATIVE,
        None,
        None,
        Some(12800),
        None,
    );
    assert!(
        luma_var(&image) < v0 * 0.97,
        "high-ISO explicit NR must reduce luma variance"
    );
    assert!(
        chroma_var(&image) < cv0,
        "high-ISO explicit NR must reduce chroma variance"
    );
}

// ---- resolution-awareness (DetailScale) ----
