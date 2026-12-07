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
// Derived from darktable colorequal.c, colorspaces_inline_conversions.h and
// darktable_ucs_22_helpers.h, Copyright (C) darktable developers,
// GPL-3.0-or-later. See NOTICE.
// The working buffer is linear Rec.2020/D65. Like darktable, edited colors are
// soft-clipped to the working gamut before the UCS inverse; the input is not
// clamped, so pixels the edit leaves inside their own chromaticity stay signed.

#![allow(clippy::excessive_precision)]

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use redlnx_common::HSLAdjustments;

use crate::color::{XYZ_D65_TO_LIN_REC2020, inv3};
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

pub(crate) const LUT_SIZE: usize = 512;
/// Band centres, UCS22 hue in degrees, red to magenta.
const BAND_CENTRES_DEG: [f32; 8] = [11.5, 39.8, 85.7, 132.3, 176.2, 258.4, 303.9, 345.1];
/// How far each band reaches toward its lower-hue and its higher-hue
/// neighbour, degrees (`interpolate`); a reach equal to the distance between
/// the two centres is the symmetric handover. Measured on reference renders of
/// 24 photos, pixel by pixel over the whole frame: magenta stops short of the
/// purples, green short of aqua, yellow short of orange and green. A per-band
/// range control would scale these.
const BAND_REACH_DEG: [[f32; 2]; 8] = [
    [23.0, 25.5],
    [28.3, 40.0],
    [35.5, 40.0],
    [46.6, 25.0],
    [43.0, 82.2],
    [82.2, 45.5],
    [40.0, 41.2],
    [22.0, 26.4],
];
// Every per-band table below runs red to magenta and is measured on reference
// renders of 24 photos at the band centres, at -100, -60, +60 and +100 (the
// luminance shares also at -30 and +30).
/// Rotation of each band centre at Hue -100 and +100, degrees. Each reaches
/// most of the way to the neighbouring band.
const HUE_MINUS_DEG: [f32; 8] = [21.9, 33.8, 42.6, 38.8, 35.8, 76.9, 51.4, 27.7];
const HUE_PLUS_DEG: [f32; 8] = [37.5, 45.3, 38.9, 40.6, 68.9, 51.4, 32.7, 19.5];
/// Bend of the rotation along the slider, `t (1 + k - k t)`: above zero it
/// grows faster at first, below zero toward the end.
const HUE_MINUS_BEND: [f32; 8] = [0.12, 0.39, -0.17, -0.07, 0.05, 0.58, -0.16, -0.12];
const HUE_PLUS_BEND: [f32; 8] = [-0.51, 0.07, 0.08, 0.11, -0.66, 0.17, 0.27, -0.06];
/// Luminance a band gains at Hue and Saturation -100 and +100, in the units of
/// the luminance node: a hue turned toward a lighter neighbour brightens, a
/// blue pushed in saturation darkens.
const HUE_MINUS_LUMINANCE: [f32; 8] =
    [-0.099, -0.137, -0.078, 0.063, -0.005, 0.226, -0.027, -0.022];
const HUE_PLUS_LUMINANCE: [f32; 8] = [0.334, 0.168, -0.013, -0.034, -0.151, -0.009, 0.220, -0.009];
const SATURATION_MINUS_LUMINANCE: [f32; 8] =
    [0.110, -0.054, -0.114, -0.096, -0.067, 0.127, 0.277, 0.123];
const SATURATION_PLUS_LUMINANCE: [f32; 8] = [
    -0.082, -0.029, 0.009, -0.002, -0.065, -0.178, -0.240, -0.141,
];
/// Saturation gain a band takes at Hue -100 and +100: orange turned toward
/// red grows more colourful, aqua turned toward blue less.
const HUE_MINUS_SATURATION: [f32; 8] = [1.84, 1.75, 1.06, 0.66, 1.08, 1.20, 0.74, 0.93];
const HUE_PLUS_SATURATION: [f32; 8] = [0.81, 0.81, 1.74, 1.38, 0.60, 1.30, 0.99, 0.91];
/// Saturation `a` above zero multiplies by `2^(SATURATION_PLUS_EV a^SATURATION_PLUS_CURVE)`:
/// on most bands the gain grows faster toward +100 than at mid travel. Orange
/// and yellow, and orange's brightening share below, are refitted over the
/// whole frame for the band reach and the Standard Compatible base.
const SATURATION_PLUS_EV: [f32; 8] = [1.0, 1.02, 0.96, 1.05, 1.38, 1.48, 1.01, 1.29];
const SATURATION_PLUS_CURVE: [f32; 8] = [1.4, 1.4, 1.4, 1.4, 1.4, 1.4, 1.0, 1.4];
/// Share of the luminance travel each band takes when it darkens and when it
/// brightens.
const LUMINANCE_DARKEN: [f32; 8] = [0.52, 0.36, 0.36, 0.34, 0.27, 0.36, 0.58, 0.33];
const LUMINANCE_BRIGHTEN: [f32; 8] = [0.72, 0.46, 0.47, 0.40, 0.40, 0.50, 0.66, 0.45];
const NORM_MIN: f32 = 1.52587890625e-5;
pub(crate) type Pixel = [f32; 4];
pub(crate) const STRIP_ROWS: usize = 256;
// The default recursive filters have sigma <= 1. The 32-row overlap is
// larger than upstream's 16 + maxradius tiling overlap, retaining their tails
// below f32 precision through both guided filters.
pub(crate) const HALO: usize = 32;

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub lut: Vec<Pixel>,
    pub scale: f32,
    pub max_brightness: f32,
    pub desaturate_all: bool,
    /// `2^exposure_ev` of [`Plan::after_exposure`]; 1 reads the buffer as is.
    pub exposure_gain: f32,
    /// Upstream's pixel math (`hsl_perceptual`): the brightness node scales
    /// HSB brightness weighted by saturation, and the whole equalizer reads
    /// the luminance after Exposure. Off, the measured luminance model reads
    /// it only in its weight.
    pub perceptual: bool,
}

