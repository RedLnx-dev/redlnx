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
// RedLnx-native local Point Color. Selection is always measured on the frozen
// pre-mask source; ordered edits are applied to the evolving candidate.

use rayon::prelude::*;
use redlnx_common::NativePointColorSample;
use redlnx_common::utils::smoothstep;

use crate::{
    color::{LIN_REC2020_TO_LIN_SRGB, mat3_mul_vec3, srgb_encode},
    oklab::{linear_rgb_to_oklab, oklab_to_linear_rgb},
    pipeline::LinearImage,
};

const MIN_RADIUS: f32 = 0.015;
const MAX_RADIUS: f32 = 0.30;
const INNER_FALLOFF: f32 = 0.55;
/// Oklab chroma below which a hue is too unstable to select on: hue
/// selectivity fades out towards neutral, where the chroma bar decides alone.
pub const HUE_CONFIDENCE: f32 = 0.02;

/// The colour region one sample takes around the picked source colour. It
/// exists apart from the corrections, so a neutral sample still has a
/// selection the editor can show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointColorSelection {
    pub sample_lab: [f32; 3],
    pub shape: SelectionShape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectionShape {
    /// The original selection: an Oklab sphere, full inside its core.
    Sphere { radius: f32 },
    /// One bar per axis, Range already applied. Hue offsets in radians from
    /// the source hue; chroma and lightness absolute Oklab values.
    Bars {
        hue: [f32; 4],
        chroma: [f32; 4],
        lightness: [f32; 4],
    },
}

impl PointColorSelection {
    #[inline]
    pub fn membership(&self, lab: [f32; 3]) -> f32 {
        let source = self.sample_lab;
        match self.shape {
            SelectionShape::Sphere { radius } => {
                let distance = ((lab[0] - source[0]).powi(2)
                    + (lab[1] - source[1]).powi(2)
                    + (lab[2] - source[2]).powi(2))
                .sqrt();
                1.0 - smoothstep(INNER_FALLOFF * radius, radius, distance)
            }
            SelectionShape::Bars {
                hue,
                chroma,
                lightness,
            } => {
                let pixel_chroma = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
                let source_chroma = (source[1] * source[1] + source[2] * source[2]).sqrt();
                let confidence = smoothstep(0.0, HUE_CONFIDENCE, pixel_chroma.min(source_chroma));
                let hue_weight = if confidence > 0.0 {
                    let offset = lab[2].atan2(lab[1]) - source[2].atan2(source[1]);
                    let offset =
                        offset - std::f32::consts::TAU * (offset / std::f32::consts::TAU).round();
                    1.0 - confidence * (1.0 - band(offset, hue))
                } else {
                    1.0
                };
                hue_weight * band(pixel_chroma, chroma) * band(lab[0], lightness)
            }
        }
    }
}

/// 1 between the two inner points, 0 outside the outer ones, a smoothstep on
/// each side; a side whose two points meet is a hard edge.
#[inline]
fn band(value: f32, bar: [f32; 4]) -> f32 {
    rise(bar[0], bar[1], value) * (1.0 - rise(bar[2], bar[3], value))
}

#[inline]
fn rise(edge0: f32, edge1: f32, value: f32) -> f32 {
    if edge1 <= edge0 {
        if value >= edge1 { 1.0 } else { 0.0 }
    } else {
        smoothstep(edge0, edge1, value)
    }
}

