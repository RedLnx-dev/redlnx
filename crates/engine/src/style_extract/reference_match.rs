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
// Colour match from one reference photograph: the distributional transfer of
// transfer.rs with a measured source in place of the canonical neutral. Both
// photos enter as the develop shows them (display-linear sRGB, before the
// photo's own look table). The map carries the source's OkLab L quantiles onto
// the reference's with a monotone curve and, per luma band, the source's
// chroma mean and spread onto the reference's. What that leaves off per hue is
// then closed per luma band and hue sector: the hue turns and the chroma
// scales by the gap between the two photos' mean hue and chroma there.
//
// Like is compared with like: when both photos carry a semantic label per
// pixel, only labels both of them show take part, and the reference is
// reweighted to the source's mix of them, so the sky of a landscape reference
// does not colour the skin of a portrait. Too little shared content is an
// abstention, not a guess.
//
// Declared limits: the result is one pixel-wise table, so two regions of the
// source with the same colour get the same move; a hue only turns within its
// own sector, only where both photos show it, and skin hues take a quarter of
// that correction.

use redlnx_common::utils::smoothstep;
use std::f32::consts::TAU;

use rayon::prelude::*;
use redlnx_render::oklab::{linear_srgb_to_oklab, oklab_to_linear_srgb};
use redlnx_render::operators::lut3d::bake::bake_lut_from_chain_encoded;
use redlnx_render::{LinearImage, Lut3D, LutEncoding};

use super::signature::{BandStats, LookSignature, N_BANDS, band_index, fill_empty_bands};

/// A label takes part when it covers at least this share of both photos.
pub const MIN_REGION_SHARE: f32 = 0.03;
/// Least share of the source whose content the reference also shows.
pub const MIN_SHARED_SOURCE: f32 = 0.5;
/// Least share of the reference that informs the match.
pub const MIN_SHARED_REFERENCE: f32 = 0.1;

/// Tone anchors: robust black, quartiles, robust white.
const QUANTILES: [f32; 5] = [0.02, 0.25, 0.5, 0.75, 0.98];
/// Bounds of the tone curve's slope between anchors: an exposure or contrast
/// gap the content explains (night against day) cannot crush or blow the photo.
const TONE_SLOPE: (f32, f32) = (0.4, 2.5);
/// Bounds of the saturation gain.
const CHROMA_GAIN: (f32, f32) = (0.33, 2.0);
/// Below this OkLab chroma a pixel counts as neutral and takes half the cast.
const NEUTRAL_CHROMA: f32 = 0.04;
/// From this OkLab L up a pixel is blown and keeps its own chroma.
const BLOWN_L: f32 = 0.97;
/// A luma band with less of the weight than this borrows its neighbour's stats.
const MIN_BAND_SHARE: f64 = 0.005;
/// Hue sectors per luma band of the hue correction.
const N_HUES: usize = 12;
/// OkLab chroma over which a pixel's hue phases into the hue correction.
const HUE_CHROMA: (f32, f32) = (0.02, 0.04);
/// Share of the weight a cell needs on both photos for its correction to
/// start, and to apply in full.
const CELL_SHARE: (f32, f32) = (0.003, 0.015);
/// Bound of the hue turn, in radians (25 degrees).
const MAX_TURN: f32 = 25.0 * TAU / 360.0;
/// Bound of the turn's step between neighbouring sectors: half a sector keeps
/// the hue order, so no two hues fold onto one.
const MAX_TURN_STEP: f32 = 0.5 * TAU / N_HUES as f32;
/// OkLab hue of skin, in radians (55 degrees).
const SKIN_HUE: f32 = 55.0 * TAU / 360.0;
/// Hue distance from skin where its protection starts to fade, and is gone.
const SKIN_RANGE: (f32, f32) = (25.0 * TAU / 360.0, 50.0 * TAU / 360.0);
/// Share of the hue correction a source colour of skin hue takes: a face
/// spans several luma bands, and a move that differs between them splits it.
const SKIN_LIMIT: f32 = 0.25;
/// Share of the gamut edge's chroma under which the move's chroma is kept
/// as it is; past it, chroma the move adds rolls off toward the edge.
const GAMUT_KNEE: f32 = 0.5;