pub(crate) fn rgb_to_xyz() -> &'static [[f32; 3]; 3] {
    static MATRIX: OnceLock<[[f32; 3]; 3]> = OnceLock::new();
    MATRIX.get_or_init(|| inv3(&XYZ_D65_TO_LIN_REC2020).expect("Rec.2020 matrix is invertible"))
}

/// The eight slider nodes carried round the hue wheel. Between two
/// neighbouring band centres each band's weight falls on a raised cosine over
/// its own reach toward the other (`reach[band]` = [lower-hue side, higher-hue
/// side], degrees) and the two weights share the hue: a band holds its full
/// value until the neighbour's reach begins, moves nothing at or past its
/// neighbours' centres, and no hue takes more than the nodes around it.
/// Upstream's radial-basis solve rang between unevenly spaced centres: raising
/// one band lowered the hues of the next.
fn interpolate(nodes: [f32; 8], reach: &[[f32; 2]; 8]) -> [f32; LUT_SIZE] {
    let ease = |distance: f32, reach: f32| 0.5 * (1.0 + (PI * (distance / reach).min(1.0)).cos());
    std::array::from_fn(|i| {
        let hue = (i as f32 * 360.0 / LUT_SIZE as f32 - 180.0).rem_euclid(360.0);
        let below = (0..8)
            .rev()
            .find(|&band| BAND_CENTRES_DEG[band] <= hue)
            .unwrap_or(7);
        let above = (below + 1) % 8;
        let span = (BAND_CENTRES_DEG[above] - BAND_CENTRES_DEG[below]).rem_euclid(360.0);
        let travel = (hue - BAND_CENTRES_DEG[below]).rem_euclid(360.0);
        let from_below = ease(travel, reach[below][1]);
        let from_above = ease(span - travel, reach[above][0]);
        let total = from_below + from_above;
        // Reaches that leave a gap between two bands hand it over at its middle.
        let weight = if total > 0.0 {
            from_below / total
        } else if 2.0 * travel < span {
            1.0
        } else {
            0.0
        };
        nodes[below] * weight + nodes[above] * (1.0 - weight)
    })
}

impl Plan {
    pub fn new(params: &HSLAdjustments, scale: DetailScale) -> Self {
        let channels = super::hsl::channels(params);
        let amount = |v: i32| v.clamp(-100, 100) as f32 / 100.0;
        let hue_nodes = std::array::from_fn(|i| {
            let a = amount(channels[i].hue);
            let (end, bend) = if a < 0.0 {
                (HUE_MINUS_DEG[i], HUE_MINUS_BEND[i])
            } else {
                (HUE_PLUS_DEG[i], HUE_PLUS_BEND[i])
            };
            a.signum() * a.abs() * (1.0 + bend - bend * a.abs()) * end.to_radians()
        });
        Self::from_hue_nodes(params, scale, hue_nodes)
    }

