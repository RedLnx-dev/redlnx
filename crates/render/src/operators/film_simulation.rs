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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Fujifilm-style film simulation presets (Provia, Velvia, Acros, ...).
// Each preset is a small bundle of (saturation, contrast slope, warm/cool
// shift, B&W channel weights). The pixel is interpolated between the
// untouched original and the fully-processed preset using
// `film_simulation_strength` in [-100, +100] (negative attenuates beyond
// neutral, positive amplifies past 1.0).
//
// Hand-tuned coefficients: not pixel-exact to the in-camera JPEG, but
// recognisable.

use rayon::prelude::*;
use redlnx_common::{CameraProfile, FilmSimulation};

use crate::pipeline::LinearImage;

/// Per-hue HSV tweak applied after the base saturation/contrast pass.
/// `center_deg` is the center hue of the band, `half_width_deg` the
/// cos² falloff half-width. `sat_mul` scales saturation inside the
/// band (1.0 = no change), `hue_shift_deg` rotates hue, `lum_mul`
/// scales luminance.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HueShift {
    pub(crate) center_deg: f32,
    pub(crate) half_width_deg: f32,
    pub(crate) sat_mul: f32,
    pub(crate) hue_shift_deg: f32,
    pub(crate) lum_mul: f32,
}

/// Color science preset assembled at compile time per FilmSimulation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FilmPreset {
    /// Multiplier applied to RGB chroma deviation from mean. >1 saturates,
    /// <1 desaturates, 0 = grayscale.
    pub(crate) saturation: f32,
    /// S-curve slope at mid-gray, log2 units (0 = identity).
    pub(crate) contrast: f32,
    /// Warm-cool shift on RGB endpoints: positive warms, negative cools.
    pub(crate) warmth: f32,
    /// Black-point lift. Positive raises shadows (faded look).
    pub(crate) shadow_lift: f32,
    /// Convert to monochrome with custom channel weights.
    pub(crate) bw_weights: Option<[f32; 3]>,
    /// Optional toning (sepia / split-tone hue, 0..1).
    pub(crate) toning: Option<[f32; 3]>,
    /// Up to 4 hue-band HSV nudges applied after the global passes.
    /// `[None]` means no per-hue tweak. Approximates the DCP HSV LUT on
    /// skin, blue and foliage. The strengths are fitted on reference scenes
    /// to the falloff direction of [`hue_band_weight`]; change one only
    /// against a reference render, not by eye.
    pub(crate) hue_shifts: [Option<HueShift>; 4],
}

pub(crate) const ID: FilmPreset = FilmPreset {
    saturation: 1.0,
    contrast: 0.0,
    warmth: 0.0,
    shadow_lift: 0.0,
    bw_weights: None,
    toning: None,
    hue_shifts: [None, None, None, None],
};

/// FilmSimulation of a `crs:CameraProfile` name, for XMPs without
/// `crs:FilmMode`. `None` for profiles with no simulation (non-Fuji).
pub fn film_sim_from_camera_profile(profile: &CameraProfile) -> Option<FilmSimulation> {
    Some(match profile {
        CameraProfile::FujifilmProvia => FilmSimulation::Provia,
        CameraProfile::FujifilmVelvia => FilmSimulation::Velvia,
        CameraProfile::FujifilmAstia => FilmSimulation::Astia,
        CameraProfile::FujifilmClassicChrome => FilmSimulation::ClassicChrome,
        CameraProfile::FujifilmClassicNeg => FilmSimulation::ClassicNeg,
        CameraProfile::FujifilmProNegHi => FilmSimulation::ProNegHi,
        CameraProfile::FujifilmProNegStd => FilmSimulation::ProNegStd,
        CameraProfile::FujifilmEterna => FilmSimulation::Eterna,
        CameraProfile::FujifilmEternaBleachBypass => FilmSimulation::EternaBleachBypass,
        CameraProfile::FujifilmNostalgicNeg => FilmSimulation::NostalgicNeg,
        CameraProfile::FujifilmRealaAce => FilmSimulation::RealaAce,
        CameraProfile::FujifilmAcros => FilmSimulation::Acros,
        CameraProfile::FujifilmAcrosYe => FilmSimulation::AcrosYe,
        CameraProfile::FujifilmAcrosR => FilmSimulation::AcrosR,
        CameraProfile::FujifilmAcrosG => FilmSimulation::AcrosG,
        CameraProfile::FujifilmMonochrome => FilmSimulation::Monochrome,
        CameraProfile::FujifilmMonochromeYe => FilmSimulation::MonochromeYellow,
        CameraProfile::FujifilmMonochromeR => FilmSimulation::MonochromeRed,
        CameraProfile::FujifilmMonochromeG => FilmSimulation::MonochromeGreen,
        CameraProfile::FujifilmSepia | CameraProfile::SonySepia => FilmSimulation::Sepia,
        _ => return None,
    })
}