/// One photo as the develop shows it.
pub struct MatchImage<'a> {
    /// Display-linear sRGB in `0..=1`.
    pub pixels: &'a [[f32; 3]],
    /// One semantic label per pixel; `None` when no segmentation ran.
    pub labels: Option<&'a [u8]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatchRefusal {
    /// A photo has no pixels, or labels that do not cover them.
    Empty,
    /// The photos share too little content for a colour to carry over.
    LittleSharedContent {
        source_share: f32,
        reference_share: f32,
    },
}

/// The fitted source -> reference colour move.
#[derive(Clone, Debug)]
pub struct ReferenceMatch {
    tone: ToneMap,
    source: LookSignature,
    reference: LookSignature,
    hue: HueCorrection,
    /// Labels that took part, ascending; empty when no segmentation ran.
    pub shared_labels: Vec<u8>,
    /// Share of each photo the shared labels cover (1 without segmentation).
    pub source_share: f32,
    pub reference_share: f32,
}

pub fn fit(source: &MatchImage, reference: &MatchImage) -> Result<ReferenceMatch, MatchRefusal> {
    let shared = shared_regions(source, reference)?;
    let (source_sig, source_q) =
        weighted_signature(source.pixels, &shared.source_weights).ok_or(MatchRefusal::Empty)?;
    let (reference_sig, reference_q) =
        weighted_signature(reference.pixels, &shared.reference_weights)
            .ok_or(MatchRefusal::Empty)?;
    let mut fitted = ReferenceMatch {
        tone: ToneMap::fit(&source_q, &reference_q),
        source: source_sig,
        reference: reference_sig,
        hue: HueCorrection::default(),
        shared_labels: shared.labels,
        source_share: shared.source_share,
        reference_share: shared.reference_share,
    };
    // The hue cells of the source are measured after the luma-band move, so
    // the correction closes only what that move left.
    let moved = hue_cells(
        weighted_labs(source.pixels, &shared.source_weights)
            .map(|([l, a, b], w)| (fitted.band_move(l, a, b).0, w)),
    );
    let target = hue_cells(weighted_labs(reference.pixels, &shared.reference_weights));
    fitted.hue = HueCorrection::fit(&moved, &target);
    Ok(fitted)
}

impl ReferenceMatch {
    /// One display-linear sRGB pixel moved toward the reference.
    pub fn map(&self, rgb: [f32; 3]) -> [f32; 3] {
        let [l, a, b] = linear_srgb_to_oklab(rgb[0], rgb[1], rgb[2]);
        let ([l_out, a_band, b_band], gain) = self.band_move(l, a, b);
        let [a_out, b_out] = self
            .hue
            .apply(l_out, a_band, b_band, gain, skin_limit(a, b));
        let keep = smoothstep(BLOWN_L, 1.0, l);
        in_gamut(
            l_out,
            a_out + (a - a_out) * keep,
            b_out + (b - b_out) * keep,
            (a * a + b * b).sqrt(),
        )
    }

    /// Tone curve plus the per-luma-band chroma move, in OkLab, and the
    /// band's saturation gain.
    fn band_move(&self, l: f32, a: f32, b: f32) -> ([f32; 3], f32) {
        let l_out = self.tone.eval(l).clamp(0.0, 1.0);
        let from = self.source.band_at(l);
        let to = self.reference.band_at(l_out);
        let gain = (spread(to) / spread(from).max(1e-4)).clamp(CHROMA_GAIN.0, CHROMA_GAIN.1);
        let chroma = (a * a + b * b).sqrt();
        let cast = 0.5 + 0.5 * smoothstep(0.0, NEUTRAL_CHROMA, chroma);
        let lab = [
            l_out,
            a * gain + (to.mean_a - from.mean_a * gain) * cast,
            b * gain + (to.mean_b - from.mean_b * gain) * cast,
        ];
        (lab, gain)
    }

    /// The move as a cube over sRGB-encoded `0..=1`, the domain of the
    /// imported-LUT pack the develop applies it from.
    pub fn bake(&self, size: usize, title: Option<String>) -> Lut3D {
        let mut lut = bake_lut_from_chain_encoded(
            |img: &mut LinearImage| {
                img.pixels.par_iter_mut().for_each(|px| *px = self.map(*px));
            },
            size,
            [0.0; 3],
            [1.0; 3],
            LutEncoding::Srgb,
        );
        lut.title = title;
        lut
    }

