// File - camera_profile_presets.rs - baked CameraProfile baseline presets (Neutral / Standard / Landscape / Portrait / Monochrome).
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
// Algorithm: baked CameraProfile baseline presets:
//   1. Neutral    — no preset; the dispatcher returns before any math.
//   2. Standard   — gentle saturation and warm shadow character.
//   3. Landscape  — selective hue-band and calibration-primary punch.
//   4. Portrait   — skin-tone wedge: saturation protection and a warm
//                   shadow lift inside the skin region.
//   5. Monochrome — Acros-style channel mixer.
//
// Character only: tonality belongs to the CAM ODT and the unified tone curve
// downstream, so every shipped preset has an identity tone curve and
// `contrast_slope = 0`; a tone term here would apply the tone mapping twice.
// The character numbers are tuned by eye.
//
// Spatially uniform per-pixel colour transform, X-Trans-safe.
//
// Algorithm credits: see NOTICE —
//   darktable basecurve.c (GPL-3.0-or-later) — parametric S-curve model
//   Lumariver Profile Designer community DCP outputs (CC-BY 4.0) — tone shape
//   Pat David PIXLS.US skin-tone DCP collection (CC-BY 4.0) — Portrait wedge
//   `crs:` PV2012 XMP fields (public spec) — param surface reference
//   Fuji Acros math (RedLnx own, operators/film_simulation.rs) — Monochrome
//   Math is RedLnx-original AGPL-3.0, not a derived work of any single source.

use rayon::prelude::*;
use redlnx_common::CameraCalibration;
use redlnx_common::utils::smoothstep;

use crate::color::{apply_gamma_contrast_preserving_negative, srgb_decode, srgb_encode};
use crate::oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb};
use crate::pipeline::LinearImage;

// =====================================================================
// Public selector + dispatcher API surface
// =====================================================================

/// Baseline selector; `Neutral` runs no math.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraProfileBaseline {
    /// No preset applied.
    Neutral,
    /// Gentle baseline character.
    Standard,
    /// Standard's character with its own saturation, under the measured
    /// reference tone curve (`profile_curve.rs`): the base of an imported
    /// develop.
    StandardCompatible,
    /// Selective punch on foliage and skies.
    Landscape,
    /// Standard plus the skin-tone wedge.
    Portrait,
    /// Acros-style channel mixer.
    Monochrome,
}

/// Apply the selected baseline preset to the linear scene-referred buffer.
pub fn apply_baseline(image: &mut LinearImage, baseline: CameraProfileBaseline) {
    match baseline {
        CameraProfileBaseline::Neutral => {
            // No-op by design.
        }
        CameraProfileBaseline::Standard => apply_preset(image, &STANDARD),
        CameraProfileBaseline::StandardCompatible => apply_preset(image, &STANDARD_COMPATIBLE),
        CameraProfileBaseline::Landscape => apply_preset(image, &LANDSCAPE),
        CameraProfileBaseline::Portrait => apply_preset(image, &PORTRAIT),
        CameraProfileBaseline::Monochrome => apply_monochrome(image, &MONOCHROME_ACROS_STANDARD),
    }
}

// =====================================================================
// Struct definitions
// =====================================================================

/// Per-hue HSV tweak applied after the global saturation pass. Same shape as
/// `film_simulation::HueShift`, duplicated on purpose: the two layers stay
/// independent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HueShift {
    /// Center hue of the band, degrees on a 0..360 wheel.
    pub center_deg: f32,
    /// cos² falloff half-width in degrees.
    pub half_width_deg: f32,
    /// Saturation multiplier inside the band (1.0 = no change).
    pub sat_mul: f32,
    /// Hue rotation inside the band, degrees.
    pub hue_shift_deg: f32,
    /// Luminance multiplier inside the band (1.0 = no change).
    pub lum_mul: f32,
}

