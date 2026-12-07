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
// Local mask adjustments that reuse shared develop operators where available.
//
// `masks.rs` applies relative exposure / contrast / temperature / tint
// directly. Every other `MaskAdjustments` field that is meaningful locally is honored
// here through a shared operator (`basic` / `detail` / `colour` / `effect`
// panels), including mask-only operators such as moiré suppression.
//
// Pattern — compute-then-blend: run the global operator on a clone of the
// (already point-subset-adjusted) buffer at full strength, then blend the
// processed pixels back into the original weighted by the per-pixel mask
// weight: `out = orig*(1-w) + processed*w`. This is the only model that is
// correct for the SPATIAL operators (clarity / texture / dehaze /
// sharpness / noise reduction / moiré / defringe), which need a neighborhood and
// therefore cannot live in the per-pixel kernel. Point operators
// (whites / blacks / vibrance / hue / toning / grain) go through the same
// path so the mapping stays uniform and identity-at-zero is free.
//
// Each group runs at most one operator pass and only when its field(s) are
// non-identity, so an all-identity (or point-only) `MaskAdjustments` never
// clones the buffer.
//
// Applied elsewhere:
//   - `curves` and `curve_refine_saturation`: at the display seam
//     (`curve::local`), after the CAM ODT.
//   - XMP `point_colors`: translated into the mask's
//     `native_point_colors` (`colour::crs_point_color::translate_into`); the
//     samples run here as `NativePointColor`.

use rayon::prelude::*;
use redlnx_common::{
    ColorNoiseReduction, DefringeSettings, GrainSettings, HSLAdjustments, HSLChannel,
    MaskAdjustments, NoiseReduction, SharpeningSettings,
};

use crate::operators::detail::DetailScale;
use crate::operators::{basic, colour, detail, effect};
use crate::pipeline::LinearImage;

/// Slider engage threshold, as the per-pixel subset in `masks.rs` (`abs() >
/// 0.5` on the -100..+100 / 0..100 scales).
const ON: f32 = 0.5;
/// Per-pixel weight below which the mask does not touch a pixel (matches
/// the `weight <= 1e-4` skip in the point subset).
const EPS: f32 = 1e-4;

/// Apply every full-`MaskAdjustments` operator that the per-pixel point
/// subset does not cover, by reusing the global develop operators and
/// blending each result into the masked region weighted by `weights`.
///
/// `weights` is the per-pixel mask weight map (len == `image.pixels`).
/// `image` already carries the point-subset adjustments; these compose on top.
///
/// `detail_scale` (see [`DetailScale`]) sizes every spatial op here, as on the
/// global path, so preview and export match.
#[derive(Clone, Debug)]
pub(crate) enum LocalOp {
    Tone([f32; 5]),
    Clarity(basic::local_contrast_bands::LocalContrastBandsParams),
    Dehaze(basic::dehaze::DehazeParams),
    Vibrance(basic::vibrance_saturation::VibranceSaturationParams),
    NativePointColor(Vec<colour::native_point_color::NativePointColorParams>),
    Sharpen(detail::sharpening::SharpeningParams),
    Nr(NoiseReduction, ColorNoiseReduction),
    Moire(detail::moire::MoireParams),
    Defringe(DefringeSettings),
    Hsl(HSLAdjustments),
    Grading(colour::color_grading::ColorGradingParams),
    Skin(f32),
    /// The hue, chroma and lightness shares; the target comes with the run.
    SkinMatch([f32; 3]),
    Grain(GrainSettings),
}

/// The engine of a mask's Texture and Clarity: the halo-gated pyramid a global
/// edit runs. A negative Clarity keeps the unsharp bands, whose de-clarity is
/// what a mask softens with.
pub(crate) fn clarity_mode(
    params: &basic::local_contrast_bands::LocalContrastBandsParams,
) -> redlnx_common::ClarityMode {
    if params.clarity < 0.0 {
        redlnx_common::ClarityMode::UnsharpBands
    } else {
        redlnx_common::ClarityMode::HybridGate
    }
}

/// A skin match's target: the medians of its target mask's skin, and that
/// mask's selection, which the match never moves.
pub struct SkinTarget {
    pub median: [f32; 3],
    pub weights: Vec<f32>,
}

/// `skin_target` is the skin match's target (`None`: the match abstains).
pub fn apply(
    source: &LinearImage,
    image: &mut LinearImage,
    adj: &MaskAdjustments,
    weights: &[f32],
    scale: DetailScale,
    skin_target: Option<&SkinTarget>,
) {
    apply_ops(source, image, resolve(adj), weights, scale, skin_target);
}