    fn from_hue_nodes(params: &HSLAdjustments, scale: DetailScale, hue_nodes: [f32; 8]) -> Self {
        let channels = super::hsl::channels(params);
        let amount = |v: i32| v.clamp(-100, 100) as f32 / 100.0;
        let reach = &BAND_REACH_DEG;
        let hue = interpolate(hue_nodes, reach);
        // Saturation gain (1 + a)^1.2 below zero, 2^(SATURATION_PLUS_EV
        // a^SATURATION_PLUS_CURVE) above, times what the Hue slider carries;
        // the node holds it as upstream's 1 + (gain - 1) / 2.
        let saturation = interpolate(
            std::array::from_fn(|i| {
                let a = amount(channels[i].saturation);
                let hue = amount(channels[i].hue);
                let gain = if a < 0.0 {
                    (1.0 + a).powf(1.2)
                } else {
                    (SATURATION_PLUS_EV[i] * a.powf(SATURATION_PLUS_CURVE[i])).exp2()
                };
                let carried = if hue < 0.0 {
                    HUE_MINUS_SATURATION[i]
                } else {
                    HUE_PLUS_SATURATION[i]
                }
                .powf(hue.abs());
                1.0 + (gain * carried - 1.0) / 2.0
            }),
            reach,
        );
        // The Luminance slider, plus what the Hue and Saturation sliders of the
        // band carry onto its luminance.
        let side = |a: f32, minus: f32, plus: f32| a.abs() * if a < 0.0 { minus } else { plus };
        let brightness = std::array::from_fn(|i| {
            let luminance = amount(channels[i].luminance);
            let hue = amount(channels[i].hue);
            let saturation = amount(channels[i].saturation);
            let own = luminance
                * if luminance < 0.0 {
                    LUMINANCE_DARKEN[i]
                } else {
                    LUMINANCE_BRIGHTEN[i]
                };
            let carried = side(hue, HUE_MINUS_LUMINANCE[i], HUE_PLUS_LUMINANCE[i])
                + side(
                    saturation,
                    SATURATION_MINUS_LUMINANCE[i],
                    SATURATION_PLUS_LUMINANCE[i],
                );
            (1.0 + own + carried).max(0.0)
        });
        let max_brightness = brightness.into_iter().fold(1.0_f32, f32::max);
        let brightness = interpolate(brightness, reach);
        let gamut = gamut_lut();
        Self {
            lut: (0..LUT_SIZE)
                .map(|i| [hue[i], saturation[i], brightness[i], gamut[i]])
                .collect(),
            scale: scale.factor(),
            max_brightness,
            desaturate_all: channels.iter().all(|c| c.saturation <= -100),
            exposure_gain: 1.0,
            perceptual: false,
        }
    }

    /// The plan for a develop whose Exposure slider, applied later in the tone
    /// stage, scales the frame by `2^exposure_ev`: the luminance weight reads
    /// the luminance the pixel ends with, as the reference applies Exposure
    /// before its HSL.
    pub fn after_exposure(self, exposure_ev: f32) -> Self {
        Self {
            exposure_gain: exposure_ev.exp2(),
            ..self
        }
    }

    /// The gain on the luminance the UCS conversion reads, undone on the way
    /// out: the Exposure gain for the perceptual math, 1 otherwise.
    pub fn ucs_gain(&self) -> f32 {
        if self.perceptual {
            self.exposure_gain
        } else {
            1.0
        }
    }
}

pub(crate) fn weights() -> &'static [f32] {
    static WEIGHTS: OnceLock<Vec<f32>> = OnceLock::new();
    WEIGHTS.get_or_init(|| {
        (-4096..=4096)
            .map(|i| (1.0 / (1.0 + (-30.0 * i as f64 / 4096.0).exp())) as f32)
            .collect()
    })
}

fn weight(saturation: f32) -> f32 {
    let x = 4096.0 * (1.0 + saturation.clamp(-1.0, 1.0 - 1.0 / 4096.0));
    let base = x.floor() as usize;
    weights()[base] + (x - base as f32) * (weights()[base + 1] - weights()[base])
}

pub(crate) fn lightness(y: f32) -> f32 {
    let hat = y.max(0.0).powf(0.631651345306265);
    2.098883786377 * hat / (hat + 1.12426773749357)
}

fn xy_to_uv(x: f32, y: f32) -> [f32; 2] {
    let d = 0.318707282433486 * x + 2.16743692732158 * y + 0.291320554395942;
    let u = (-0.783941002840055 * x + 0.277512987809202 * y + 0.153836578598858) / d;
    let v = (0.745273540913283 * x - 0.205375866083878 * y - 0.165478376301988) / d;
    let u = 1.39656225667 * u / (u.abs() + 1.49217352929);
    let v = 1.4513954287 * v / (v.abs() + 1.52488637914);
    [
        -1.124983854323892 * u - 0.980483721769325 * v,
        1.86323315098672 * u + 1.971853092390862 * v,
    ]
}

fn mat_pixel(m: &[[f32; 3]; 3], p: [f32; 3]) -> [f32; 3] {
    m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2])
}

/// `ucs_gain` scales the luminance the UCS lightness reads ([`Plan::ucs_gain`]).
fn input(pixel: [f32; 3], ucs_gain: f32) -> Pixel {
    let xyz = mat_pixel(rgb_to_xyz(), pixel);
    let sum = xyz.iter().sum::<f32>();
    // Signed XYZ retains negative RGB components; no working-gamut clipping.
    let (x, y) = if sum > 0.0 {
        (xyz[0] / sum, xyz[1] / sum)
    } else {
        (0.3127, 0.3290)
    };
    let uv = xy_to_uv(x, y);
    let max = pixel.into_iter().fold(f32::NEG_INFINITY, f32::max);
    let min = pixel.into_iter().fold(f32::INFINITY, f32::min);
    let sat = if max > NORM_MIN && max - min > NORM_MIN {
        (max - min) / max
    } else {
        0.0
    };
    [uv[0], uv[1], lightness(xyz[1] * ucs_gain), sat]
}