/// Parametric S-curve params for the preset tone curve. Identity =
/// (shadow_lift = 0, highlight_rolloff = 0, midtone_slope = 1.0,
/// black_lift = 0, white_endpoint = 0, black_endpoint = 0).
/// Sign convention for highlight_rolloff: positive = compress, negative = lift.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ToneCurveParams {
    /// Shadow lift, zones 2-3 (encoded luma). Positive lifts.
    pub shadow_lift: f32,
    /// Highlight rolloff, zones 7-8. Positive compresses, negative lifts.
    pub highlight_rolloff: f32,
    /// Mid-tone S-curve slope. 1.0 = linear, >1 = contrast S-curve.
    pub midtone_slope: f32,
    /// Black-point lift, zones 0-1.
    pub black_lift: f32,
    /// Whites endpoint, zones 9-10 (positive lifts the white end).
    pub white_endpoint: f32,
    /// Blacks endpoint, zone 0 (positive lifts, negative clips more).
    pub black_endpoint: f32,
}

impl ToneCurveParams {
    /// Identity tone curve: the generated LUT equals the input ramp.
    pub const IDENTITY: ToneCurveParams = ToneCurveParams {
        shadow_lift: 0.0,
        highlight_rolloff: 0.0,
        midtone_slope: 1.0,
        black_lift: 0.0,
        white_endpoint: 0.0,
        black_endpoint: 0.0,
    };
}

/// A directional chroma push in OkLCh space. Identity = magnitude 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ChromaPush {
    /// Hue direction of the push, degrees in the Oklab (a,b) plane.
    /// 0° = +a (magenta), 90° = +b (yellow), 180° = -a (green), 270° = -b (violet).
    pub direction_deg: f32,
    /// Magnitude in OkLCh chroma units (typically 0..0.05).
    pub magnitude: f32,
}

/// Camera-primary tweaks, applied through `camera_profile_primaries::apply`
/// after the pixel loop.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CalibrationAdjustments {
    pub red_hue: f32,
    pub red_sat: f32,
    pub green_hue: f32,
    pub green_sat: f32,
    pub blue_hue: f32,
    pub blue_sat: f32,
    pub shadow_tint: f32,
}

/// Skin-tone wedge (Portrait only): dual-band cos² hue weight that holds
/// skin back from the preset's saturation push and adds a warm shadow lift
/// inside the skin region.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SkinToneWedge {
    /// Primary skin hue band (HSV degrees).
    pub primary_center_deg: f32,
    pub primary_half_width_deg: f32,
    /// Secondary skin hue band (deeper skin).
    pub secondary_center_deg: f32,
    pub secondary_half_width_deg: f32,
    /// Saturation multiplier inside the wedge (<1.0 holds skin below the preset's
    /// overall boost).
    pub sat_protection: f32,
    /// Warm shadow lift inside the skin region.
    pub warm_shadow_lift: f32,
}

/// Saturation that follows the pixel's lightness inside a hue band: the
/// global saturation is multiplied by `dark` up to Oklab L `from`, by `bright`
/// from `to`, on a smoothstep between, weighted by a cos² band on Oklab hue.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LightnessSaturation {
    pub from: f32,
    pub to: f32,
    pub dark: f32,
    pub bright: f32,
    pub hue_center_deg: f32,
    pub hue_half_width_deg: f32,
}

impl LightnessSaturation {
    /// Multiplier of the global saturation for a pixel; a grey pixel keeps 1.
    fn gain(&self, pixel: [f32; 3]) -> f32 {
        let [l, a, b] = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
        if a.hypot(b) <= 1e-6 {
            return 1.0;
        }
        let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
        let weight = hue_band_weight(hue, self.hue_center_deg, self.hue_half_width_deg);
        let along = self.dark + (self.bright - self.dark) * smoothstep(self.from, self.to, l);
        1.0 + weight * (along - 1.0)
    }

    /// Keyed on the lightness after a later scene-linear gain of
    /// `2^exposure_ev`: Oklab L scales by the cube root of a gain, so the
    /// knots move by `2^(-exposure_ev / 3)`.
    fn after_exposure(self, exposure_ev: f32) -> Self {
        let scale = (exposure_ev / 3.0).exp2();
        Self {
            from: self.from / scale,
            to: self.to / scale,
            ..self
        }
    }
}