/// The candidate the mask-wide Skin Tone measures: every local op ahead of it.
pub(crate) fn apply_before_skin(
    source: &LinearImage,
    image: &mut LinearImage,
    adj: &MaskAdjustments,
    weights: &[f32],
    scale: DetailScale,
) {
    let ahead = resolve(adj)
        .into_iter()
        .take_while(|op| !matches!(op, LocalOp::Skin(_) | LocalOp::SkinMatch(_)));
    apply_ops(source, image, ahead, weights, scale, None);
}

fn apply_ops(
    source: &LinearImage,
    image: &mut LinearImage,
    ops: impl IntoIterator<Item = LocalOp>,
    weights: &[f32],
    scale: DetailScale,
    skin_target: Option<&SkinTarget>,
) {
    for op in ops {
        match op {
            LocalOp::Skin(amount) => {
                colour::skin_tone::apply(image, weights, amount);
                continue;
            }
            LocalOp::SkinMatch(shares) => {
                if let Some(target) = skin_target {
                    let params = colour::skin_match::SkinMatchParams {
                        target: target.median,
                        shares,
                    };
                    let moved = colour::skin_match::exclude(weights, &target.weights);
                    colour::skin_match::apply(source, image, &moved, &params);
                }
                continue;
            }
            _ => {}
        }
        blend(image, weights, |s| match op {
            LocalOp::Tone(p) => colour::tone_log::apply(s, p[0], p[1], p[2], p[3], p[4]),
            LocalOp::Clarity(p) => match clarity_mode(&p) {
                redlnx_common::ClarityMode::HybridGate => {
                    basic::clarity_hybrid::apply_cancellable(
                        s,
                        p.texture,
                        p.clarity,
                        scale,
                        &|| false,
                    );
                }
                _ => basic::local_contrast_bands::apply(s, &p, scale),
            },
            LocalOp::Dehaze(p) => basic::dehaze::apply(s, &p, scale),
            LocalOp::Vibrance(p) => basic::vibrance_saturation::apply(s, &p),
            LocalOp::NativePointColor(ref p) => colour::native_point_color::apply(source, s, p),
            LocalOp::Sharpen(p) => detail::sharpening::apply_scaled(s, &p, scale),
            LocalOp::Nr(l, c) => detail::noise_reduction::apply_scaled(s, &l, &c, scale),
            LocalOp::Moire(p) => detail::moire::apply(s, p),
            LocalOp::Defringe(p) => detail::defringe::apply_scaled(s, &p, scale),
            LocalOp::Hsl(p) => colour::hsl::apply_scaled(s, &p, scale, 0.0),
            LocalOp::Grading(p) => colour::color_grading::apply(s, &p),
            LocalOp::Grain(p) => effect::grain::apply(s, &p),
            LocalOp::Skin(_) | LocalOp::SkinMatch(_) => unreachable!(),
        });
    }
}