fn hsb(uv: Pixel) -> Pixel {
    let white = lightness(2.0);
    let c = 15.932993652962535
        * uv[2].powf(0.6523997524738018)
        * (uv[0] * uv[0] + uv[1] * uv[1]).powf(0.6007557017508491)
        / white;
    let b = uv[2] / white * (c.powf(1.33654221029386) + 1.0);
    [
        uv[1].atan2(uv[0]),
        if b > 0.0 { c / b } else { 0.0 },
        b,
        0.0,
    ]
}

fn delta_hue(a: f32, b: f32) -> f32 {
    let diff = a - b;
    if diff < -PI {
        diff + TAU
    } else if diff > PI {
        diff - TAU
    } else {
        diff
    }
}

/// Working-gamut boundary as squared UCS colorfulness per hue, marched along
/// the Rec.2020 primaries triangle as darktable dt_UCS_22_build_gamut_LUT does.
/// Trigonometry runs in f64 on both this and the native oracle, since f32
/// `tan`/`atan2` differ between C runtimes and Rust targets.
pub(crate) fn gamut_lut() -> &'static [f32; LUT_SIZE] {
    let atan2_f64 = |y: f32, x: f32| (y as f64).atan2(x as f64) as f32;
    static LUT: OnceLock<[f32; LUT_SIZE]> = OnceLock::new();
    LUT.get_or_init(|| {
        let m = rgb_to_xyz();
        // Upstream xyY conversion floors XYZ at zero, e.g. red's -3e-8 Z roundoff.
        let primary = |c: usize| {
            let xyz = [0, 1, 2].map(|r| m[r][c].max(0.0));
            let sum = xyz[0] + xyz[1] + xyz[2];
            [xyz[0] / sum, xyz[1] / sum]
        };
        let (red, green, blue) = (primary(0), primary(1), primary(2));
        let white = [0.3127_f32, 0.3290];
        let angle_of = |p: [f32; 2]| atan2_f64(p[1] - white[1], p[0] - white[0]);
        let (h_red, h_green, h_blue) = (angle_of(red), angle_of(green), angle_of(blue));
        let edge = |from: [f32; 2], to: [f32; 2], tan: f32| {
            let t = (white[1] - from[1] + tan * (from[0] - white[0]))
                / (to[1] - from[1] + tan * (from[0] - to[0]));
            [
                from[0] + t * (to[0] - from[0]),
                from[1] + t * (to[1] - from[1]),
            ]
        };
        let mut lut = [0.0_f32; LUT_SIZE];
        let mut samples = [0.0_f32; LUT_SIZE];
        for i in 0..50 * LUT_SIZE {
            let angle = -PI + i as f32 / (50 * LUT_SIZE) as f32 * TAU;
            let tan = (angle as f64).tan() as f32;
            let t1 = delta_hue(angle, h_blue) / delta_hue(h_red, h_blue);
            let t2 = delta_hue(angle, h_red) / delta_hue(h_green, h_red);
            let t3 = delta_hue(angle, h_green) / delta_hue(h_blue, h_green);
            let xy = if (0.0..=1.0).contains(&t1) {
                edge(blue, red, tan)
            } else if (0.0..=1.0).contains(&t2) {
                edge(red, green, tan)
            } else if (0.0..=1.0).contains(&t3) {
                edge(green, blue, tan)
            } else {
                [0.0, 0.0]
            };
            let uv = xy_to_uv(xy[0], xy[1]);
            let hue = atan2_f64(uv[1], uv[0]);
            let index = ((LUT_SIZE - 1) as f32 * (hue + PI) / TAU).round() as i32;
            let index = index.rem_euclid(LUT_SIZE as i32) as usize;
            lut[index] += uv[0] * uv[0] + uv[1] * uv[1];
            samples[index] += 1.0;
        }
        std::array::from_fn(|i| lut[i] / samples[i].max(1.0))
    })
}

/// A colour already at the boundary has no room to ease into (`norm` zero)
/// and stops there. The guard keeps the division out of that case: its
/// infinity is not a result every GPU driver defines. Mirrored in
/// `shaders/hsl_equalizer.wgsl`.
fn soft_clip(x: f32, soft: f32, hard: f32) -> f32 {
    let norm = hard - soft;
    if x > soft && norm > 0.0 {
        soft + (1.0 - (-(x - soft) / norm).exp()) * norm
    } else {
        x.min(hard)
    }
}