    /// One-line diagnostic of both sides.
    pub fn summary(&self) -> String {
        format!(
            "source {} | reference {} | shared {:?} ({:.2} of source, {:.2} of reference)",
            self.source.summary(),
            self.reference.summary(),
            self.shared_labels,
            self.source_share,
            self.reference_share
        )
    }
}

struct SharedRegions {
    source_weights: Vec<f32>,
    reference_weights: Vec<f32>,
    labels: Vec<u8>,
    source_share: f32,
    reference_share: f32,
}

fn shared_regions(
    source: &MatchImage,
    reference: &MatchImage,
) -> Result<SharedRegions, MatchRefusal> {
    if source.pixels.is_empty() || reference.pixels.is_empty() {
        return Err(MatchRefusal::Empty);
    }
    let (Some(source_labels), Some(reference_labels)) = (source.labels, reference.labels) else {
        return Ok(SharedRegions {
            source_weights: vec![1.0; source.pixels.len()],
            reference_weights: vec![1.0; reference.pixels.len()],
            labels: Vec::new(),
            source_share: 1.0,
            reference_share: 1.0,
        });
    };
    if source_labels.len() != source.pixels.len()
        || reference_labels.len() != reference.pixels.len()
    {
        return Err(MatchRefusal::Empty);
    }
    let source_shares = label_shares(source_labels);
    let reference_shares = label_shares(reference_labels);
    let labels: Vec<u8> = (0..=u8::MAX)
        .filter(|&label| {
            source_shares[label as usize] >= MIN_REGION_SHARE
                && reference_shares[label as usize] >= MIN_REGION_SHARE
        })
        .collect();
    let source_share: f32 = labels.iter().map(|&l| source_shares[l as usize]).sum();
    let reference_share: f32 = labels.iter().map(|&l| reference_shares[l as usize]).sum();
    if source_share < MIN_SHARED_SOURCE || reference_share < MIN_SHARED_REFERENCE {
        return Err(MatchRefusal::LittleSharedContent {
            source_share,
            reference_share,
        });
    }
    let mut source_scale = [0.0f32; 256];
    let mut reference_scale = [0.0f32; 256];
    for &label in &labels {
        source_scale[label as usize] = 1.0;
        reference_scale[label as usize] =
            source_shares[label as usize] / reference_shares[label as usize];
    }
    Ok(SharedRegions {
        source_weights: source_labels
            .iter()
            .map(|&l| source_scale[l as usize])
            .collect(),
        reference_weights: reference_labels
            .iter()
            .map(|&l| reference_scale[l as usize])
            .collect(),
        labels,
        source_share,
        reference_share,
    })
}

fn label_shares(labels: &[u8]) -> [f32; 256] {
    let mut counts = [0usize; 256];
    for &label in labels {
        counts[label as usize] += 1;
    }
    let total = labels.len().max(1) as f32;
    counts.map(|count| count as f32 / total)
}