/// A named profile remains effective when a sidecar omits FilmMode. Explicit
/// simulation settings win; imported DCPs clear that transient field upstream.
pub fn effective_simulation(adj: &redlnx_common::DevelopSettings) -> Option<FilmSimulation> {
    adj.film_simulation
        .or_else(|| film_sim_from_camera_profile(&adj.camera_profile))
}

// Part of the preset coefficients below: must not follow the working-space
// LUMA_*.
use crate::color::REC709_LUMA;

pub(crate) fn preset_for(sim: FilmSimulation) -> FilmPreset {
    // Hand-tuned coefficients, kept mild: stacked with saturation, vibrance
    // and contrast they must not clip; the tone map folds what still exceeds
    // 1.0.
    match sim {
        FilmSimulation::Provia => FilmPreset {
            saturation: 1.02,
            contrast: 0.05,
            ..ID
        },
        FilmSimulation::Velvia => FilmPreset {
            // Strong colour, blues pushed hardest; WB carries a +1R/-1B
            // warm shift.
            saturation: 1.28,
            contrast: 0.14,
            warmth: 0.03,
            hue_shifts: [
                // Reds: significant punch.
                Some(HueShift {
                    center_deg: 0.0,
                    half_width_deg: 25.0,
                    sat_mul: 1.102,
                    hue_shift_deg: 0.0,
                    lum_mul: 1.0,
                }),
                // Greens: foliage pop, the Velvia signature.
                Some(HueShift {
                    center_deg: 120.0,
                    half_width_deg: 50.0,
                    sat_mul: 1.103,
                    hue_shift_deg: 0.0,
                    lum_mul: 1.0,
                }),
                // Blues: Color Chrome Effect Blue = Strong -> sky pop.
                Some(HueShift {
                    center_deg: 220.0,
                    half_width_deg: 40.0,
                    sat_mul: 1.040,
                    hue_shift_deg: 0.0,
                    lum_mul: 0.996,
                }),
                None,
            ],
            ..ID
        },
        FilmSimulation::Astia => FilmPreset {
            // Astia recipes (Super HG): Color +2, mild Highlight +2 /
            // Shadow +1 S-curve, occasional Fluorescent 2 -3R/-1B WB
            // for the slight cool/clean cast. Skin is the focus.
            saturation: 1.10,
            contrast: 0.08,
            warmth: 0.0,
            hue_shifts: [
                // Skin glow: Astia's main selling point. Warm + soft.
                Some(HueShift {
                    center_deg: 25.0,
                    half_width_deg: 30.0,
                    sat_mul: 1.013,
                    hue_shift_deg: 0.1,
                    lum_mul: 1.003,
                }),
                // Greens: soft pop, less aggressive than Velvia.
                Some(HueShift {
                    center_deg: 120.0,
                    half_width_deg: 45.0,
                    sat_mul: 1.057,
                    hue_shift_deg: 0.0,
                    lum_mul: 1.0,
                }),
                None,
                None,
            ],
            ..ID
        },
        FilmSimulation::ClassicChrome => FilmPreset {
            // Measured on a 41-shot Fuji X-H2 batch with `crs:CameraProfile=
            // Camera CLASSIC CHROME` against reference renders: skin, white
            // shirts, defocused vegetation. WB +1R/-1B is the signature of
            // the published Classic Chrome recipes.
            saturation: 1.00,
            contrast: 0.15,
            warmth: 0.02,
            shadow_lift: 0.015,
            hue_shifts: [
                // Skin / orange: the defining Classic Chrome warm-glow.
                Some(HueShift {
                    center_deg: 25.0,
                    half_width_deg: 35.0,
                    sat_mul: 1.015,
                    hue_shift_deg: -0.4,
                    lum_mul: 1.004,
                }),
                // Reds (lipstick, rosé, brick): slight warm shift and
                // moderate sat, in a band apart from skin.
                Some(HueShift {
                    center_deg: 0.0,
                    half_width_deg: 18.0,
                    sat_mul: 1.137,
                    hue_shift_deg: 5.5,
                    lum_mul: 1.0,
                }),
                // Greens: muted but not crushed -- defocused foliage
                // blotches as soon as this band bites too hard.
                Some(HueShift {
                    center_deg: 120.0,
                    half_width_deg: 50.0,
                    sat_mul: 0.930,
                    hue_shift_deg: 0.0,
                    lum_mul: 0.988,
                }),
                // Blues / cyan: cooler teal shift, saturation mostly
                // preserved -- a deeper cut here reads as broken.
                Some(HueShift {
                    center_deg: 220.0,
                    half_width_deg: 45.0,
                    sat_mul: 0.974,
                    hue_shift_deg: -2.3,
                    lum_mul: 0.990,
                }),
            ],
            ..ID
        },
        FilmSimulation::ProNegHi => FilmPreset {
            saturation: 0.97,
            contrast: 0.10,
            ..ID
        },
        FilmSimulation::ProNegStd => FilmPreset {
            saturation: 0.93,
            contrast: 0.04,
            ..ID
        },
        FilmSimulation::ClassicNeg => FilmPreset {
            saturation: 0.90,
            contrast: 0.08,
            warmth: -0.02,
            shadow_lift: 0.015,
            ..ID
        },
        FilmSimulation::Eterna => FilmPreset {
            saturation: 0.80,
            contrast: -0.06,
            shadow_lift: 0.03,
            ..ID
        },
        FilmSimulation::EternaBleachBypass => FilmPreset {
            saturation: 0.65,
            contrast: 0.20,
            ..ID
        },
        FilmSimulation::NostalgicNeg => FilmPreset {
            saturation: 0.90,
            contrast: 0.05,
            warmth: 0.04,
            shadow_lift: 0.02,
            ..ID
        },
        FilmSimulation::RealaAce => FilmPreset {
            saturation: 0.98,
            contrast: 0.06,
            ..ID
        },

        // Acros family: standard B&W luma + filter-tinted channel weights.
        FilmSimulation::Acros => FilmPreset {
            saturation: 0.0,
            contrast: 0.15,
            bw_weights: Some([0.30, 0.59, 0.11]),
            ..ID
        },
        FilmSimulation::AcrosYellow | FilmSimulation::AcrosYe => FilmPreset {
            saturation: 0.0,
            contrast: 0.15,
            bw_weights: Some([0.45, 0.50, 0.05]),
            ..ID
        },
        FilmSimulation::AcrosRed | FilmSimulation::AcrosR => FilmPreset {
            saturation: 0.0,
            contrast: 0.18,
            bw_weights: Some([0.70, 0.27, 0.03]),
            ..ID
        },
        FilmSimulation::AcrosGreen | FilmSimulation::AcrosG => FilmPreset {
            saturation: 0.0,
            contrast: 0.15,
            bw_weights: Some([0.18, 0.72, 0.10]),
            ..ID
        },

        // Plain monochrome family: a touch softer than Acros.
        FilmSimulation::Monochrome => FilmPreset {
            saturation: 0.0,
            contrast: 0.08,
            bw_weights: Some([0.30, 0.59, 0.11]),
            ..ID
        },
        FilmSimulation::MonochromeYellow => FilmPreset {
            saturation: 0.0,
            contrast: 0.08,
            bw_weights: Some([0.45, 0.50, 0.05]),
            ..ID
        },
        FilmSimulation::MonochromeRed => FilmPreset {
            saturation: 0.0,
            contrast: 0.10,
            bw_weights: Some([0.70, 0.27, 0.03]),
            ..ID
        },
        FilmSimulation::MonochromeGreen => FilmPreset {
            saturation: 0.0,
            contrast: 0.08,
            bw_weights: Some([0.18, 0.72, 0.10]),
            ..ID
        },
        FilmSimulation::Sepia => FilmPreset {
            saturation: 0.0,
            contrast: 0.05,
            bw_weights: Some(REC709_LUMA),
            // Sepia tone: warm yellow-brown.
            toning: Some([1.0, 0.85, 0.65]),
            ..ID
        },
    }
}

