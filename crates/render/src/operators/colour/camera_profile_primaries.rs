// File - camera_profile_primaries.rs - per-primary Hue/Sat bands and shadow tint of the camera profile presets, in OkLCh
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
// Algorithm: the primary tweaks a camera profile preset carries (ShadowTint
// green<->magenta + per-primary Red / Green / Blue Hue & Saturation), as three
// hue bands. The presets were tuned on this model, so it stays theirs; the
// Calibration panel is `calibration.rs`, a matrix on the working primaries.
// The GPU twin is `apply_calibration` in `shaders/camera_profile.wgsl`.
// Original RedLnx implementation.
// Inspired by darktable's channelmixerrgb.c (GPL-3.0+,
// https://github.com/darktable-org/darktable) only as the "camera
// colour calibration" family. NO darktable code is copied:
// channelmixerrgb.c is a CAT16 + illuminant-estimation +
// channel-mixer-matrix module, a different model from per-primary Hue/Sat
// sliders. RedLnx code: AGPL-3.0.
//
// Working space: OkLCh via the shared `crate::oklab` SIMD kernel (Bjorn
// Ottosson Oklab, public-domain math), internal only: the buffer stays
// scene-linear Rec.2020.
//
// X-Trans risk: the per-primary Hue/Sat part is hue-selective per pixel, the
// mechanism that lets HSL amplify the X-Trans demosaic maze. Checked on Bayer
// only; re-check X-Trans before making it a default. ShadowTint is
// luminance-weighted and far less maze-prone.

use redlnx_common::CameraCalibration;
use wide::f32x8;

use crate::oklab::process_oklab_simd;
use crate::pipeline::LinearImage;

/// Per-100-slider strengths, set by eye, not measured. Gentler than HSL:
/// calibration is camera-profile fine tuning.
const K_PRIM_HUE_RAD: f32 = 0.12; // full primary-hue slider rotation
const K_PRIM_SAT: f32 = 0.40; // full primary-sat slider chroma mult
const K_SHADOW_TINT: f32 = 0.06; // full ShadowTint -> Oklab `a` push

/// Band membership half-width as a cosine threshold (~40 deg). Three
/// wide bands (one per primary) so the whole gamut is covered.
const COS_HALF: f32 = 0.766;

/// Chroma gate for the per-primary part: greys are not primary-graded.
const C_LO: f32 = 0.012;
const C_HI: f32 = 0.045;

/// ShadowTint luminance window: full strength at L=0, fading out by
/// `SHADOW_L_HI` (Oklab L). A cast lives in the shadows.
const SHADOW_L_HI: f32 = 0.50;

/// The three primary band axes as fixed Oklab (a,b) unit directions: the
/// sRGB primaries' hues, independent of the working primaries. They are three
/// wide hue bands, not a primary-matrix calibration.
const PRIMARY_AB: [[f32; 2]; 3] = [
    [0.872633, 0.488376],   // Red
    [-0.793304, 0.608826],  // Green
    [-0.103625, -0.994616], // Blue
];

/// The panel's sliders normalised to [-1, 1]: ShadowTint, the three primary
/// hues, the three primary saturations. ShadowTint is the single
/// green(-)/magenta(+) slider; the struct's `shadows.hue/saturation` are not
/// read.
fn sliders(cal: &CameraCalibration) -> (f32, [f32; 3], [f32; 3]) {
    (
        cal.shadows.tint.clamp(-100.0, 100.0) / 100.0,
        [
            cal.red_hue.clamp(-100.0, 100.0) / 100.0,
            cal.green_hue.clamp(-100.0, 100.0) / 100.0,
            cal.blue_hue.clamp(-100.0, 100.0) / 100.0,
        ],
        [
            cal.red_saturation.clamp(-100.0, 100.0) / 100.0,
            cal.green_saturation.clamp(-100.0, 100.0) / 100.0,
            cal.blue_saturation.clamp(-100.0, 100.0) / 100.0,
        ],
    )
}

/// The identity gate of [`apply`].
fn is_identity(cal: &CameraCalibration) -> bool {
    let (tint, prim_hue, prim_sat) = sliders(cal);
    tint.abs() <= 1e-4
        && prim_hue.iter().all(|v| v.abs() <= 1e-4)
        && prim_sat.iter().all(|v| v.abs() <= 1e-4)
}