/// The signature of the weighted pixels plus their L quantiles; `None` when
/// no pixel carries weight.
fn weighted_signature(
    pixels: &[[f32; 3]],
    weights: &[f32],
) -> Option<(LookSignature, [f32; QUANTILES.len()])> {
    // [w, w*a, w*b, w*a^2, w*b^2] per band, in f64 like signature.rs.
    let mut sums = [[0.0f64; 5]; N_BANDS];
    let mut lumas: Vec<(f32, f32)> = Vec::with_capacity(pixels.len());
    let (mut cast_a, mut cast_b, mut chroma) = (0.0f64, 0.0f64, 0.0f64);
    for (px, &w) in pixels.iter().zip(weights) {
        if w <= 0.0 {
            continue;
        }
        let [l, a, b] = linear_srgb_to_oklab(px[0], px[1], px[2]);
        let (wf, af, bf) = (w as f64, a as f64, b as f64);
        let band = &mut sums[band_index(l)];
        band[0] += wf;
        band[1] += wf * af;
        band[2] += wf * bf;
        band[3] += wf * af * af;
        band[4] += wf * bf * bf;
        cast_a += wf * af;
        cast_b += wf * bf;
        chroma += wf * (af * af + bf * bf).sqrt();
        lumas.push((l, w));
    }
    let total: f64 = sums.iter().map(|band| band[0]).sum();
    if total <= 0.0 {
        return None;
    }
    let mut bands = [BandStats::default(); N_BANDS];
    let mut supported = [0usize; N_BANDS];
    for (i, band) in sums.iter().enumerate() {
        if band[0] / total < MIN_BAND_SHARE {
            continue;
        }
        let (ma, mb) = (band[1] / band[0], band[2] / band[0]);
        bands[i] = BandStats {
            mean_a: ma as f32,
            mean_b: mb as f32,
            std_a: (band[3] / band[0] - ma * ma).max(0.0).sqrt() as f32,
            std_b: (band[4] / band[0] - mb * mb).max(0.0).sqrt() as f32,
        };
        supported[i] = 1;
    }
    fill_empty_bands(&mut bands, &supported);

    lumas.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut quantiles = [0.0f32; QUANTILES.len()];
    let mut next = 0;
    let mut seen = 0.0f64;
    for &(l, w) in &lumas {
        seen += w as f64;
        while next < QUANTILES.len() && seen >= QUANTILES[next] as f64 * total {
            quantiles[next] = l;
            next += 1;
        }
    }
    let last = lumas.last().map_or(0.0, |&(l, _)| l);
    quantiles[next..].fill(last);
    let signature = LookSignature {
        bands,
        black: quantiles[0],
        mid: quantiles[2],
        white: quantiles[QUANTILES.len() - 1],
        mean_chroma: (chroma / total) as f32,
        cast_a: (cast_a / total) as f32,
        cast_b: (cast_b / total) as f32,
        sample_count: lumas.len(),
    };
    Some((signature, quantiles))
}

/// Monotone piecewise-cubic (PCHIP) map of OkLab L through the anchors,
/// extended linearly beyond the outer ones. Equal anchors give the identity.
#[derive(Clone, Debug)]
struct ToneMap {
    x: Vec<f32>,
    y: Vec<f32>,
    slope: Vec<f32>,
}

impl ToneMap {
    fn fit(from: &[f32; QUANTILES.len()], to: &[f32; QUANTILES.len()]) -> Self {
        let mut x: Vec<f32> = Vec::with_capacity(from.len());
        let mut target: Vec<f32> = Vec::with_capacity(from.len());
        for (&f, &t) in from.iter().zip(to) {
            if x.last().is_none_or(|&prev| f - prev >= 1e-3) {
                x.push(f);
                target.push(t);
            }
        }
        if x.len() < 2 {
            return Self {
                x: vec![0.0, 1.0],
                y: vec![0.0, 1.0],
                slope: vec![1.0, 1.0],
            };
        }
        // Held at the median, the other anchors move outward within the
        // slope bounds.
        let mid = x.len() / 2;
        let mut y = target.clone();
        for i in mid + 1..x.len() {
            let dx = x[i] - x[i - 1];
            y[i] = y[i - 1] + (target[i] - y[i - 1]).clamp(TONE_SLOPE.0 * dx, TONE_SLOPE.1 * dx);
        }
        for i in (0..mid).rev() {
            let dx = x[i + 1] - x[i];
            y[i] = y[i + 1] - (y[i + 1] - target[i]).clamp(TONE_SLOPE.0 * dx, TONE_SLOPE.1 * dx);
        }
        let secant: Vec<f32> = (0..x.len() - 1)
            .map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i]))
            .collect();
        let mut slope = vec![0.0; x.len()];
        slope[0] = secant[0];
        slope[x.len() - 1] = secant[secant.len() - 1];
        for i in 1..x.len() - 1 {
            // Fritsch-Butland weighted harmonic mean: monotone, and 1 on a
            // straight line.
            let (h0, h1) = (x[i] - x[i - 1], x[i + 1] - x[i]);
            let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
            slope[i] = (w0 + w1) / (w0 / secant[i - 1] + w1 / secant[i]);
        }
        Self { x, y, slope }
    }

    fn eval(&self, l: f32) -> f32 {
        let n = self.x.len();
        if l <= self.x[0] {
            return self.y[0] + (l - self.x[0]) * self.slope[0];
        }
        if l >= self.x[n - 1] {
            return self.y[n - 1] + (l - self.x[n - 1]) * self.slope[n - 1];
        }
        let i = self
            .x
            .partition_point(|&x| x <= l)
            .saturating_sub(1)
            .min(n - 2);
        let h = self.x[i + 1] - self.x[i];
        let t = (l - self.x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.y[i]
            + (t3 - 2.0 * t2 + t) * h * self.slope[i]
            + (-2.0 * t3 + 3.0 * t2) * self.y[i + 1]
            + (t3 - t2) * h * self.slope[i + 1]
    }
}