/// Soft-clip colorfulness into the working gamut at constant lightness.
/// darktable gamut_map_HSB clips saturation at constant brightness using the
/// boundary of a different brightness, exact only for small excursions; strong
/// saturation and brightness gains land far outside. The knee never sits below
/// the pixel's own input colorfulness, so an edit that does not push a color
/// outward leaves it, even out of gamut, unchanged.
fn gamut_map(hsb: &mut Pixel, gamut_m2: f32, input_m2: f32) {
    let white = lightness(2.0);
    let c = hsb[1] * hsb[2];
    let l = hsb[2] / (c.powf(1.33654221029386) + 1.0) * white;
    if l <= 0.0 {
        return;
    }
    let scale = 15.932993652962535 * l.powf(0.6523997524738018) / white;
    let m = (c / scale).powf(0.8322850678616855);
    let (gamut, own) = (gamut_m2.sqrt(), input_m2.sqrt());
    let limited = soft_clip(m, (0.8 * gamut).max(own), gamut.max(own));
    if limited >= m {
        return;
    }
    let c = scale * (limited * limited).powf(0.6007557017508491);
    let b = l / white * (c.powf(1.33654221029386) + 1.0);
    hsb[1] = c / b;
    hsb[2] = b;
}

/// Luminance model, measured pixel-paired on reference renders of one frame
/// (all bands at -100 and +100 against exposure-matched references). The
/// reference shift grows with chroma and with the color's lightness and leaves
/// greys and shadows nearly alone; upstream's `B * (1 + 8 * S * (b - 1))`
/// instead reaches zero at S = 1/8 for -100. A fully weighted color moves by
/// these EV at -100/+100; the weight is UCS saturation over
/// `LUMINANCE_FULL_SATURATION` times (luminance over `LUMINANCE_FULL_Y`)^0.75,
/// each capped at one. On reference renders of 24 photos the move of every
/// band grows with the colour's lightness on that law, from a tenth of its
/// full value in deep shadows to all of it in the upper midtones. The
/// luminance is the one after Exposure (`Plan::exposure_gain`), measured at
/// Exposure 0.
const LUMINANCE_DARKEN_EV: f32 = 5.4;
const LUMINANCE_BRIGHTEN_EV: f32 = 3.3;
const LUMINANCE_FULL_SATURATION: f32 = 0.05;
const LUMINANCE_FULL_Y: f32 = 0.223;

/// Scale the luminance by `ev` stops, weighted by the color's luminance times
/// `exposure_gain`, at constant colorfulness. Multiplicative, so it never
/// reaches black and leaves shadows nearly untouched.
fn shift_lightness(hsb: &mut Pixel, ev: f32, exposure_gain: f32) {
    let white = lightness(2.0);
    let c = hsb[1] * hsb[2];
    let l = hsb[2] / (c.powf(1.33654221029386) + 1.0) * white;
    if l <= 0.0 || ev == 0.0 || l >= 2.098883786377 {
        return;
    }
    let grey = (1.12426773749357 * l / (2.098883786377 - l))
        .powf(1.5831518565279648)
        .cbrt();
    let weight = (grey * grey * grey * exposure_gain / LUMINANCE_FULL_Y)
        .min(1.0)
        .powf(0.75);
    let shifted = grey * (ev * weight / 3.0).exp2();
    let target = lightness(shifted * shifted * shifted);
    let c = c * (target / l).powf(0.6523997524738018);
    let b = target / white * (c.powf(1.33654221029386) + 1.0);
    hsb[1] = if b > 0.0 { c / b } else { 0.0 };
    hsb[2] = b;
}

/// Brightening converges on the module white instead of the L* asymptote,
/// where Y diverges; a pixel already above white is not brightened further.
/// Chroma follows the limited lightness at constant colorfulness.
fn limit_brightening(hsb: &mut Pixel, input_l: f32) {
    let white = lightness(2.0);
    let c = hsb[1] * hsb[2];
    let l = hsb[2] / (c.powf(1.33654221029386) + 1.0) * white;
    if l <= input_l || l <= 0.0 {
        return;
    }
    let hard = input_l.max(white);
    let limited = if hard <= input_l {
        input_l
    } else {
        soft_clip(l, input_l + 0.8 * (hard - input_l), hard)
    };
    let c = c * (limited / l).powf(0.6523997524738018);
    let b = limited / white * (c.powf(1.33654221029386) + 1.0);
    hsb[1] = if b > 0.0 { c / b } else { 0.0 };
    hsb[2] = b;
}