/// Apply a preset's primary tweaks in OkLCh. Per primary: a Hue rotation + Saturation scale
/// of the (a,b) chroma vector, weighted by membership in that primary's hue
/// band, additive across primaries (no normalisation). ShadowTint adds a
/// luminance-weighted green<->magenta push along Oklab `a`, also on neutral
/// shadows (it is a cast). Oklab L is never shifted.
pub(super) fn apply(image: &mut LinearImage, cal: &CameraCalibration) {
    let (tint, prim_hue, prim_sat) = sliders(cal);
    if is_identity(cal) {
        return;
    }

    // Hoist per-primary axis + rotation + sat gain.
    let mut ax = [0.0_f32; 3];
    let mut ay = [0.0_f32; 3];
    let mut cphi_m1 = [0.0_f32; 3];
    let mut sphi = [0.0_f32; 3];
    let mut satk = [0.0_f32; 3];
    for i in 0..3 {
        ax[i] = PRIMARY_AB[i][0];
        ay[i] = PRIMARY_AB[i][1];
        let phi = prim_hue[i] * K_PRIM_HUE_RAD;
        cphi_m1[i] = phi.cos() - 1.0; // R_i - I -> identity contributes 0
        sphi[i] = phi.sin();
        satk[i] = prim_sat[i] * K_PRIM_SAT;
    }
    // ShadowTint pushes along Oklab `a` (magenta = +a, green = -a).
    let tint_a = tint * K_SHADOW_TINT;

    let zero = f32x8::splat(0.0);
    let one = f32x8::splat(1.0);
    let eps = f32x8::splat(1e-6);
    let cos_half = f32x8::splat(COS_HALF);
    let inv_band = f32x8::splat(1.0 / (1.0 - COS_HALF));
    let c_lo = f32x8::splat(C_LO);
    let inv_c_span = f32x8::splat(1.0 / (C_HI - C_LO));
    let two = f32x8::splat(2.0);
    let three = f32x8::splat(3.0);
    let inv_shadow_l = f32x8::splat(1.0 / SHADOW_L_HI);
    let tint_a_l = f32x8::splat(tint_a);

    let axl: [f32x8; 3] = std::array::from_fn(|i| f32x8::splat(ax[i]));
    let ayl: [f32x8; 3] = std::array::from_fn(|i| f32x8::splat(ay[i]));
    let cphim1l: [f32x8; 3] = std::array::from_fn(|i| f32x8::splat(cphi_m1[i]));
    let sphil: [f32x8; 3] = std::array::from_fn(|i| f32x8::splat(sphi[i]));
    let satkl: [f32x8; 3] = std::array::from_fn(|i| f32x8::splat(satk[i]));

    let width = image.width as usize;

    process_oklab_simd(&mut image.pixels, width, |big_l, a, b| {
        let chroma = (a * a + b * b).sqrt();
        let achromatic = eps.simd_ge(chroma);
        let safe_c = achromatic.select(one, chroma);
        let inv_chroma = one / safe_c;

        // Additive per-primary accumulation: M = I + Σ w*(R_i-I),
        // sat = Σ w*satk.
        let mut m00 = one;
        let mut m01 = zero;
        let mut m10 = zero;
        let mut m11 = one;
        let mut sm = zero;
        for i in 0..3 {
            let cos_ang = (a * axl[i] + b * ayl[i]) * inv_chroma;
            let inside = cos_ang.simd_ge(cos_half);
            let w = inside.select(((cos_ang - cos_half) * inv_band).max(zero).min(one), zero);
            m00 += w * cphim1l[i];
            m11 += w * cphim1l[i];
            m01 -= w * sphil[i];
            m10 += w * sphil[i];
            sm += w * satkl[i];
        }
        let sat_mult = one + sm;
        let pa = (m00 * a + m01 * b) * sat_mult;
        let pb = (m10 * a + m11 * b) * sat_mult;

        // Chroma gate: per-primary effect only on coloured pixels.
        let t = ((chroma - c_lo) * inv_c_span).max(zero).min(one);
        let gate = t * t * (three - two * t);
        let g = achromatic.select(zero, gate);
        let inv_g = one - g;
        let ga = a * inv_g + pa * g;
        let gb = b * inv_g + pb * g;

        // ShadowTint: luminance-weighted green<->magenta push along `a`,
        // applied even to neutral shadows (a cast), AFTER the gate.
        let shadow_w = (one - (big_l * inv_shadow_l)).max(zero).min(one);
        let (na, nb) = crate::operators::basic::vibrance_saturation::bound_ab_to_ap1(
            big_l,
            ga + shadow_w * tint_a_l,
            gb,
            chroma,
        );
        (big_l, na, nb)
    });
}
