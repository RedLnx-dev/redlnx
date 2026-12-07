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
// Automatic fringe removal behind the Defringe "Automatic" switch. A purple or
// green pixel is a fringe only where a strong luminance edge lies within a few
// pixels; there its chroma is pulled toward the chromaticity of the flat
// neighbourhood around the edge, so a fringe on a blue sky turns sky-coloured
// instead of grey, and a true purple area keeps its colour: its own flat
// neighbourhood is purple. Flat areas never change. Luminance is preserved.
// The reference is low-frequency, so it is taken on a grid `DOWNSAMPLE` times
// coarser and read back bilinearly. A second, dark-weighted reference was
// measured too: the violet glow spreading into dark flats protected itself.
//
// The manual Defringe bands ride the same pass: at an edge, a pixel in a band
// moves toward the same reference by the band's Amount. Flat areas stay out
// of reach, so a true violet keeps its colour at any Amount.

use rayon::prelude::*;
use redlnx_common::DefringeSettings;
use redlnx_common::utils::smoothstep;

use super::{HueBand, band_weight, hue_bands, selection_rgb};
use crate::color::{LUMA_B, LUMA_G, LUMA_R, luma_linear, rgb_to_hsl};
use crate::filters::gaussian_blur;
use crate::operators::detail::DetailScale;
use crate::pipeline::LinearImage;

/// Reach of the edge test around each pixel, native px.
pub(crate) const EDGE_RADIUS: f32 = 4.0;
/// Extent of the flat neighbourhood a fringe takes its colour from, native px.
pub(crate) const REFERENCE_SIGMA: f32 = 6.0;
/// Native px per reference cell.
pub(crate) const DOWNSAMPLE: f32 = 4.0;
/// Luminance offset of the contrast measure: shadow noise below it cannot
/// make an edge.
pub(crate) const CONTRAST_FLOOR: f32 = 0.02;
/// Local contrast (EV) where the correction starts and where it is full.
/// Wider reach or a lower start also took true violets (p5 30%).
pub(crate) const CONTRAST_LOW: f32 = 1.5;
pub(crate) const CONTRAST_HIGH: f32 = 3.0;
/// Weight of the pixel itself, as a neutral sample, in the reference: without
/// flat neighbours the reference falls back to neutral.
pub(crate) const NEUTRAL_PRIOR: f32 = 0.05;
/// Reference chroma below which its hue is too uncertain to protect.
pub(crate) const HUE_CONFIDENCE: f32 = 0.1;
/// Reference planes `f·(R−Y), f·(B−Y), f·Y`; green chroma follows from the
/// zero luminance of a chroma vector.
pub(crate) const PLANES: usize = 3;
/// Fringe bands on the Defringe Hue scales: Purple from blue to magenta,
/// Green from yellow-green to teal. The XMP defaults 30-70 / 40-60 leave
/// magenta and blue fringes in.
const PURPLE_HUE: [f32; 2] = [15.0, 100.0];
const GREEN_HUE: [f32; 2] = [25.0, 75.0];

/// The bands of one pass: the automatic pair when the automatic switch is on,
/// and the manual Purple and Green bands when set.
#[derive(Clone, Copy)]
pub(crate) struct Bands {
    pub(crate) automatic: Option<[HueBand; 2]>,
    pub(crate) manual: [Option<HueBand>; 2],
}