/// Baseline CameraProfile preset bundle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CameraProfilePreset {
    pub tone_curve: ToneCurveParams,
    /// Uniform saturation multiplier. 1.0 = identity.
    pub saturation_overall: f32,
    /// Lightness-dependent factor on `saturation_overall`. None on every
    /// preset but Standard Compatible.
    pub lightness_saturation: Option<LightnessSaturation>,
    /// Global contrast slope at mid-grey, log2 units. 0 = identity.
    pub contrast_slope: f32,
    /// Up to 4 hue-band tweaks applied after the global passes.
    pub hue_bands: [Option<HueShift>; 4],
    pub shadow_chroma_push: ChromaPush,
    pub highlight_chroma_push: ChromaPush,
    /// Portrait-only refinement. None on the other presets.
    pub skin_wedge: Option<SkinToneWedge>,
    /// Optional calibration primary tweaks.
    pub calibration: Option<CalibrationAdjustments>,
}

/// The lightness-dependent saturation of `baseline` as the baseline row applies
/// it, at Exposure 0, and as it reads after the Exposure slider, which the tone
/// stage applies later as a gain of `2^exposure_ev`: the reference's colour
/// follows a tone curve that sits after exposure. `None` when nothing moves:
/// no such saturation, or Exposure 0.
pub(crate) fn exposure_lightness(
    baseline: CameraProfileBaseline,
    exposure_ev: f32,
) -> Option<(LightnessSaturation, LightnessSaturation)> {
    let at_zero = match baseline {
        CameraProfileBaseline::StandardCompatible => STANDARD_COMPATIBLE.lightness_saturation?,
        _ => return None,
    };
    (exposure_ev != 0.0).then(|| (at_zero, at_zero.after_exposure(exposure_ev)))
}

/// Carry the baseline's lightness-dependent saturation from Exposure 0 to the
/// develop's Exposure: each pixel's saturation scales by the gain after
/// Exposure over the gain at Exposure 0, read on the pixel as it arrives. Its
/// own row, after the checkpoints an Exposure edit reuses (`op_table`), so the
/// baseline row never reads Exposure. Identity at Exposure 0.
pub fn apply_lightness_exposure(
    image: &mut LinearImage,
    baseline: CameraProfileBaseline,
    exposure_ev: f32,
) {
    let Some((at_zero, exposed)) = exposure_lightness(baseline, exposure_ev) else {
        return;
    };
    image.pixels.par_iter_mut().for_each(|px| {
        let ratio = exposed.gain(*px) / at_zero.gain(*px);
        let mean = (px[0] + px[1] + px[2]) / 3.0;
        for v in px.iter_mut() {
            *v = mean + (*v - mean) * ratio;
        }
    });
}

/// Monochrome preset. Disjoint from CameraProfilePreset.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MonochromePreset {
    pub r_weight: f32,
    pub g_weight: f32,
    pub b_weight: f32,
    pub tone_curve: ToneCurveParams,
    pub toning: Option<ChromaPush>,
}

// =====================================================================
// Baked preset constants. Scale: 1 slider point = 0.001 encoded luma.
// =====================================================================

/// Warm shadow character shared by Standard, Landscape and Portrait, aimed at
/// Oklab 85° (yellow-warm). At 25° (red-magenta in Oklab) grey asphalt went
/// rosy and blue-grey clouds turned violet.
const WARM_SHADOW_PUSH: ChromaPush = ChromaPush {
    direction_deg: 85.0,
    magnitude: 0.004,
};

/// Standard: the warm shadow push and restrained saturation (-3 overall, a
/// further -3 on red/orange), tuned by eye on the bundled body calibrations.
/// Re-aiming the look means rebaking this constant, never an env knob.
pub(crate) const STANDARD: CameraProfilePreset = CameraProfilePreset {
    tone_curve: ToneCurveParams::IDENTITY,
    saturation_overall: 0.97, // Saturation -3
    lightness_saturation: None,
    contrast_slope: 0.0,
    hue_bands: [
        Some(HueShift {
            // Red / orange: slightly less vivid.
            center_deg: 20.0,
            half_width_deg: 35.0,
            sat_mul: 0.97,
            hue_shift_deg: 0.0,
            lum_mul: 1.0,
        }),
        None,
        None,
        None,
    ],
    shadow_chroma_push: WARM_SHADOW_PUSH,
    highlight_chroma_push: ChromaPush {
        direction_deg: 0.0,
        magnitude: 0.0,
    },
    skin_wedge: None,
    calibration: None,
};