/// How far Range moves the bars from the source: a third at 0, as picked at
/// 50, twice as far at 100.
pub fn range_scale(range: f32) -> f32 {
    let range = range.clamp(0.0, 100.0);
    if range <= 50.0 {
        0.3 + 0.7 * range / 50.0
    } else {
        1.0 + (range - 50.0) / 50.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NativePointColorParams {
    pub selection: PointColorSelection,
    pub hue_sin: f32,
    pub hue_cos: f32,
    pub saturation: f32,
    pub brightness_scale: f32,
    pub variance_scale: f32,
    /// Hue, chroma and lightness scales around the picked colour, after
    /// `variance_scale`; all 1 leaves the polar round trip out.
    pub axis_scales: [f32; 3],
    pub skin_tone: f32,
    pub color_active: bool,
}

pub fn resolve(samples: &[NativePointColorSample]) -> Vec<NativePointColorParams> {
    samples.iter().filter_map(resolve_sample).collect()
}

/// The selection a sample's colour, bars and Range describe, whether or not
/// its corrections would render.
pub fn selection(sample: &NativePointColorSample) -> Option<PointColorSelection> {
    let rgb = sample.sample_rgb;
    if !rgb.iter().all(|value| value.is_finite()) || !sample.range.is_finite() {
        return None;
    }
    let sample_lab = linear_rgb_to_oklab(rgb[0], rgb[1], rgb[2]);
    let shape = match &sample.bars {
        None => {
            let range = (sample.range.clamp(0.0, 100.0) / 100.0).powi(2);
            SelectionShape::Sphere {
                radius: MIN_RADIUS + (MAX_RADIUS - MIN_RADIUS) * range,
            }
        }
        Some(bars) => {
            let all = bars.hue.iter().chain(&bars.chroma).chain(&bars.lightness);
            if !all.clone().all(|value| value.is_finite()) {
                return None;
            }
            let scale = range_scale(sample.range);
            let source_chroma = (sample_lab[1].powi(2) + sample_lab[2].powi(2)).sqrt();
            SelectionShape::Bars {
                hue: ordered(
                    bars.hue
                        .map(|offset| (offset * scale).clamp(-180.0, 180.0).to_radians()),
                ),
                chroma: ordered(
                    bars.chroma
                        .map(|offset| (source_chroma + offset * scale).max(0.0)),
                ),
                lightness: ordered(bars.lightness.map(|offset| sample_lab[0] + offset * scale)),
            }
        }
    };
    Some(PointColorSelection { sample_lab, shape })
}

/// The bars a fresh pick of `rgb` (scene-linear Rec.2020) starts with.
pub fn default_bars(rgb: [f32; 3]) -> redlnx_common::PointColorBars {
    let [_, a, b] = linear_rgb_to_oklab(rgb[0], rgb[1], rgb[2]);
    redlnx_common::PointColorBars::for_chroma(a.hypot(b))
}

/// Bar points in order, whatever order a hand-edited file holds them in.
fn ordered(mut bar: [f32; 4]) -> [f32; 4] {
    bar.sort_by(f32::total_cmp);
    bar
}

fn resolve_sample(sample: &NativePointColorSample) -> Option<NativePointColorParams> {
    let params = sample.enabled.then(|| params(sample)).flatten()?;
    (params.color_active || params.skin_tone != 0.0).then_some(params)
}

fn params(sample: &NativePointColorSample) -> Option<NativePointColorParams> {
    let finite = [
        sample.hue,
        sample.saturation,
        sample.brightness,
        sample.variance,
        sample.hue_variance,
        sample.chroma_variance,
        sample.lightness_variance,
        sample.skin_tone,
    ]
    .iter()
    .all(|value| value.is_finite());
    let selection = selection(sample).filter(|_| finite)?;
    let hue_degrees = sample.hue.clamp(-180.0, 180.0);
    let saturation = sample.saturation.clamp(0.0, 2.0);
    let brightness = sample.brightness.clamp(0.0, 2.0);
    let variance = sample.variance.clamp(-100.0, 100.0);
    let axis_scales = [
        sample.hue_variance,
        sample.chroma_variance,
        sample.lightness_variance,
    ]
    .map(|variance| 1.0 + variance.clamp(-100.0, 100.0) / 100.0);
    let skin_tone = sample.skin_tone.clamp(0.0, 100.0);
    let color_active = hue_degrees != 0.0
        || saturation != 1.0
        || brightness != 1.0
        || variance != 0.0
        || axis_scales != [1.0; 3];
    let hue = hue_degrees.to_radians();
    Some(NativePointColorParams {
        selection,
        hue_sin: hue.sin(),
        hue_cos: hue.cos(),
        saturation,
        brightness_scale: if brightness == 1.0 {
            1.0
        } else {
            brightness.cbrt()
        },
        variance_scale: 1.0 + variance / 100.0,
        axis_scales,
        skin_tone,
        color_active,
    })
}

/// The samples that change pixels, stripped of the editor-only fields: what
/// a render cache may key on. A disabled or neutral sample renders as absent.
pub fn render_key(samples: &[NativePointColorSample]) -> Vec<NativePointColorSample> {
    samples
        .iter()
        .filter(|sample| resolve_sample(sample).is_some())
        .map(|sample| NativePointColorSample {
            id: String::new(),
            display_srgb: [0; 3],
            ..sample.clone()
        })
        .collect()
}

pub fn apply(source: &LinearImage, candidate: &mut LinearImage, plan: &[NativePointColorParams]) {
    if !plan.iter().any(|sample| sample.color_active) {
        return;
    }
    assert_eq!(
        (source.width, source.height),
        (candidate.width, candidate.height)
    );
    assert_eq!(source.pixels.len(), candidate.pixels.len());
    candidate
        .pixels
        .par_iter_mut()
        .zip(source.pixels.par_iter())
        .for_each(|(pixel, source_pixel)| apply_pixel(source_pixel, pixel, plan));
}

/// The frame-wide row: each pixel is its own frozen source, read before any
/// sample edits it, so no copy of the frame is needed.
pub fn apply_in_place(image: &mut LinearImage, plan: &[NativePointColorParams]) {
    if !plan.iter().any(|sample| sample.color_active) {
        return;
    }
    image.pixels.par_iter_mut().for_each(|pixel| {
        let source = *pixel;
        apply_pixel(&source, pixel, plan);
    });
}

fn apply_pixel(source: &[f32; 3], candidate: &mut [f32; 3], plan: &[NativePointColorParams]) {
    if !source
        .iter()
        .chain(candidate.iter())
        .all(|value| value.is_finite())
    {
        return;
    }
    let source_lab = linear_rgb_to_oklab(source[0], source[1], source[2]);
    let mut candidate_lab = None;
    for p in plan {
        if !p.color_active {
            continue;
        }
        let membership = p.selection.membership(source_lab);
        if membership <= 0.0 {
            continue;
        }
        let lab = candidate_lab
            .get_or_insert_with(|| linear_rgb_to_oklab(candidate[0], candidate[1], candidate[2]));
        let edited = edit(*lab, p);
        for channel in 0..3 {
            lab[channel] += membership * (edited[channel] - lab[channel]);
        }
    }
    if let Some(lab) = candidate_lab {
        *candidate = oklab_to_linear_rgb(lab[0], lab[1], lab[2]);
    }
}

/// The full-strength correction of one Oklab colour.
fn edit(lab: [f32; 3], p: &NativePointColorParams) -> [f32; 3] {
    let centre = p.selection.sample_lab;
    let mut relative = [
        centre[0] + p.variance_scale * (lab[0] - centre[0]),
        centre[1] + p.variance_scale * (lab[1] - centre[1]),
        centre[2] + p.variance_scale * (lab[2] - centre[2]),
    ];
    if p.axis_scales != [1.0; 3] {
        relative = scale_axes(relative, centre, p.axis_scales);
    }
    [
        relative[0] * p.brightness_scale,
        (relative[1] * p.hue_cos - relative[2] * p.hue_sin) * p.brightness_scale * p.saturation,
        (relative[1] * p.hue_sin + relative[2] * p.hue_cos) * p.brightness_scale * p.saturation,
    ]
}

/// `lab`'s distance from `centre` scaled on each polar axis alone: hue (the
/// shorter turn), chroma and lightness.
fn scale_axes(lab: [f32; 3], centre: [f32; 3], [hue, chroma, lightness]: [f32; 3]) -> [f32; 3] {
    let centre_hue = centre[2].atan2(centre[1]);
    let centre_chroma = centre[1].hypot(centre[2]);
    let turn = lab[2].atan2(lab[1]) - centre_hue;
    let turn = turn - std::f32::consts::TAU * (turn / std::f32::consts::TAU).round();
    let angle = centre_hue + hue * turn;
    let radius = (centre_chroma + chroma * (lab[1].hypot(lab[2]) - centre_chroma)).max(0.0);
    [
        centre[0] + lightness * (lab[0] - centre[0]),
        radius * angle.cos(),
        radius * angle.sin(),
    ]
}

pub fn skin_weights(
    source: &LinearImage,
    parent: &[f32],
    sample: NativePointColorParams,
) -> Vec<f32> {
    range_weights(source, parent, sample.selection)
}

/// Parent weight times colour membership on the frozen source: where one
/// sample acts inside its mask.
pub fn range_weights(
    source: &LinearImage,
    parent: &[f32],
    selection: PointColorSelection,
) -> Vec<f32> {
    source
        .pixels
        .par_iter()
        .zip(parent.par_iter())
        .map(|(pixel, &parent)| {
            if parent <= 0.0 || !pixel.iter().all(|value| value.is_finite()) {
                return 0.0;
            }
            parent.clamp(0.0, 1.0)
                * selection.membership(linear_rgb_to_oklab(pixel[0], pixel[1], pixel[2]))
        })
        .collect()
}

/// One plane of a [`PointColorChart`]: scene-linear Rec.2020 colour and
/// selection weight per cell, row-major from the top-left.
#[derive(Clone, Debug, Default)]
pub struct ChartPlane {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<[f32; 3]>,
    pub weight: Vec<u8>,
}

/// The editor's picture of one sample, drawn with the operator's own
/// selection and correction. `field` spans hue offsets -180..180 degrees
/// around the sample (x) by Oklab chroma `chroma_max..0` (y): its weights are
/// the selection at the sample's lightness, its colours are shown at a
/// readable mid lightness so a dark sample still has visible hues. `strip`
/// spans lightness `lightness_max..0` at the sample's a/b. Each ramp is the
/// sample across one slider's range, the other controls held; the hue and
/// saturation ramps share the field's lightness. Colours are scene-linear
/// Rec.2020 for the caller's display transform.
#[derive(Clone, Debug)]
pub struct PointColorChart {
    pub field: ChartPlane,
    pub strip: ChartPlane,
    pub lch: [f32; 3],
    pub chroma_max: f32,
    pub lightness_max: f32,
    pub swatch: [f32; 3],
    pub edited: [f32; 3],
    pub hue_ramp: Vec<[f32; 3]>,
    pub saturation_ramp: Vec<[f32; 3]>,
    pub brightness_ramp: Vec<[f32; 3]>,
    /// The selection bars' tracks: hue offsets `-HUE_TRACK_SPAN..HUE_TRACK_SPAN`
    /// degrees, chroma `0..chroma_max`, lightness `0..lightness_max`.
    pub hue_track: Vec<[f32; 3]>,
    pub chroma_track: Vec<[f32; 3]>,
    pub lightness_track: Vec<[f32; 3]>,
    /// How far the sample's Range moves its bars from the source.
    pub range_scale: f32,
}

/// Half the hue bar's span, degrees either side of the picked hue.
pub const HUE_TRACK_SPAN: f32 = 120.0;
const TRACK_STOPS: usize = 25;

const FIELD_WIDTH: u32 = 180;
const FIELD_HEIGHT: u32 = 90;
const RAMP_STOPS: usize = 13;
/// Oklab lightness band the field and the hue/saturation ramps are shown in.
const VIEW_LIGHTNESS: (f32, f32) = (0.62, 0.86);

pub fn chart(sample: &NativePointColorSample) -> Option<PointColorChart> {
    let p = params(sample)?;
    let [l0, a0, b0] = p.selection.sample_lab;
    let c0 = (a0 * a0 + b0 * b0).sqrt();
    let h0 = b0.atan2(a0);
    let chroma_max = (2.0 * c0).max(0.12);
    let lightness_max = (1.35 * l0).max(1.0);
    let view = l0.clamp(VIEW_LIGHTNESS.0, VIEW_LIGHTNESS.1);
    let plane = |width: u32,
                 height: u32,
                 shown_at: Option<f32>,
                 lab_at: &(dyn Fn(u32, u32) -> [f32; 3] + Sync)| {
        let cells = (0..width * height)
            .into_par_iter()
            .map(|index| {
                let lab = lab_at(index % width, index / width);
                let weight = (p.selection.membership(lab).clamp(0.0, 1.0) * 255.0).round() as u8;
                let shown = shown_at.map_or(lab, |lightness| [lightness, lab[1], lab[2]]);
                (scene_rgb(shown), weight)
            })
            .collect::<Vec<_>>();
        ChartPlane {
            width,
            height,
            rgb: cells.iter().map(|(rgb, _)| *rgb).collect(),
            weight: cells.iter().map(|(_, weight)| *weight).collect(),
        }
    };
    let field = plane(FIELD_WIDTH, FIELD_HEIGHT, Some(view), &|x, y| {
        let hue = h0 + (x as f32 / (FIELD_WIDTH - 1) as f32 - 0.5) * std::f32::consts::TAU;
        let chroma = (1.0 - y as f32 / (FIELD_HEIGHT - 1) as f32) * chroma_max;
        [l0, chroma * hue.cos(), chroma * hue.sin()]
    });
    let strip = plane(1, FIELD_HEIGHT, None, &|_, y| {
        [
            (1.0 - y as f32 / (FIELD_HEIGHT - 1) as f32) * lightness_max,
            a0,
            b0,
        ]
    });
    // The hue and saturation ramps keep the field's lightness, scaled by the
    // held Luminance; the luminance ramp shows the true lightness.
    let ramp = |viewed: bool, vary: &dyn Fn(&mut NativePointColorSample, f32)| {
        (0..RAMP_STOPS)
            .map(|stop| {
                let mut varied = sample.clone();
                vary(&mut varied, stop as f32 / (RAMP_STOPS - 1) as f32);
                params(&varied).map_or([0.0; 3], |q| {
                    let mut lab = edit(p.selection.sample_lab, &q);
                    if viewed && l0 > 1e-4 {
                        lab[0] *= view / l0;
                    }
                    scene_rgb(lab)
                })
            })
            .collect::<Vec<_>>()
    };
    Some(PointColorChart {
        field,
        strip,
        lch: [l0, c0, h0.to_degrees().rem_euclid(360.0)],
        chroma_max,
        lightness_max,
        swatch: scene_rgb(p.selection.sample_lab),
        edited: scene_rgb(edit(p.selection.sample_lab, &p)),
        hue_ramp: ramp(true, &|s, t| s.hue = -180.0 + 360.0 * t),
        saturation_ramp: ramp(true, &|s, t| s.saturation = 2.0 * t),
        brightness_ramp: ramp(false, &|s, t| s.brightness = 2.0 * t),
        hue_track: track(&|t| {
            let hue = h0 + ((2.0 * t - 1.0) * HUE_TRACK_SPAN).to_radians();
            let chroma = c0.max(0.06);
            [view, chroma * hue.cos(), chroma * hue.sin()]
        }),
        chroma_track: track(&|t| [view, t * chroma_max * h0.cos(), t * chroma_max * h0.sin()]),
        lightness_track: track(&|t| [t * lightness_max, a0, b0]),
        range_scale: range_scale(sample.range),
    })
}

fn track(lab_at: &dyn Fn(f32) -> [f32; 3]) -> Vec<[f32; 3]> {
    (0..TRACK_STOPS)
        .map(|stop| scene_rgb(lab_at(stop as f32 / (TRACK_STOPS - 1) as f32)))
        .collect()
}

/// Oklab to scene-linear Rec.2020 a scene can hold: a colour outside the
/// working gamut keeps its lightness and hue and gives up chroma until no
/// channel is negative.
fn scene_rgb(lab: [f32; 3]) -> [f32; 3] {
    let rgb = |scale: f32| oklab_to_linear_rgb(lab[0], lab[1] * scale, lab[2] * scale);
    let fits = |rgb: [f32; 3]| rgb.iter().all(|value| *value >= -1e-5);
    if fits(rgb(1.0)) || !fits(rgb(0.0)) {
        return rgb(1.0).map(|value| value.max(0.0));
    }
    let (mut inside, mut outside) = (0.0, 1.0);
    for _ in 0..12 {
        let mid = 0.5 * (inside + outside);
        if fits(rgb(mid)) {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    rgb(inside).map(|value| value.max(0.0))
}

/// Plain display bytes of a scene-linear Rec.2020 colour, for when no
/// display transform of the photo is at hand.
pub fn plain_srgb8(rgb: [f32; 3]) -> [u8; 3] {
    mat3_mul_vec3(&LIN_REC2020_TO_LIN_SRGB, rgb)
        .map(|value| (srgb_encode(value) * 255.0).round() as u8)
}

#[cfg(test)]
#[path = "native_point_color_tests.rs"]
mod tests;