impl Bands {
    pub(crate) fn of(automatic: bool, manual: &DefringeSettings) -> Self {
        let (purple, green) = hue_bands(manual);
        Self {
            automatic: automatic.then(auto_bands),
            manual: [purple, green],
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.automatic.is_some() || self.manual.iter().any(Option::is_some)
    }
}

pub(crate) fn auto_bands() -> [HueBand; 2] {
    let (purple, green) = hue_bands(&DefringeSettings {
        purple_amount: 100.0,
        purple_hue_low: PURPLE_HUE[0],
        purple_hue_high: PURPLE_HUE[1],
        green_amount: 100.0,
        green_hue_low: GREEN_HUE[0],
        green_hue_high: GREEN_HUE[1],
        enable_purple: true,
        enable_green: true,
        automatic: false,
    });
    [
        purple.expect("the auto purple band is active"),
        green.expect("the auto green band is active"),
    ]
}

/// Edge weight from the luminance extremes around a pixel.
pub(crate) fn edge_weight(high: f32, low: f32) -> f32 {
    let contrast = ((high.max(0.0) + CONTRAST_FLOOR) / (low.max(0.0) + CONTRAST_FLOOR)).log2();
    smoothstep(CONTRAST_LOW, CONTRAST_HIGH, contrast)
}

pub(crate) fn radius(scale: DetailScale) -> usize {
    scale.px(EDGE_RADIUS).round().max(1.0) as usize
}

/// Reference cell side (px of this buffer) and the blur sigma on that grid.
pub(crate) fn grid(scale: DetailScale) -> (usize, f32) {
    let cell = scale.px(DOWNSAMPLE).round().clamp(1.0, DOWNSAMPLE) as usize;
    (cell, (scale.px(REFERENCE_SIGMA) / cell as f32).max(0.5))
}

/// One pixel's contribution to the reference planes, weighted by
/// `(1 - edge) / (Y + CONTRAST_FLOOR)`: flats only, a dark flat counting about
/// as much as a bright one. A luminance weight lets a bright sky give its colour
/// to the edge of a thin dark leaf beside it.
pub(crate) fn planes(px: [f32; 3], edge: f32) -> [f32; PLANES] {
    let y = luma_linear(px);
    let flat = (1.0 - edge) / (y.max(0.0) + CONTRAST_FLOOR);
    [flat * (px[0] - y), flat * (px[2] - y), flat * y.max(0.0)]
}

pub fn apply_scaled(image: &mut LinearImage, scale: DetailScale, bands: &Bands) {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 || image.pixels.len() != w * h || !bands.is_active() {
        return;
    }
    let radius = radius(scale);
    let luma: Vec<f32> = image.pixels.par_iter().map(|&p| luma_linear(p)).collect();
    let (high, low) = rayon::join(
        || box_extreme(&luma, w, h, radius, f32::max),
        || box_extreme(&luma, w, h, radius, f32::min),
    );
    let (cell, sigma) = grid(scale);
    let (gw, gh) = (w.div_ceil(cell), h.div_ceil(cell));
    // Cell means of the reference planes, then the Gaussian on the grid.
    let cells: Vec<[f32; PLANES]> = (0..gw * gh)
        .into_par_iter()
        .map(|c| {
            let (cx, cy) = (c % gw * cell, c / gw * cell);
            let mut sum = [0.0_f32; PLANES];
            let mut n = 0.0_f32;
            for y in cy..(cy + cell).min(h) {
                for x in cx..(cx + cell).min(w) {
                    let i = y * w + x;
                    let p = planes(image.pixels[i], edge_weight(high[i], low[i]));
                    for k in 0..PLANES {
                        sum[k] += p[k];
                    }
                    n += 1.0;
                }
            }
            sum.map(|v| v / n)
        })
        .collect();
    let blurred: Vec<Vec<f32>> = (0..PLANES)
        .into_par_iter()
        .map(|k| {
            let plane: Vec<f32> = cells.iter().map(|c| c[k]).collect();
            gaussian_blur(&plane, gw, gh, sigma)
        })
        .collect();
    image
        .pixels
        .par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, px) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let sums = reference_at(&blurred, gw, gh, cell, x, y);
                *px = correct(*px, high[i], low[i], sums, bands);
            }
        });
}