/// Per luma band and hue sector `[w, w cos h, w sin h, w C]` of the chromatic
/// pixels, as shares of the total weight.
type HueCells = [[[f64; 4]; N_HUES]; N_BANDS];

/// Per luma band and hue sector, the hue turn (radians) and the log chroma
/// gain, already scaled by the cell's support.
#[derive(Clone, Debug, Default)]
struct HueCorrection {
    turn: [[f32; N_HUES]; N_BANDS],
    log_gain: [[f32; N_HUES]; N_BANDS],
}

impl HueCorrection {
    fn fit(from: &HueCells, to: &HueCells) -> Self {
        let mut out = Self::default();
        for i in 0..N_BANDS {
            for k in 0..N_HUES {
                let (f, t) = (from[i][k], to[i][k]);
                let support = smoothstep(CELL_SHARE.0, CELL_SHARE.1, f[0].min(t[0]) as f32);
                if support <= 0.0 {
                    continue;
                }
                let turn = (t[2].atan2(t[1]) - f[2].atan2(f[1])) as f32;
                let turn = (turn + 0.5 * TAU).rem_euclid(TAU) - 0.5 * TAU;
                // A muted hue falls under the chroma threshold, so a vivid
                // accent can make a cell's mean chroma rise while its share
                // drops. The gain holds only where both move the same way,
                // and by the lesser of the two.
                let chroma = ((t[3] / t[0]) / (f[3] / f[0])).ln() as f32;
                let share = (t[0] / f[0]).ln() as f32;
                let log_gain = if chroma * share > 0.0 {
                    chroma.signum() * chroma.abs().min(share.abs())
                } else {
                    0.0
                };
                out.turn[i][k] = turn.clamp(-MAX_TURN, MAX_TURN) * support;
                out.log_gain[i][k] =
                    log_gain.clamp(CHROMA_GAIN.0.ln(), CHROMA_GAIN.1.ln()) * support;
            }
            let row = &mut out.turn[i];
            let steepest = (0..N_HUES)
                .map(|k| (row[(k + 1) % N_HUES] - row[k]).abs())
                .fold(0.0, f32::max);
            if steepest > MAX_TURN_STEP {
                row.iter_mut().for_each(|t| *t *= MAX_TURN_STEP / steepest);
            }
        }
        out
    }

    /// `(a, b)` turned and scaled by the cells around `(l, hue)`, phased in
    /// over the chroma at which the hue becomes meaningful and by `share`.
    /// With the band's gain the saturation stays within `CHROMA_GAIN`.
    fn apply(&self, l: f32, a: f32, b: f32, band_gain: f32, share: f32) -> [f32; 2] {
        let phase = smoothstep(HUE_CHROMA.0, HUE_CHROMA.1, (a * a + b * b).sqrt()) * share;
        if phase <= 0.0 {
            return [a, b];
        }
        let (mut turn, mut log_gain) = (0.0, 0.0);
        for (i, k, w) in cell_corners(l, b.atan2(a)) {
            turn += w * self.turn[i][k];
            log_gain += w * self.log_gain[i][k];
        }
        let (sin, cos) = (turn * phase).sin_cos();
        let gain = (log_gain * phase)
            .clamp(
                CHROMA_GAIN.0.ln() - band_gain.ln(),
                CHROMA_GAIN.1.ln() - band_gain.ln(),
            )
            .exp();
        [gain * (a * cos - b * sin), gain * (a * sin + b * cos)]
    }
}

/// Share of the hue correction a source colour takes: `SKIN_LIMIT` at skin
/// hue, phased in over the chroma at which the hue is meaningful. Keyed on the
/// source, since the band's cast can carry skin out of the skin sectors.
fn skin_limit(a: f32, b: f32) -> f32 {
    let gap = ((b.atan2(a) - SKIN_HUE + 0.5 * TAU).rem_euclid(TAU) - 0.5 * TAU).abs();
    let skin = (1.0 - smoothstep(SKIN_RANGE.0, SKIN_RANGE.1, gap))
        * smoothstep(HUE_CHROMA.0, HUE_CHROMA.1, (a * a + b * b).sqrt());
    1.0 - (1.0 - SKIN_LIMIT) * skin
}