/// Standard Compatible: Standard's character with saturation lowered to
/// offset the chroma the steeper per-channel reference tone curve
/// (`profile_curve.rs`) adds. Measured on reference renders: 0.84 centres
/// foliage, sky and blue, 0.92 on red / orange brings skin down with them.
/// The reference's colour follows its tone curve: warm and green colours are
/// less saturated in the shadows and more in the highlights than one
/// saturation gives, sky and blue are not (`lightness_saturation`, measured
/// on reference renders of 27 photos at zero sliders).
pub(crate) const STANDARD_COMPATIBLE: CameraProfilePreset = CameraProfilePreset {
    saturation_overall: 0.84,
    lightness_saturation: Some(LightnessSaturation {
        from: 0.45,
        to: 0.85,
        dark: 0.91,
        bright: 1.33,
        hue_center_deg: 60.0,
        hue_half_width_deg: 100.0,
    }),
    hue_bands: [
        Some(HueShift {
            // Standard's red / orange band.
            center_deg: 20.0,
            half_width_deg: 35.0,
            sat_mul: 0.92,
            hue_shift_deg: 0.0,
            lum_mul: 1.0,
        }),
        None,
        None,
        None,
    ],
    ..STANDARD
};

/// Landscape: character from hue bands (orange/green/blue saturation and
/// luminance) and calibration primaries (green +6, blue -4), +7 saturation over
/// Standard, with Standard's warm shadow push underneath. Tuned by eye.
pub(crate) const LANDSCAPE: CameraProfilePreset = CameraProfilePreset {
    tone_curve: ToneCurveParams::IDENTITY,
    saturation_overall: 1.04, // Standard's 0.97 x 1.07
    lightness_saturation: None,
    contrast_slope: 0.0,
    hue_bands: [
        Some(HueShift {
            // Orange: Sat +3, Lum -4
            center_deg: 30.0,
            half_width_deg: 30.0,
            sat_mul: 1.03,
            hue_shift_deg: 0.0,
            lum_mul: 0.96,
        }),
        Some(HueShift {
            // Green: Sat +6, Lum -2
            center_deg: 120.0,
            half_width_deg: 30.0,
            sat_mul: 1.06,
            hue_shift_deg: 0.0,
            lum_mul: 0.98,
        }),
        Some(HueShift {
            // Blue: deeper skies, Sat +5, Lum -3
            center_deg: 240.0,
            half_width_deg: 30.0,
            sat_mul: 1.05,
            hue_shift_deg: 0.0,
            lum_mul: 0.97,
        }),
        None,
    ],
    shadow_chroma_push: WARM_SHADOW_PUSH, // Standard's warm shadow character
    highlight_chroma_push: ChromaPush {
        direction_deg: 0.0,
        magnitude: 0.0,
    },
    skin_wedge: None,
    calibration: Some(CalibrationAdjustments {
        red_hue: 0.0,
        red_sat: 0.0,
        green_hue: 0.0,
        green_sat: 6.0, // Green primary +6
        blue_hue: 0.0,
        blue_sat: -4.0, // Blue primary -4
        shadow_tint: 0.0,
    }),
};

/// Portrait: the skin-tone wedge (primary and secondary bands, saturation
/// protection, warm lift confined to skin), saturation just under Standard,
/// Standard's warm shadow push kept. Tuned by eye.
pub(crate) const PORTRAIT: CameraProfilePreset = CameraProfilePreset {
    tone_curve: ToneCurveParams::IDENTITY,
    saturation_overall: 0.95, // just under Standard's 0.97
    lightness_saturation: None,
    contrast_slope: 0.0,
    hue_bands: [None, None, None, None],
    shadow_chroma_push: WARM_SHADOW_PUSH, // Standard's warm shadow character
    highlight_chroma_push: ChromaPush {
        direction_deg: 0.0,
        magnitude: 0.0,
    },
    skin_wedge: Some(SkinToneWedge {
        primary_center_deg: 25.0,
        primary_half_width_deg: 30.0,
        secondary_center_deg: 15.0,
        secondary_half_width_deg: 12.0,
        sat_protection: 0.93,
        warm_shadow_lift: 0.015,
    }),
    calibration: None,
};