/// The blurred grid planes at pixel `(x, y)`: bilinear between cell centres.
fn reference_at(
    planes: &[Vec<f32>],
    gw: usize,
    gh: usize,
    cell: usize,
    x: usize,
    y: usize,
) -> [f32; PLANES] {
    let u = ((x as f32 + 0.5) / cell as f32 - 0.5).clamp(0.0, (gw - 1) as f32);
    let v = ((y as f32 + 0.5) / cell as f32 - 0.5).clamp(0.0, (gh - 1) as f32);
    let (u0, v0) = (u as usize, v as usize);
    let (u1, v1) = ((u0 + 1).min(gw - 1), (v0 + 1).min(gh - 1));
    let (fu, fv) = (u - u0 as f32, v - v0 as f32);
    std::array::from_fn(|k| {
        let p = &planes[k];
        let top = p[v0 * gw + u0] * (1.0 - fu) + p[v0 * gw + u1] * fu;
        let bottom = p[v1 * gw + u0] * (1.0 - fu) + p[v1 * gw + u1] * fu;
        top * (1.0 - fv) + bottom * fv
    })
}

/// One pixel's correction from its luminance extremes and the reference sums.
pub(crate) fn correct(
    px: [f32; 3],
    high: f32,
    low: f32,
    sums: [f32; PLANES],
    bands: &Bands,
) -> [f32; 3] {
    let edge = edge_weight(high, low);
    let y = luma_linear(px);
    if edge <= 0.0 || y <= 0.0 {
        return px;
    }
    let Some(selection) = selection_rgb(px) else {
        return px;
    };
    let hue = rgb_to_hsl(selection).0;
    let [purple, green] = bands
        .automatic
        .map_or([0.0; 2], |pair| pair.map(|band| band_weight(hue, band)));
    let band = purple.max(green);
    let manual = bands
        .manual
        .iter()
        .flatten()
        .map(|b| band_weight(hue, *b) * b.amount)
        .fold(0.0_f32, f32::max);
    if band <= 0.0 && manual <= 0.0 {
        return px;
    }
    let den = sums[2] + NEUTRAL_PRIOR * y / (y + CONTRAST_FLOOR);
    let (red, blue) = (sums[0] / den, sums[1] / den);
    let reference = [red, -(LUMA_R * red + LUMA_B * blue) / LUMA_G, blue];
    let own = px.map(|c| (c - y) / y);
    let norm = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let own_chroma = norm(own);
    if own_chroma <= 1e-6 {
        return px;
    }
    let ref_chroma = norm(reference);
    let excess = if green > purple {
        // A green as saturated as its surround's but of the same hue is a
        // true green (a lit lamp, foliage): only the off-hue part is fringe.
        let u = reference.map(|v| v / ref_chroma.max(1e-6));
        let along = (own[0] * u[0] + own[1] * u[1] + own[2] * u[2]).max(0.0)
            * smoothstep(0.0, HUE_CONFIDENCE, ref_chroma);
        (norm([0, 1, 2].map(|c| own[c] - along * u[c])) / own_chroma).min(1.0)
    } else {
        (1.0 - ref_chroma / own_chroma).clamp(0.0, 1.0)
    };
    let weight = edge * (band * excess).max(manual);
    [0, 1, 2].map(|c| px[c] + weight * (y * (1.0 + reference[c]) - px[c]))
}

/// Separable square max (or min) filter of half-width `radius`, edge-clamped.
fn box_extreme(
    src: &[f32],
    w: usize,
    h: usize,
    radius: usize,
    pick: fn(f32, f32) -> f32,
) -> Vec<f32> {
    let mut rows = vec![0.0_f32; w * h];
    rows.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        let row = &src[y * w..(y + 1) * w];
        for (x, value) in out.iter_mut().enumerate() {
            let window = &row[x.saturating_sub(radius)..=(x + radius).min(w - 1)];
            *value = window.iter().copied().reduce(pick).unwrap_or(0.0);
        }
    });
    let mut out = vec![0.0_f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, line)| {
        let top = y.saturating_sub(radius);
        let bottom = (y + radius).min(h - 1);
        line.copy_from_slice(&rows[top * w..(top + 1) * w]);
        for r in top + 1..=bottom {
            for (value, &other) in line.iter_mut().zip(&rows[r * w..(r + 1) * w]) {
                *value = pick(*value, other);
            }
        }
    });
    out
}