/// `ucs_inverse` takes the gain [`input`] read back off the luminance.
fn output(hsb: Pixel, original: [f32; 3], ucs_inverse: f32) -> [f32; 3] {
    let c = hsb[1] * hsb[2];
    let l = (hsb[2] / (c.powf(1.33654221029386) + 1.0) * lightness(2.0)).clamp(0.0, 2.09885);
    let m = if l > 0.0 {
        (c * lightness(2.0) / (15.932993652962535 * l.powf(0.6523997524738018)))
            .powf(0.8322850678616855)
    } else {
        0.0
    };
    let u = m * hsb[0].cos();
    let v = m * hsb[0].sin();
    let us = -5.037522385190711 * u - 2.504856328185843 * v;
    let vs = 4.760029407436461 * u + 2.874012963239247 * v;
    let u = -1.49217352929 * us / (us.abs() - 1.39656225667);
    let v = -1.52488637914 * vs / (vs.abs() - 1.4513954287);
    let xd = 0.167171472114775 * u + 0.141299802443708 * v - 0.00801531300850582;
    let yd = -0.150959086409163 * u - 0.155185060382272 * v - 0.00843312433578007;
    let d = 0.940254742367256 * u + v - 0.0256325967652889;
    let y = (1.12426773749357 * l / (2.098883786377 - l)).powf(1.5831518565279648) * ucs_inverse;
    // The UCS inverse extrapolates signed colors, but y approaching zero while
    // x/z remain finite makes X/Y and Z/Y unbounded. Fade out that invalid
    // extrapolation before it magnifies small input differences into sparks.
    // |X/Y| + |Z/Y| <= 100 keeps upstream; >= 200 keeps the input.
    let condition = yd.abs() / (xd.abs() + (d - xd - yd).abs()).max(f32::MIN_POSITIVE);
    if condition <= 0.005 {
        return original;
    }
    let result = mat_pixel(
        &XYZ_D65_TO_LIN_REC2020,
        [y * xd / yd, y, y * (d - xd - yd) / yd],
    );
    if condition >= 0.01 {
        return result;
    }
    let t = (condition - 0.005) / 0.005;
    let blend = t * t * (3.0 - 2.0 * t);
    std::array::from_fn(|c| original[c] + blend * (result[c] - original[c]))
}

/// Zero-order recursive Gaussian from darktable common/gaussian.c.
pub(crate) fn gaussian_coefficients(sigma: f32) -> [f32; 8] {
    let alpha = 1.695 / sigma;
    let ema = (-alpha).exp();
    let ema2 = (-2.0 * alpha).exp();
    let b1 = -2.0 * ema;
    let b2 = ema2;
    let k = (1.0 - ema) * (1.0 - ema) / (1.0 + 2.0 * alpha * ema - ema2);
    let a = [
        k,
        k * (alpha - 1.0) * ema,
        k * (alpha + 1.0) * ema,
        -k * ema2,
    ];
    [
        a[0],
        a[1],
        a[2],
        a[3],
        b1,
        b2,
        (a[0] + a[1]) / (1.0 + b1 + b2),
        (a[2] + a[3]) / (1.0 + b1 + b2),
    ]
}