/// Foliage the warm shadow push spares: an Oklab hue band and the chroma at
/// which a pixel is fully spared. Pushed warm, dark greens turn olive (113° ->
/// 107° on a grass frame). Near-grey pixels keep the push: they are the
/// shadows it is meant to warm.
pub(crate) const SHADOW_PUSH_FOLIAGE_HUE_DEG: f32 = 130.0;
pub(crate) const SHADOW_PUSH_FOLIAGE_HALF_WIDTH_DEG: f32 = 70.0;
pub(crate) const SHADOW_PUSH_FOLIAGE_FULL_CHROMA: f32 = 0.02;

/// Share of the shadow push a pixel of Oklab chroma (a, b) keeps.
fn shadow_push_share(a: f32, b: f32) -> f32 {
    let spared = smoothstep(0.0, SHADOW_PUSH_FOLIAGE_FULL_CHROMA, a.hypot(b));
    if spared <= 0.0 {
        return 1.0;
    }
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    let foliage = hue_band_weight(
        hue,
        SHADOW_PUSH_FOLIAGE_HUE_DEG,
        SHADOW_PUSH_FOLIAGE_HALF_WIDTH_DEG,
    );
    1.0 - foliage * spared
}

// Rec.709 luma for the preset tone-curve sampling and the monochrome identity
// check: a calibrated preset look, so it must not follow the working-space
// `color::LUMA_*`.
const REC709_LUMA_R: f32 = crate::color::REC709_LUMA[0];
const REC709_LUMA_G: f32 = crate::color::REC709_LUMA[1];
const REC709_LUMA_B: f32 = crate::color::REC709_LUMA[2];

/// Monochrome: the Acros-style mixer 0.28/0.62/0.10 (not Rec.709) collapses
/// RGB to grey; identity tone curve, no toning.
///
/// `ColorlessLnx` and the maker monochrome profiles (including the imported
/// generic one) map to `UiSelection::Monochrome`, which selects this.
pub(crate) const MONOCHROME_ACROS_STANDARD: MonochromePreset = MonochromePreset {
    r_weight: 0.28,
    g_weight: 0.62,
    b_weight: 0.10,
    tone_curve: ToneCurveParams::IDENTITY,
    toning: None,
};

// =====================================================================
// LUT size constant
// =====================================================================

/// Tone-curve LUT size.
pub(crate) const LUT_SIZE: usize = 1024;

// =====================================================================
// Apply functions
// =====================================================================

/// Apply a colour CameraProfile preset (Standard / Landscape / Portrait) to the
/// linear scene-referred buffer. Per pixel: tone curve on encoded luma,
/// saturation, contrast, hue bands, Oklab chroma pushes, skin wedge; then the
/// calibration primaries on the whole image.
pub(crate) fn apply_preset(image: &mut LinearImage, preset: &CameraProfilePreset) {
    if is_identity_preset(preset) {
        return;
    }
    let lut = build_tone_curve_lut(&preset.tone_curve);
    // Shipped presets carry an identity tone curve; skip the LUT sample.
    let do_tone = !is_identity_tone_curve(&preset.tone_curve);
    let any_band = preset.hue_bands.iter().any(|b| b.is_some());
    let has_shadow_push = preset.shadow_chroma_push.magnitude > 1e-6;
    let has_highlight_push = preset.highlight_chroma_push.magnitude > 1e-6;
    let lightness_saturation = preset.lightness_saturation;
    let do_sat = (preset.saturation_overall - 1.0).abs() > 1e-4 || lightness_saturation.is_some();
    let do_contrast = preset.contrast_slope.abs() > 1e-4;
    let sat = preset.saturation_overall;
    let contrast = preset.contrast_slope;
    let hue_bands = preset.hue_bands;
    let shadow_push = preset.shadow_chroma_push;
    let highlight_push = preset.highlight_chroma_push;
    let skin_wedge = preset.skin_wedge;

    image.pixels.par_iter_mut().for_each(|px| {
        // Tone curve on encoded luma; hue/chroma kept by ratio.
        if do_tone {
            let luma_lin = REC709_LUMA_R * px[0] + REC709_LUMA_G * px[1] + REC709_LUMA_B * px[2];
            if luma_lin > 1e-6 {
                let luma_enc = srgb_encode(luma_lin.clamp(0.0, 1.0));
                let new_enc = sample_lut(&lut, luma_enc);
                let new_luma = srgb_decode(new_enc);
                let ratio = new_luma / luma_lin;
                for v in px.iter_mut() {
                    *v *= ratio;
                }
            }
        }

        // Saturation around the per-pixel mean.
        if do_sat {
            let sat = lightness_saturation.map_or(sat, |by_lightness| sat * by_lightness.gain(*px));
            let mean = (px[0] + px[1] + px[2]) / 3.0;
            for v in px.iter_mut() {
                *v = mean + (*v - mean) * sat;
            }
        }

        // Contrast S-curve in gamma space; HDR pixels (> 1.0) left alone.
        if do_contrast {
            for w in px.iter_mut() {
                apply_gamma_contrast_preserving_negative(w, contrast);
            }
        }

        if any_band {
            for band in hue_bands.iter().flatten() {
                apply_hue_band(px, band);
            }
        }

        if has_shadow_push || has_highlight_push {
            let [l, a, b] = linear_rgb_to_oklab(px[0], px[1], px[2]);
            if has_shadow_push {
                // Shadows only: full below Oklab L 0.35 (scene-linear Y ~0.05), gone by
                // L 0.6.
                let gate = smoothstep(0.4, 0.65, 1.0 - l).max(0.0) * shadow_push_share(a, b);
                if gate > 1e-4 {
                    apply_chroma_push(px, &shadow_push, gate);
                }
            }
            if has_highlight_push {
                let gate = smoothstep(0.0, 0.35, l - 0.65).max(0.0);
                if gate > 1e-4 {
                    apply_chroma_push(px, &highlight_push, gate);
                }
            }
        }

        if let Some(wedge) = skin_wedge {
            apply_skin_wedge(px, &wedge);
        }
    });

    if let Some(cal) = preset.calibration {
        let camera_cal = cal_to_camera_calibration(&cal);
        super::camera_profile_primaries::apply(image, &camera_cal);
    }
}