/// The operator's own identity gate, so a caller that must know whether this
/// row writes reads the same condition the `None` arm below returns on. A
/// selected simulation at strength 0 is not identity: the preset still
/// applies.
pub fn is_identity(sim: Option<FilmSimulation>, convert_to_grayscale: bool) -> bool {
    sim.is_none() && !convert_to_grayscale
}

pub fn apply(
    image: &mut LinearImage,
    sim: Option<FilmSimulation>,
    strength: i32,
    convert_to_grayscale: bool,
) {
    let mut preset = match sim {
        Some(s) => preset_for(s),
        None => {
            if convert_to_grayscale {
                FilmPreset {
                    saturation: 0.0,
                    // No contrast: this row runs before Exposure, so a gamma
                    // contrast here crushes a pushed RAW toward black.
                    contrast: 0.0,
                    bw_weights: Some(REC709_LUMA),
                    ..ID
                }
            } else {
                return;
            }
        }
    };
    if convert_to_grayscale {
        preset.saturation = 0.0;
        if preset.bw_weights.is_none() {
            preset.bw_weights = Some(REC709_LUMA);
        }
    }

    // Strength: 0 = full preset, ±100 = scaled effect. We interpret -100
    // as half effect, +100 as 1.5x effect.
    let s = (strength.clamp(-100, 100) as f32 / 100.0) * 0.5;
    let intensity = (1.0 + s).max(0.0);

    let bw = preset.bw_weights;
    let toning = preset.toning;
    let contrast_strength = preset.contrast * intensity;
    let hue_shifts = preset.hue_shifts;

    image.pixels.par_iter_mut().for_each(|px| {
        // Step 1: monochrome conversion (if any).
        let mut working = if let Some(weights) = bw {
            let luma = weights[0] * px[0] + weights[1] * px[1] + weights[2] * px[2];
            [luma, luma, luma]
        } else {
            *px
        };

        // Step 2: saturation around per-pixel mean.
        let sat = 1.0 + (preset.saturation - 1.0) * intensity;
        if (sat - 1.0).abs() > 1e-4 {
            let mean = (working[0] + working[1] + working[2]) / 3.0;
            for v in working.iter_mut() {
                *v = mean + (*v - mean) * sat;
            }
        }

        // Step 3: gentle contrast in gamma space; channels outside 0..1
        // are left untouched for the tone mapper.
        if contrast_strength.abs() > 1e-4 {
            for w in working.iter_mut() {
                crate::color::apply_gamma_contrast_preserving_negative(w, contrast_strength);
            }
        }

        // Step 4: shadow lift (faded look).
        if preset.shadow_lift > 1e-4 {
            for w in working.iter_mut() {
                let v = *w;
                let lift = preset.shadow_lift * intensity * (1.0 - v.clamp(0.0, 1.0));
                *w = v + lift * 0.5;
            }
        }

        // Step 4b: per-hue HSV nudges (DCP LUT approximation); not on B&W,
        // where the hue of a grey pixel is undefined.
        if bw.is_none() {
            let any_shift = hue_shifts.iter().any(|s| s.is_some());
            if any_shift && working.iter().all(|&channel| channel >= 0.0) {
                let (mut h, mut s, mut v) = rgb_to_hsv(working);
                if v > 0.005 && s > 0.02 {
                    for shift in hue_shifts.iter().flatten() {
                        let w =
                            hue_band_weight(h, shift.center_deg, shift.half_width_deg) * intensity;
                        if w < 1e-4 {
                            continue;
                        }
                        h = (h + shift.hue_shift_deg * w).rem_euclid(360.0);
                        s = (s * (1.0 + (shift.sat_mul - 1.0) * w)).clamp(0.0, 1.0);
                        v = (v * (1.0 + (shift.lum_mul - 1.0) * w)).max(0.0);
                    }
                    working = hsv_to_rgb(h, s, v);
                }
            }
        }

        // Step 5: warmth shift along the blue-yellow axis.
        if preset.warmth.abs() > 1e-4 {
            let w = preset.warmth * intensity;
            working[0] *= 1.0 + w * 0.05;
            working[2] *= 1.0 - w * 0.05;
        }

        // Step 6: optional toning (sepia / split tone).
        if let Some(t) = toning {
            let luma = REC709_LUMA[0] * working[0]
                + REC709_LUMA[1] * working[1]
                + REC709_LUMA[2] * working[2];
            for c in 0..3 {
                working[c] = luma * t[c];
            }
        }

        // The preset's saturation and per-channel contrast carry saturated colours
        // past AP1, where the Output Transform clamp washes them out.
        *px = crate::operators::basic::vibrance_saturation::bound_push_to_ap1(*px, working);
    });
}