fn blur(
    data: &mut [Pixel],
    scratch: &mut [Pixel],
    width: usize,
    height: usize,
    mask: u32,
    sigma: f32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<()> {
    let [a0, a1, a2, a3, b1, b2, cp, cn] = gaussian_coefficients(sigma);
    for vertical in [true, false] {
        let (lines, length, stride) = if vertical {
            (width, height, width)
        } else {
            (height, width, 1)
        };
        let (source, destination) = if vertical {
            (&*data, &mut *scratch)
        } else {
            (&*scratch, &mut *data)
        };
        for line in 0..lines {
            if should_abort() {
                return None;
            }
            let start = if vertical { line } else { line * width };
            for c in 0..4 {
                if mask & (1 << c) == 0 {
                    continue;
                }
                let mut xp = source[start][c].clamp(-1e9, 1e9);
                let mut yb = xp * cp;
                let mut yp = yb;
                for i in 0..length {
                    let index = start + i * stride;
                    let xc = source[index][c].clamp(-1e9, 1e9);
                    let yc = a0 * xc + a1 * xp - b1 * yp - b2 * yb;
                    destination[index][c] = yc;
                    xp = xc;
                    yb = yp;
                    yp = yc;
                }
                let mut xn = source[start + (length - 1) * stride][c].clamp(-1e9, 1e9);
                let mut xa = xn;
                let mut yn = xn * cn;
                let mut ya = yn;
                for i in (0..length).rev() {
                    let index = start + i * stride;
                    let xc = source[index][c].clamp(-1e9, 1e9);
                    let yc = a2 * xn + a3 * xa - b1 * yn - b2 * ya;
                    destination[index][c] += yc;
                    xa = xn;
                    xn = xc;
                    ya = yn;
                    yn = yc;
                }
            }
        }
    }
    Some(())
}

fn covariance(uv: Pixel) -> Pixel {
    [uv[0] * uv[0], uv[0] * uv[1], uv[0] * uv[1], uv[1] * uv[1]]
}

fn fit(cov: Pixel, corr: Pixel, eps: f32) -> Pixel {
    let s = [cov[0] + eps, cov[1], cov[2], cov[3] + eps];
    let det = s[0] * s[3] - s[1] * s[2];
    if det.abs() <= 4.0 * f32::EPSILON {
        return [0.0; 4];
    }
    let inv = [s[3] / det, -s[1] / det, -s[2] / det, s[0] / det];
    [
        corr[0] * inv[0] + corr[1] * inv[1],
        corr[0] * inv[2] + corr[1] * inv[3],
        corr[2] * inv[0] + corr[3] * inv[1],
        corr[2] * inv[2] + corr[3] * inv[3],
    ]
}

fn lookup(lut: &[Pixel], hue: f32) -> Pixel {
    let x = LUT_SIZE as f32 * (hue + PI) / TAU;
    let base = x.floor();
    let i = base as i32 as usize & (LUT_SIZE - 1);
    let j = (i + 1) & (LUT_SIZE - 1);
    std::array::from_fn(|c| lut[i][c] + (x - base) * (lut[j][c] - lut[i][c]))
}

pub(crate) fn apply_cancellable(
    image: &mut LinearImage,
    plan: &Plan,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<()> {
    let w = image.width as usize;
    let h = image.height as usize;
    if h <= STRIP_ROWS + 2 * HALO {
        return apply_strip(image, plan, should_abort);
    }
    let mut previous = Vec::new();
    for start in (0..h).step_by(STRIP_ROWS) {
        if should_abort() {
            return None;
        }
        let end = (start + STRIP_ROWS).min(h);
        let top = start.saturating_sub(HALO);
        let bottom = (end + HALO).min(h);
        let mut pixels = Vec::with_capacity((bottom - top) * w);
        pixels.extend_from_slice(&previous);
        pixels.extend_from_slice(&image.pixels[start * w..bottom * w]);
        // Save original rows needed by the next strip before committing edits.
        previous = image.pixels[(end - HALO) * w..end * w].to_vec();
        let mut strip = LinearImage {
            width: image.width,
            height: (bottom - top) as u32,
            pixels,
        };
        apply_strip(&mut strip, plan, should_abort)?;
        image.pixels[start * w..end * w]
            .copy_from_slice(&strip.pixels[(start - top) * w..(end - top) * w]);
    }
    Some(())
}

fn apply_strip(
    image: &mut LinearImage,
    plan: &Plan,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<()> {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return Some(());
    }
    let n = image.pixels.len();
    let ucs_gain = plan.ucs_gain();
    let mut uv = Vec::with_capacity(n);
    for row in image.pixels.chunks(w) {
        if should_abort() {
            return None;
        }
        uv.extend(row.iter().map(|&pixel| input(pixel, ucs_gain)));
    }
    let mut scratch = vec![[0.0; 4]; n];
    let mut cov = vec![[0.0; 4]; n];
    let mut a = vec![[0.0; 4]; n];
    let mut b = vec![[0.0; 4]; n];
    let hue_sigma = (0.75 * plan.scale).max(0.2);
    let par_sigma = (0.5 * plan.scale).max(0.2);
    let sat_sigma = plan.scale.max(0.5);
    blur(&mut uv, &mut scratch, w, h, 8, sat_sigma, should_abort)?;
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        cov[i] = covariance(uv[i]);
    }
    blur(&mut uv, &mut scratch, w, h, 3, hue_sigma, should_abort)?;
    blur(&mut cov, &mut scratch, w, h, 15, hue_sigma, should_abort)?;
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        let outer = covariance(uv[i]);
        let c = std::array::from_fn(|k| cov[i][k] - outer[k]);
        a[i] = fit(c, c, 1e-5);
        b[i][0] = uv[i][0] - a[i][0] * uv[i][0] - a[i][1] * uv[i][1];
        b[i][1] = uv[i][1] - a[i][2] * uv[i][0] - a[i][3] * uv[i][1];
    }
    blur(&mut a, &mut scratch, w, h, 15, hue_sigma, should_abort)?;
    blur(&mut b, &mut scratch, w, h, 3, hue_sigma, should_abort)?;
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        let u = uv[i];
        let weight = weight(u[3] - 0.06);
        uv[i][0] = u[0] + weight * (a[i][0] * u[0] + a[i][1] * u[1] + b[i][0] - u[0]);
        uv[i][1] = u[1] + weight * (a[i][2] * u[0] + a[i][3] * u[1] + b[i][1] - u[1]);
    }
    // b now holds HSB and the saturation gradient; corrections stay separate.
    let mut corrections = vec![[0.0; 4]; n];
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        b[i] = hsb(uv[i]);
        let boosts = lookup(&plan.lut, b[i][0]);
        // The perceptual math keeps upstream's linear saturation scale. The
        // measured weight saturates, so the bounded lightness shift below
        // reaches its authority, never zero.
        let ramp = if plan.perceptual {
            b[i][1]
        } else {
            (b[i][1] / LUMINANCE_FULL_SATURATION).clamp(0.0, 1.0)
        };
        corrections[i] = [boosts[0], boosts[1], ramp * (boosts[2] - 1.0), 0.0];
        if b[i][1] * b[i][2] <= NORM_MIN {
            corrections[i] = [0.0, 1.0, 0.0, 0.0];
        }
        // The guided filters never blur this lane: it keeps the input colorfulness.
        corrections[i][3] = uv[i][0] * uv[i][0] + uv[i][1] * uv[i][1];
        if w >= 3 && h >= 3 {
            let x = (i % w).clamp(1, w - 2);
            let y = (i / w).clamp(1, h - 2);
            let k = y * w + x;
            let at = |j: usize| uv[j][3];
            let gx = 47.0 / 255.0 * (at(k - w - 1) - at(k - w + 1) + at(k + w - 1) - at(k + w + 1))
                + 162.0 / 255.0 * (at(k - 1) - at(k + 1));
            let gy = 47.0 / 255.0 * (at(k - w - 1) - at(k + w - 1) + at(k - w + 1) - at(k + w + 1))
                + 162.0 / 255.0 * (at(k - w) - at(k + w));
            b[i][3] = 4.0
                * plan.max_brightness.sqrt()
                * plan.scale
                * plan.scale
                * (gx.hypot(gy) - 0.02).max(0.0).powi(2);
        }
        cov[i] = covariance(uv[i]);
        a[i] = [
            uv[i][0] * corrections[i][1],
            uv[i][1] * corrections[i][1],
            uv[i][0] * corrections[i][2],
            uv[i][1] * corrections[i][2],
        ];
    }
    blur(&mut b, &mut scratch, w, h, 8, sat_sigma, should_abort)?;
    blur(&mut uv, &mut scratch, w, h, 3, par_sigma, should_abort)?;
    blur(&mut cov, &mut scratch, w, h, 15, par_sigma, should_abort)?;
    blur(
        &mut corrections,
        &mut scratch,
        w,
        h,
        3,
        par_sigma,
        should_abort,
    )?;
    blur(
        &mut corrections,
        &mut scratch,
        w,
        h,
        4,
        0.1 * par_sigma,
        should_abort,
    )?;
    blur(&mut a, &mut scratch, w, h, 15, par_sigma, should_abort)?;
    // cov is reused for intercepts after the guide fit.
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        let u = uv[i];
        let outer = covariance(u);
        let c = std::array::from_fn(|k| cov[i][k] - outer[k]);
        let corr = [
            a[i][0] - u[0] * corrections[i][1],
            a[i][1] - u[1] * corrections[i][1],
            a[i][2] - u[0] * corrections[i][2],
            a[i][3] - u[1] * corrections[i][2],
        ];
        a[i] = fit(c, corr, 1e-6);
        cov[i] = [
            corrections[i][1] - a[i][0] * u[0] - a[i][1] * u[1],
            corrections[i][2] - a[i][2] * u[0] - a[i][3] * u[1],
            0.0,
            0.0,
        ];
    }
    blur(&mut a, &mut scratch, w, h, 15, par_sigma, should_abort)?;
    blur(&mut cov, &mut scratch, w, h, 3, par_sigma, should_abort)?;
    for i in 0..n {
        if i % w == 0 && should_abort() {
            return None;
        }
        let u = uv[i];
        let sat = 1.0 + (a[i][0] * u[0] + a[i][1] * u[1] + cov[i][0] - 1.0) * weight(u[3] - 0.06);
        let bright = (a[i][2] * u[0] + a[i][3] * u[1] + cov[i][1])
            * (1.0 - b[i][3].clamp(0.0, 1.0))
            * weight(u[3] - 0.06 - 0.01 * plan.max_brightness);
        b[i][0] += corrections[i][0];
        b[i][1] = (b[i][1] * (1.0 + 2.0 * (sat - 1.0))).max(0.0);
        if plan.desaturate_all {
            b[i][1] = 0.0;
        }
        if plan.perceptual {
            b[i][2] = (b[i][2] * (1.0 + 8.0 * bright)).max(0.0);
        } else {
            let authority = if bright < 0.0 {
                LUMINANCE_DARKEN_EV
            } else {
                LUMINANCE_BRIGHTEN_EV
            };
            shift_lightness(&mut b[i], authority * bright, plan.exposure_gain);
        }
        let gamut_m2 = lookup(&plan.lut, b[i][0])[3];
        gamut_map(&mut b[i], gamut_m2, corrections[i][3]);
        limit_brightening(&mut b[i], u[2]);
        let result = output(b[i], image.pixels[i], 1.0 / ucs_gain);
        // UCS has no representation for nonpositive luminance. Preserve those
        // pixels and invalid extrapolations instead of destroying signed data.
        if u[2] > 0.0 && result.iter().all(|v| v.is_finite()) {
            image.pixels[i] = result;
        }
    }
    Some(())
}