/// Apply a Monochrome preset: channel mixer to grey, tone curve on that luma,
/// optional toning push.
pub(crate) fn apply_monochrome(image: &mut LinearImage, preset: &MonochromePreset) {
    if is_identity_monochrome(preset) {
        return;
    }
    let lut = build_tone_curve_lut(&preset.tone_curve);
    let rw = preset.r_weight;
    let gw = preset.g_weight;
    let bw = preset.b_weight;
    let toning = preset.toning;

    image.pixels.par_iter_mut().for_each(|px| {
        let luma = rw * px[0] + gw * px[1] + bw * px[2];

        let luma_enc = srgb_encode(luma.clamp(0.0, 1.0));
        let new_enc = sample_lut(&lut, luma_enc);
        let mapped = srgb_decode(new_enc);
        px[0] = mapped;
        px[1] = mapped;
        px[2] = mapped;

        // Optional uniform toning; no shipped preset sets it.
        if let Some(toning_push) = toning
            && toning_push.magnitude > 1e-6
        {
            apply_chroma_push(px, &toning_push, 1.0);
        }
    });
}

// =====================================================================
// Helper math
// =====================================================================

/// Precompute a 1024-entry tone-curve LUT from parametric S-curve params.
/// Identity params produce a strict identity ramp (lut[i] = i / (LUT_SIZE-1)).
///
/// Order: endpoint remap → black-point lift → shadow lift (0..0.30) →
/// highlight rolloff (0.65..0.85, positive compresses) → midtone power curve
/// around 0.5.
pub(crate) fn build_tone_curve_lut(params: &ToneCurveParams) -> [f32; LUT_SIZE] {
    if is_identity_tone_curve(params) {
        let mut lut = [0.0_f32; LUT_SIZE];
        let n = (LUT_SIZE - 1) as f32;
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = i as f32 / n;
        }
        return lut;
    }
    let p = params;
    let mut lut = [0.0_f32; LUT_SIZE];
    for (i, slot) in lut.iter_mut().enumerate() {
        let x = i as f32 / (LUT_SIZE - 1) as f32;

        // Positive black_endpoint lifts the dark end, positive white_endpoint lifts
        // the bright end (clipped at 1.0 below).
        let remapped = x * (1.0 - p.black_endpoint + p.white_endpoint) + p.black_endpoint;

        // Black-point lift, encoded 0..0.15.
        let black_weight = smoothstep(0.15, 0.0, remapped).max(0.0);
        let lifted = remapped + p.black_lift * black_weight;

        // Shadow lift, encoded 0..0.30.
        let shadow_weight = smoothstep(0.0, 0.30, 0.30 - lifted).max(0.0);
        let with_shadow = lifted + p.shadow_lift * shadow_weight;

        // Highlight rolloff, encoded 0.65..0.85. Positive compresses.
        let highlight_weight = smoothstep(0.65, 0.85, with_shadow).max(0.0);
        let with_highlight = with_shadow - p.highlight_rolloff * highlight_weight;

        let mapped = if (p.midtone_slope - 1.0).abs() > 1e-4 {
            let d = with_highlight - 0.5;
            let slope = p.midtone_slope.max(0.1);
            let exponent = if slope >= 1.0 { 1.0 / slope } else { slope };
            0.5 + d.signum() * d.abs().powf(exponent)
        } else {
            with_highlight
        };

        *slot = mapped.clamp(0.0, 1.0);
    }
    lut
}