// ---------------------------------------------------------------------
// HSV helpers + hue band weight, local to this module.
// ---------------------------------------------------------------------

fn rgb_to_hsv(rgb: [f32; 3]) -> (f32, f32, f32) {
    let r = rgb[0];
    let g = rgb[1];
    let b = rgb[2];
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let v = max;
    if max <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let d = max - min;
    let s = d / max;
    if d <= 1e-6 {
        return (0.0, 0.0, v);
    }
    let h_unit = if (max - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let h_deg = (h_unit * 60.0).rem_euclid(360.0);
    (h_deg, s, v)
}

fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r1 + m, g1 + m, b1 + m]
}

/// cos² falloff on a circular hue distance: weight 1 at center, 0 at the
/// half-width edge, as the twin in `colour::camera_profile_presets`. Must stay
/// continuous at the edge: a step there turns one ulp of hue into a full-scale
/// colour difference on near-clipped highlights, whose hue a clamp pins on a
/// band edge. The strengths in `preset_for` are fitted to this direction.
fn hue_band_weight(hue: f32, center: f32, half_width: f32) -> f32 {
    let raw_d = (hue - center).rem_euclid(360.0);
    let d = raw_d.min(360.0 - raw_d);
    if d >= half_width {
        return 0.0;
    }
    let t = d / half_width;
    let c = (t * std::f32::consts::FRAC_PI_2).cos();
    c * c
}