pub(crate) fn resolve(adj: &MaskAdjustments) -> Vec<LocalOp> {
    let mut ops = Vec::new();
    if adj.highlights.abs() > ON
        || adj.shadows.abs() > ON
        || adj.whites.abs() > ON
        || adj.blacks.abs() > ON
    {
        ops.push(LocalOp::Tone([
            norm(adj.highlights),
            norm(adj.shadows),
            norm(adj.whites),
            norm(adj.blacks),
            adj.exposure,
        ]));
    }

    // Clarity / Texture -> local-contrast bands (spatial unsharp on luma).
    if adj.clarity.abs() > ON || adj.texture.abs() > ON {
        let params = basic::local_contrast_bands::LocalContrastBandsParams {
            texture: norm(adj.texture),
            clarity: norm(adj.clarity),
        };
        ops.push(LocalOp::Clarity(params));
    }

    // Dehaze -> dark-channel haze recovery / veil (spatial).
    if adj.dehaze.abs() > ON {
        let params = basic::dehaze::DehazeParams {
            amount: basic::dehaze::slider_to_amount(adj.dehaze),
        };
        ops.push(LocalOp::Dehaze(params));
    }

    if adj.vibrance.abs() > ON || adj.saturation.abs() > ON {
        let params = basic::vibrance_saturation::VibranceSaturationParams {
            vibrance: norm(adj.vibrance),
            saturation: norm(adj.saturation),
        };
        ops.push(LocalOp::Vibrance(params));
    }

    let native_point_colors = colour::native_point_color::resolve(&adj.native_point_colors);
    if native_point_colors.iter().any(|sample| sample.color_active) {
        ops.push(LocalOp::NativePointColor(native_point_colors));
    }

    // Sharpness -> capture sharpening. The mask has one amount; radius,
    // detail and masking keep their defaults.
    if adj.sharpness > ON {
        let settings = SharpeningSettings {
            amount: adj.sharpness.clamp(0.0, 100.0).round() as i32,
            ..SharpeningSettings::default()
        };
        let params = detail::sharpening::SharpeningParams::from_settings(&settings);
        ops.push(LocalOp::Sharpen(params));
    }

    // Noise reduction -> luminance NR (spatial edge-aware smoothing). Mask
    // has no chroma-NR field, so color NR stays identity.
    if adj.noise_reduction > ON {
        let luma = NoiseReduction {
            luminance: adj.noise_reduction.clamp(0.0, 100.0).round() as i32,
            luminance_detail: 50,
            luminance_contrast: 0,
            smoothness: 50,
            // Local mask NR is an explicit per-mask slider amount; never
            // ISO-auto-seeded (the mask drives the strength directly).
            auto_iso: false,
        };
        let chroma = ColorNoiseReduction::default();
        ops.push(LocalOp::Nr(luma, chroma));
    }

    if let Some(params) = detail::moire::resolve(adj.moire) {
        ops.push(LocalOp::Moire(params));
    }

    // Defringe -> chromatic-halo removal (spatial). Single mask amount
    // drives both the purple and green bands at the canonical hue ranges.
    if adj.defringe > ON {
        let amount = adj.defringe.clamp(0.0, 100.0);
        let settings = DefringeSettings {
            purple_amount: amount,
            green_amount: amount,
            enable_purple: true,
            enable_green: true,
            ..DefringeSettings::default()
        };
        ops.push(LocalOp::Defringe(settings));
    }

    // Hue shift -> the same rotation on all 8 HSL bands.
    if adj.hue_shift.abs() > ON {
        let h = adj.hue_shift.clamp(-100.0, 100.0).round() as i32;
        let band = HSLChannel {
            hue: h,
            saturation: 0,
            luminance: 0,
        };
        let hsl = HSLAdjustments {
            red: band.clone(),
            orange: band.clone(),
            yellow: band.clone(),
            green: band.clone(),
            aqua: band.clone(),
            blue: band.clone(),
            purple: band.clone(),
            magenta: band,
        };
        ops.push(LocalOp::Hsl(hsl));
    }

    // Toning -> split-tone through the Color Grading GLOBAL wheel.
    if adj.toning_saturation > ON {
        let params = colour::color_grading::ColorGradingParams {
            global: colour::color_grading::ZoneTint {
                hue_deg: colour::color_grading::wheel_hue_to_oklab_deg(adj.toning_hue),
                sat: (adj.toning_saturation / 100.0).clamp(0.0, 1.0),
                lum: 0.0,
            },
            uniform_tint: true,
            ..colour::color_grading::ColorGradingParams::default()
        };
        ops.push(LocalOp::Grading(params));
    }

    // Skin tone -> hue rotation of the skin cloud toward the house skin line.
    // Not through `blend`: its statistic is a property of the masked region,
    // so the operator reads the weights itself and owns its refusals (creative
    // light, not enough skin; see `skin_tone`).
    if adj.skin_tone > ON {
        ops.push(LocalOp::Skin(adj.skin_tone));
    }

    // Skin match -> the skin's medians moved toward another mask's skin, after
    // Skin Tone. It also reads the weights itself, and its medians come from
    // the frozen `source`, where the target's are measured too.
    if let Some(shares) = colour::skin_match::resolve(adj.skin_match.as_ref()) {
        ops.push(LocalOp::SkinMatch(shares));
    }

    // Grain -> film grain. The mask field is signed (-100..+100); only its
    // magnitude drives `amount`.
    if adj.grain.abs() > ON {
        let grain = GrainSettings {
            enabled: true,
            amount: adj.grain.abs().clamp(0.0, 100.0),
            ..GrainSettings::default()
        };
        ops.push(LocalOp::Grain(grain));
    }
    ops
}

/// Map a -100..+100 (or 0..100) slider to the operator's normalised
/// `[-1, 1]` range, the convention every panel operator expects.
#[inline]
fn norm(lr: f32) -> f32 {
    (lr / 100.0).clamp(-1.0, 1.0)
}

/// Compute-then-blend: run `op` on a clone of `image` at full strength,
/// then blend the processed pixels back into `image` weighted by the
/// per-pixel mask `weights`. Pixels at (near) zero weight are left exactly
/// as they were, so the operator only ever touches the masked region.
fn blend(image: &mut LinearImage, weights: &[f32], op: impl FnOnce(&mut LinearImage)) {
    let mut scratch = image.clone();
    op(&mut scratch);
    image
        .pixels
        .par_iter_mut()
        .zip(scratch.pixels.par_iter())
        .zip(weights.par_iter())
        .for_each(|((orig, processed), &w)| {
            if w <= EPS {
                return;
            }
            let w = w.clamp(0.0, 1.0);
            let inv = 1.0 - w;
            for c in 0..3 {
                orig[c] = orig[c] * inv + processed[c] * w;
            }
        });
}