/// Sample the LUT with linear interpolation.
#[inline]
fn sample_lut(lut: &[f32; LUT_SIZE], x: f32) -> f32 {
    let x_scaled = x.clamp(0.0, 1.0) * (LUT_SIZE - 1) as f32;
    let lo = x_scaled.floor() as usize;
    let hi = (lo + 1).min(LUT_SIZE - 1);
    let t = x_scaled - lo as f32;
    lut[lo] * (1.0 - t) + lut[hi] * t
}

/// The HSV saturation past full over which a hue band fades out. Full
/// saturation is a channel at zero; past it (a channel below zero, saturation
/// above 1) a band does nothing, so its weight falls from whole at 1 to zero
/// at `1 + HUE_BAND_EDGE` instead of stopping at 1, and a colour crossing zero
/// moves continuously. A colour with no channel below zero is untouched by the
/// fade. Mirrored in `shaders/camera_profile.wgsl` through the uniform.
pub(crate) const HUE_BAND_EDGE: f32 = 0.05;

/// Apply one hue-band HSV nudge to a pixel, gated by cos² falloff weight
/// on hue distance from `band.center_deg`, faded out past full saturation.
/// The nudged saturation stays below full, or below the pixel's own where it
/// is already past full.
pub(crate) fn apply_hue_band(pixel: &mut [f32; 3], band: &HueShift) {
    let (mut h, mut s, mut v) = rgb_to_hsv(*pixel);
    if v < 0.005 || s < 0.02 {
        return;
    }
    let w = hue_band_weight(h, band.center_deg, band.half_width_deg)
        * smoothstep(-HUE_BAND_EDGE, 0.0, 1.0 - s);
    if w < 1e-4 {
        return;
    }
    h = (h + band.hue_shift_deg * w).rem_euclid(360.0);
    s = (s * (1.0 + (band.sat_mul - 1.0) * w)).clamp(0.0, s.max(1.0));
    v = (v * (1.0 + (band.lum_mul - 1.0) * w)).max(0.0);
    *pixel = hsv_to_rgb(h, s, v);
}

/// Apply a directional OkLCh chroma push in the Oklab (a,b) plane,
/// weighted by `gate` (0..1). direction_deg=0 → +a axis (magenta),
/// direction_deg=25 → slight warm push (orange proximity), etc.
pub(crate) fn apply_chroma_push(pixel: &mut [f32; 3], push: &ChromaPush, gate: f32) {
    if gate < 1e-6 || push.magnitude < 1e-6 {
        return;
    }
    let dir_rad = push.direction_deg * std::f32::consts::PI / 180.0;
    let push_a = dir_rad.cos() * push.magnitude * gate;
    let push_b = dir_rad.sin() * push.magnitude * gate;
    let [l, a, b] = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
    let rgb = oklab_to_linear_rgb(l, a + push_a, b + push_b);
    pixel[0] = rgb[0];
    pixel[1] = rgb[1];
    pixel[2] = rgb[2];
}