fn weighted_labs<'a>(
    pixels: &'a [[f32; 3]],
    weights: &'a [f32],
) -> impl Iterator<Item = ([f32; 3], f32)> + 'a {
    pixels
        .iter()
        .zip(weights)
        .filter(|&(_, &w)| w > 0.0)
        .map(|(px, &w)| (linear_srgb_to_oklab(px[0], px[1], px[2]), w))
}

fn hue_cells(labs: impl Iterator<Item = ([f32; 3], f32)>) -> HueCells {
    let mut cells = [[[0.0f64; 4]; N_HUES]; N_BANDS];
    let mut total = 0.0f64;
    for ([l, a, b], w) in labs {
        total += w as f64;
        let chroma = (a * a + b * b).sqrt();
        let w = (w * smoothstep(HUE_CHROMA.0, HUE_CHROMA.1, chroma)) as f64;
        if w <= 0.0 {
            continue;
        }
        let (cos, sin) = ((a / chroma) as f64, (b / chroma) as f64);
        for (i, k, t) in cell_corners(l, b.atan2(a)) {
            let wt = w * t as f64;
            let cell = &mut cells[i][k];
            cell[0] += wt;
            cell[1] += wt * cos;
            cell[2] += wt * sin;
            cell[3] += wt * chroma as f64;
        }
    }
    if total > 0.0 {
        cells
            .iter_mut()
            .flatten()
            .flatten()
            .for_each(|v| *v /= total);
    }
    cells
}

/// The four cells around `(l, hue)` with their bilinear weights: luma between
/// band centres as `band_at`, clamped at the ends; hue between sector centres,
/// wrapping around.
fn cell_corners(l: f32, hue: f32) -> [(usize, usize, f32); 4] {
    let x = (l.clamp(0.0, 1.0) * N_BANDS as f32 - 0.5).clamp(0.0, (N_BANDS - 1) as f32);
    let i0 = x.floor() as usize;
    let i1 = (i0 + 1).min(N_BANDS - 1);
    let tx = x - i0 as f32;
    let y = hue.rem_euclid(TAU) / TAU * N_HUES as f32;
    let k0 = y.floor() as usize % N_HUES;
    let k1 = (k0 + 1) % N_HUES;
    let ty = y - y.floor();
    [
        (i0, k0, (1.0 - tx) * (1.0 - ty)),
        (i0, k1, (1.0 - tx) * ty),
        (i1, k0, tx * (1.0 - ty)),
        (i1, k1, tx * ty),
    ]
}

fn spread(band: BandStats) -> f32 {
    (band.std_a * band.std_a + band.std_b * band.std_b).sqrt()
}

/// OkLab to display-linear sRGB with the chroma inside the gamut at the
/// colour's L and hue: a clip per channel would turn the hue, and a cut at the
/// edge would flatten a gradient into a disc with a rim. Chroma past the
/// pixel's own and past `GAMUT_KNEE` of the edge rolls off toward the edge.
fn in_gamut(l: f32, a: f32, b: f32, own_chroma: f32) -> [f32; 3] {
    let fits = |rgb: &[f32; 3]| rgb.iter().all(|&c| (-1e-4..=1.0 + 1e-4).contains(&c));
    let chroma = (a * a + b * b).sqrt();
    if chroma < 1e-6 {
        return oklab_to_linear_srgb(l, a, b).map(|c| c.clamp(0.0, 1.0));
    }
    // sRGB's OkLab chroma stays under 0.4.
    let (mut edge, mut out) = (0.0f32, 0.4f32);
    for _ in 0..16 {
        let c = 0.5 * (edge + out);
        if fits(&oklab_to_linear_srgb(l, a * c / chroma, b * c / chroma)) {
            edge = c;
        } else {
            out = c;
        }
    }
    let knee = if own_chroma <= edge {
        own_chroma.max(GAMUT_KNEE * edge)
    } else {
        GAMUT_KNEE * edge
    };
    let c = if chroma <= knee {
        chroma
    } else {
        let room = (edge - knee).max(1e-6);
        knee + room * ((chroma - knee) / room).tanh()
    };
    oklab_to_linear_srgb(l, a * c / chroma, b * c / chroma).map(|c| c.clamp(0.0, 1.0))
}