/// Apply the Portrait skin-tone wedge: dual-band cos² weight on HSV hue,
/// sat protection + warm shadow lift inside the skin region.
pub(crate) fn apply_skin_wedge(pixel: &mut [f32; 3], wedge: &SkinToneWedge) {
    let (h, mut s, v) = rgb_to_hsv(*pixel);
    if v < 0.005 || s < 0.01 {
        return;
    }
    let w1 = hue_band_weight(h, wedge.primary_center_deg, wedge.primary_half_width_deg);
    let w2 = hue_band_weight(
        h,
        wedge.secondary_center_deg,
        wedge.secondary_half_width_deg,
    );
    let wedge_w = (w1 + w2).min(1.0);
    if wedge_w < 1e-4 {
        return;
    }
    let sat_mul = 1.0 - wedge_w * (1.0 - wedge.sat_protection);
    s = (s * sat_mul).clamp(0.0, 1.0);
    let new_rgb = hsv_to_rgb(h, s, v);
    pixel[0] = new_rgb[0];
    pixel[1] = new_rgb[1];
    pixel[2] = new_rgb[2];

    // Warm lift toward 30° in the Oklab (a,b) plane, gated by wedge membership
    // and shadow depth.
    if wedge.warm_shadow_lift > 1e-6 {
        let [l, _, _] = linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]);
        let shadow_gate = smoothstep(0.0, 0.45, 1.0 - l).max(0.0);
        let warm_gate = wedge_w * shadow_gate;
        if warm_gate > 1e-4 {
            let warm_push = ChromaPush {
                direction_deg: 30.0,
                magnitude: wedge.warm_shadow_lift,
            };
            apply_chroma_push(pixel, &warm_push, warm_gate);
        }
    }
}

/// Map the preset's calibration tweaks onto `CameraCalibration`.
fn cal_to_camera_calibration(cal: &CalibrationAdjustments) -> CameraCalibration {
    let mut cc = CameraCalibration::default();
    cc.shadows.tint = cal.shadow_tint;
    cc.red_hue = cal.red_hue;
    cc.red_saturation = cal.red_sat;
    cc.green_hue = cal.green_hue;
    cc.green_saturation = cal.green_sat;
    cc.blue_hue = cal.blue_hue;
    cc.blue_saturation = cal.blue_sat;
    cc
}

// =====================================================================
// Private helpers (HSV, hue weight, smoothstep). `film_simulation.rs` has its
// own copies on purpose: the two layers stay independent.
// =====================================================================

fn rgb_to_hsv(rgb: [f32; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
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
    ((h_unit * 60.0).rem_euclid(360.0), s, v)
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

/// cos² falloff on a circular hue distance: weight=1 at center, 0 at half-width edge.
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

// =====================================================================
// Identity / no-op detection helpers
// =====================================================================

fn is_identity_tone_curve(params: &ToneCurveParams) -> bool {
    params.shadow_lift == 0.0
        && params.highlight_rolloff == 0.0
        && params.midtone_slope == 1.0
        && params.black_lift == 0.0
        && params.white_endpoint == 0.0
        && params.black_endpoint == 0.0
}

fn is_identity_chroma_push(push: &ChromaPush) -> bool {
    push.magnitude == 0.0
}

/// True when every component of the preset is at its identity value.
pub(crate) fn is_identity_preset(preset: &CameraProfilePreset) -> bool {
    is_identity_tone_curve(&preset.tone_curve)
        && preset.saturation_overall == 1.0
        && preset.lightness_saturation.is_none()
        && preset.contrast_slope == 0.0
        && preset.hue_bands.iter().all(|b| b.is_none())
        && is_identity_chroma_push(&preset.shadow_chroma_push)
        && is_identity_chroma_push(&preset.highlight_chroma_push)
        && preset.skin_wedge.is_none()
        && preset.calibration.is_none()
}

/// True when the Monochrome preset is the Rec.709-luma placeholder (the Acros
/// weights are not identity: they collapse chroma).
pub(crate) fn is_identity_monochrome(preset: &MonochromePreset) -> bool {
    preset.r_weight == REC709_LUMA_R
        && preset.g_weight == REC709_LUMA_G
        && preset.b_weight == REC709_LUMA_B
        && is_identity_tone_curve(&preset.tone_curve)
        && preset.toning.is_none()
}

// =====================================================================
// Tests
// =====================================================================

#[cfg(test)]
#[path = "camera_profile_presets_tests.rs"]
mod tests;
