// File - noise_reduction.rs - Luminance + Color noise reduction on the scene-linear Rec.2020 f32 buffer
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
// Algorithm: one multiscale shrinkage for both noises. The linear RGB frame is
// split into detail levels by an edge-avoiding a-trous transform (B3 taps at
// steps 1, 2, 4, ...). At every level and pixel the RGB detail splits into its
// working-space luma, the same on every channel, and what is left of each
// channel, the colour detail; each is read against the sensor noise expected
// at the local colour (the camera's Poisson-Gauss profile,
// `crate::noise_model`, carried onto the buffer, through what the sensor
// denoise left of it, and onto the preview scale),
// shrunk against its own threshold, and the shrunk details are taken off the
// frame. The split adds up, so no channel is scaled by a noisy ratio, and the
// details are odd in the noise, so the mean of a flat area is kept. Luminance
// works on the fine levels, colour on all of them: its blotches span tens of
// pixels. The levels from step 8 on run on a grid of every fourth pixel and
// row, reduced from the frame (`QUARTER_FROM`), and their cut returns to the
// frame bilinearly: a region reads that grid from its canvas, so it needs
// only the fine levels' halo.
// Original RedLnx implementation, AGPL-3.0. The a-trous wavelet shrinkage
// against a profiled noise level is the approach of darktable's profiled
// denoise (GPL-3.0+, https://github.com/darktable-org/darktable), whose noise
// profiles are bundled; no darktable code is copied. The sensor noise of the
// measured bodies comes from PhotonsToPhotos.net by Bill Claff
// (https://www.photonstophotos.net), used with his permission: thanks to him
// for measuring and publishing it.
//
// X-Trans needs no guard here: the operator only takes detail off the frame,
// so it softens the demosaic's maze pattern and never amplifies it.
//
// PERF: this CPU arm is the fallback; the product path is the GPU port
// (gpu::spatial::ops::nr), which runs the same passes from the same `Plan`.

use rayon::prelude::*;
use redlnx_common::{ColorNoiseReduction, NoiseReduction};

use super::DetailScale;
use crate::pipeline::LinearImage;

/// Color Amount over which a light of its own (a star, a specular) gives up its
/// colour to the neighbourhood's, all of it at 100. The auto seed tops out at
/// the start of this run, so the upper run of the slider buys the cleanup of
/// small coloured points the lower run keeps.
const LIGHT_COLOUR_FADE: (f32, f32) = (0.4, 1.0);

/// [`apply_scaled`] at native resolution (`scale = 1.0`).
pub fn apply(image: &mut LinearImage, luma: &NoiseReduction, chroma: &ColorNoiseReduction) {
    apply_scaled(image, luma, chroma, DetailScale::NATIVE);
}

/// Resolution-aware Luminance + Color noise reduction against the fallback
/// sensor noise (no camera, ISO 400). Identity when both amounts are <= 0.
///
/// `scale` is the pipe scale (see [`DetailScale`]): the levels a slider reaches
/// are native-pixel extents and the noise is the native noise averaged by the
/// downscale, so a preview is the full-size render scaled down.
pub fn apply_scaled(
    image: &mut LinearImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
) {
    apply_scaled_with_noise(image, luma, chroma, scale, SensorNoise::fallback());
}

fn apply_scaled_with_noise(
    image: &mut LinearImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    noise: SensorNoise,
) {
    let Some(plan) = plan(luma, chroma, scale) else {
        return;
    };
    let noise = plan.pixel_noise(noise);
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }
    // The quarter grid reads the frame before any level is taken off it.
    let quarter = quarter_cut(&image.pixels, w, h, &plan, &noise);
    let mut fine = image.pixels.clone();
    let mut across = vec![[0.0_f32; 3]; w * h];
    let mut coarse = vec![[0.0_f32; 3]; w * h];
    let mut local = image.pixels.clone();
    for &step in &plan.local_colour_steps {
        let blur = Level::blur(step);
        smooth_pass(&local, &local, &mut across, w, h, true, &blur, &noise);
        smooth_pass(&across, &across, &mut local, w, h, false, &blur, &noise);
    }
    for level in plan.fine_levels() {
        smooth_pass(&fine, &local, &mut across, w, h, true, level, &noise);
        smooth_pass(&across, &local, &mut coarse, w, h, false, level, &noise);
        shrink_pass(
            &mut image.pixels,
            (&fine, &coarse, &local),
            w,
            h,
            level,
            &plan,
            &noise,
        );
        std::mem::swap(&mut fine, &mut coarse);
    }
    if let Some(cut) = quarter {
        add_quarter(&mut image.pixels, w, &cut);
    }
}

/// The cut of the quarter levels on their grid, accumulated negative.
struct QuarterCut {
    pixels: Vec<[f32; 3]>,
    width: usize,
    height: usize,
}

/// The quarter levels of `plan` on the `w`×`h` frame `pixels`: the frame
/// reduced onto the grid ([`reduce`]), which is also their local colour, the
/// last fine level's smoothing there, then each level's smoothing and
/// shrinkage, as on the frame. `None` = no quarter level.
/// Mirrored in `gpu::spatial::ops::nr` (`Passes::quarter`).
fn quarter_cut(
    pixels: &[[f32; 3]],
    w: usize,
    h: usize,
    plan: &Plan,
    noise: &SensorNoise,
) -> Option<QuarterCut> {
    let seed = plan.quarter_seed()?;
    let (gw, gh) = quarter_dims(w as u32, h as u32);
    let (gw, gh) = (gw as usize, gh as usize);
    let local = reduce(pixels, w, h, gw, gh);
    let mut fine = vec![[0.0_f32; 3]; gw * gh];
    let mut across = vec![[0.0_f32; 3]; gw * gh];
    let mut coarse = vec![[0.0_f32; 3]; gw * gh];
    let mut cut = vec![[0.0_f32; 3]; gw * gh];
    smooth_pass(&local, &local, &mut across, gw, gh, true, &seed, noise);
    smooth_pass(&across, &local, &mut fine, gw, gh, false, &seed, noise);
    for level in plan.quarter_levels() {
        let level = level.on_quarter();
        smooth_pass(&fine, &local, &mut across, gw, gh, true, &level, noise);
        smooth_pass(&across, &local, &mut coarse, gw, gh, false, &level, noise);
        shrink_pass(
            &mut cut,
            (&fine, &coarse, &local),
            gw,
            gh,
            &level,
            plan,
            noise,
        );
        std::mem::swap(&mut fine, &mut coarse);
    }
    Some(QuarterCut {
        pixels: cut,
        width: gw,
        height: gh,
    })
}

/// The `w`×`h` frame on the `gw`×`gh` quarter grid: [`REDUCE_TAPS`] across
/// and down around every [`QUARTER`]-th pixel and row, edges clamped.
/// Mirrored in `shaders/nr_planes.wgsl` (`nr_reduce`).
fn reduce(pixels: &[[f32; 3]], w: usize, h: usize, gw: usize, gh: usize) -> Vec<[f32; 3]> {
    let (grid, radius) = (QUARTER as isize, REDUCE_RADIUS as isize);
    let mut out = vec![[0.0_f32; 3]; gw * gh];
    out.par_chunks_mut(gw).enumerate().for_each(|(i, row)| {
        for (j, px) in row.iter_mut().enumerate() {
            let mut sum = [0.0_f32; 3];
            for (b, weight_y) in REDUCE_TAPS.iter().enumerate() {
                let y = (grid * i as isize + b as isize - radius).clamp(0, h as isize - 1) as usize;
                let mut line = [0.0_f32; 3];
                for (a, weight_x) in REDUCE_TAPS.iter().enumerate() {
                    let x =
                        (grid * j as isize + a as isize - radius).clamp(0, w as isize - 1) as usize;
                    for c in 0..3 {
                        line[c] += weight_x * pixels[y * w + x][c];
                    }
                }
                for c in 0..3 {
                    sum[c] += weight_y * line[c];
                }
            }
            *px = sum;
        }
    });
    out
}

/// Add the quarter grid's cut to the frame: bilinear between the samples
/// around each pixel, a sample on every [`QUARTER`]-th pixel and row.
/// Mirrored in `shaders/nr_planes.wgsl` (`nr_add_quarter`).
fn add_quarter(pixels: &mut [[f32; 3]], w: usize, cut: &QuarterCut) {
    let grid = QUARTER as usize;
    let taps = |at: usize, len: usize| {
        let first = (at / grid).min(len - 1);
        (
            first,
            (first + 1).min(len - 1),
            (at % grid) as f32 / grid as f32,
        )
    };
    let sample = |i: usize, j: usize| cut.pixels[i * cut.width + j];
    pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let (i0, i1, ty) = taps(y, cut.height);
        for (x, px) in row.iter_mut().enumerate() {
            let (j0, j1, tx) = taps(x, cut.width);
            // The grid holds the cut negative.
            let taken = [0, 1, 2].map(|c| {
                let top = sample(i0, j0)[c] * (1.0 - tx) + sample(i0, j1)[c] * tx;
                let bottom = sample(i1, j0)[c] * (1.0 - tx) + sample(i1, j1)[c] * tx;
                -(top * (1.0 - ty) + bottom * ty)
            });
            let share = cut_share(*px, taken);
            for c in 0..3 {
                px[c] -= share * taken[c];
            }
        }
    });
}

/// The sensor noise of the working buffer. Every raw channel carries the
/// camera's Poisson-Gauss variance `a + b·s` on its own signal `s`
/// (`crate::noise_model`: the profile is the green photosite's, and the red
/// and blue ones share its gain and read noise); the white-balance
/// multipliers, the camera matrix and the scene gain, one linear map onto the
/// buffer, amplify and mix those variances into each working channel's and
/// into the luma's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorNoise {
    pub(crate) a: f32,
    pub(crate) b: f32,
    /// Working colour -> raw signal of each camera channel, by row.
    pub(crate) to_sensor: [[f32; 3]; 3],
    /// Weight of each camera channel's variance in the variance of the red,
    /// green and blue working channel and of the working luma, by row: the
    /// squared entries of the map onto the buffer.
    pub(crate) variance_gain: [[f32; 3]; 4],
}

/// What carries the sensor's noise onto the working buffer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SensorToBuffer {
    /// The camera matrix and the scene gain that carry the raw camera
    /// channels, white-balance multipliers included, onto the buffer
    /// (`operators::demosaic::colour_matrix_terms`).
    pub matrix: [[f32; 3]; 3],
    pub gain: f32,
    /// Stops the sensor's analog gain sits under the EXIF ISO, lifted back by
    /// `gain` (`operators::demosaic::analog_headroom_ev`).
    pub headroom_ev: f32,
    /// Share of the sensor's noise sigma the sensor denoise left in the frame.
    pub residual: f32,
}

/// Share of the sensor's noise sigma TreeNet's camera RGB leaves at full
/// strength. Measured on reference renders of high-ISO X-Trans frames: on flat
/// areas TreeNet keeps 0.04-0.07 of the noise at 1-2 px, 0.10-0.17 at 2-8 px
/// and up to 0.3 past that; read against the full noise, Color 100 and the
/// Auto luminance took skin and hair texture for noise.
const SENSOR_DENOISE_RESIDUAL: f32 = 0.25;

impl SensorToBuffer {
    /// The frame's terms, with no sensor denoise in it.
    pub fn of_frame(frame: &redlnx_core::RawLinearFrame) -> Self {
        use crate::operators::demosaic;
        let (matrix, gain) = demosaic::colour_matrix_terms(frame);
        Self {
            matrix,
            gain,
            headroom_ev: demosaic::analog_headroom_ev(frame),
            residual: 1.0,
        }
    }

    /// The terms once TreeNet's camera RGB went into the frame at `strength`:
    /// its residual mixed with the original noise, linearly in sigma.
    pub(crate) fn after_sensor_denoise(self, strength: f32) -> Self {
        let strength = strength.clamp(0.0, 1.0);
        Self {
            residual: 1.0 - strength * (1.0 - SENSOR_DENOISE_RESIDUAL),
            ..self
        }
    }
}

/// ISO assumed for a frame that carries none (rendered sources, local masks).
const FALLBACK_ISO: u32 = 400;
/// Gain of the red, green and blue channel over the profile's for a frame with
/// no camera matrix: the noise measured on X-Trans and Bayer frames, whose
/// variance is 1.7 and 2.5 times the green photosite's in red and blue.
const FALLBACK_CHANNEL_GAIN: [f32; 3] = [1.3, 1.0, 1.58];

impl SensorNoise {
    pub fn for_frame(
        make: Option<&str>,
        model: Option<&str>,
        iso: Option<u32>,
        sensor_to_buffer: Option<SensorToBuffer>,
    ) -> Self {
        use crate::operators::geometry::transform::invert3;
        let iso = iso.unwrap_or(FALLBACK_ISO);
        let headroom = sensor_to_buffer.map_or(0.0, |terms| terms.headroom_ev);
        let coeffs = crate::noise_model::resolve_coeffs(
            crate::noise_profiles_db::bundled_profiles(),
            make,
            model,
            (iso as f32 / headroom.exp2()).round().max(1.0) as u32,
        );
        let residual = sensor_to_buffer.map_or(1.0, |terms| terms.residual);
        let diagonal = |d: [f32; 3]| [[d[0], 0.0, 0.0], [0.0, d[1], 0.0], [0.0, 0.0, d[2]]];
        let (to_buffer, to_sensor) = sensor_to_buffer
            .map(|terms| terms.matrix.map(|row| row.map(|v| v * terms.gain)))
            .and_then(|m| Some((m, invert3(&m)?)))
            .filter(|(m, inv)| m.iter().chain(inv).flatten().all(|v| v.is_finite()))
            .unwrap_or((
                diagonal(FALLBACK_CHANNEL_GAIN),
                diagonal(FALLBACK_CHANNEL_GAIN.map(|g| 1.0 / g)),
            ));
        let luma: [f32; 3] =
            std::array::from_fn(|c| (0..3).map(|r| LUMA_WEIGHTS[r] * to_buffer[r][c]).sum());
        let square = |row: [f32; 3]| row.map(|v| v * v);
        Self {
            a: coeffs.a.max(0.0) * residual * residual,
            b: coeffs.b.max(0.0) * residual * residual,
            to_sensor,
            variance_gain: [
                square(to_buffer[0]),
                square(to_buffer[1]),
                square(to_buffer[2]),
                square(luma),
            ],
        }
    }

    pub fn fallback() -> Self {
        Self::for_frame(None, None, None, None)
    }

    /// The rows of `to_sensor` and `variance_gain`, padded to four floats,
    /// as `shaders/nr_planes.wgsl` reads them.
    pub(crate) fn rows(&self) -> [[f32; 4]; 7] {
        let mut rows = [[0.0; 4]; 7];
        for (row, terms) in rows
            .iter_mut()
            .zip(self.to_sensor.iter().chain(&self.variance_gain))
        {
            row[..3].copy_from_slice(terms);
        }
        rows
    }
}

/// ISO-aware variant: amounts seeded as in `seed_from_iso`, shrinkage read
/// against the frame's noise (camera, ISO, camera matrix and scene gain).
#[allow(clippy::too_many_arguments)] // the image, the NR sliders and the frame's camera, ISO and matrix
pub fn apply_scaled_iso(
    image: &mut LinearImage,
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
    make: Option<&str>,
    model: Option<&str>,
    iso: Option<u32>,
    sensor_to_buffer: Option<SensorToBuffer>,
) {
    let (luma, chroma) = seed_from_iso(luma, chroma, make, model, iso);
    let noise = SensorNoise::for_frame(make, model, iso, sensor_to_buffer);
    apply_scaled_with_noise(image, &luma, &chroma, scale, noise);
}

/// Effective NR amounts for a frame: with `luma.auto_iso` and an `iso`, the
/// zero sliders are seeded from the Poisson-Gauss model
/// (`crate::noise_model::iso_seed`; the chroma seed spans 25..40), a non-zero
/// slider wins over its seed. The seed reads the EXIF ISO, not the sensor's
/// (`SensorToBuffer::headroom_ev`): a DR or HTP frame's noise at its lower
/// gain, lifted back by the same stops, is the EXIF ISO's at mid-grey (X-H2
/// and X-S10 at DR400: within 1%). The bundled darktable noiseprofiles
/// (`crate::noise_profiles_db::bundled_profiles`) are used for the frame's
/// `make`/`model`; the analytic model covers unmeasured bodies
/// (`resolve_coeffs`). The darktable data is GPL-3.0, compatible with
/// AGPL-3.0 (GPLv3/AGPLv3 §13), so the pack ships with attribution.
pub(crate) fn seed_from_iso(
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    make: Option<&str>,
    model: Option<&str>,
    iso: Option<u32>,
) -> (NoiseReduction, ColorNoiseReduction) {
    // Auto off (per-edit flag) or no ISO: sliders pass through unchanged.
    let Some(iso) = iso.filter(|_| luma.auto_iso) else {
        return (luma.clone(), chroma.clone());
    };
    let (luma_seed, chroma_seed) = crate::noise_model::iso_seed(
        Some(crate::noise_profiles_db::bundled_profiles()),
        make,
        model,
        iso,
    );
    let mut l = luma.clone();
    if l.luminance == 0 {
        l.luminance = luma_seed; // 0 = untouched ⇒ take the ISO seed
    }
    let mut c = chroma.clone();
    if c.amount == 0 {
        c.amount = chroma_seed;
    }
    (l, c)
}

/// Share of its own colour a light of its own keeps: all of it up to Color
/// Amount 40, none at 100 (see [`LIGHT_COLOUR_FADE`]).
fn light_colour(amount: f32) -> f32 {
    let (start, end) = LIGHT_COLOUR_FADE;
    let t = ((amount - start) / (end - start)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// Most a-trous levels a plan runs: steps 1..128 px.
const MAX_LEVELS: usize = 8;

/// The levels from this index on, steps of 8 px and wider, run on a grid of
/// every [`QUARTER`]-th pixel and row. Their input has passed B3 taps at steps
/// 1, 2 and 4, which leave under 0.3% of any frequency the grid folds over,
/// and their taps fall on the grid, where a level costs a sixteenth of its
/// memory and work on the frame.
pub(crate) const QUARTER_FROM: usize = 3;
/// Spacing, in buffer pixels, of the grid the coarse levels run on.
pub(crate) const QUARTER: u32 = 4;
/// The taps that reduce the frame onto the grid, per axis: B3 at step 1
/// through B3 at step 2, the plain local colour of a native frame.
const REDUCE_TAPS: [f32; 13] = [
    1.0 / 256.0,
    4.0 / 256.0,
    10.0 / 256.0,
    20.0 / 256.0,
    31.0 / 256.0,
    40.0 / 256.0,
    44.0 / 256.0,
    40.0 / 256.0,
    31.0 / 256.0,
    20.0 / 256.0,
    10.0 / 256.0,
    4.0 / 256.0,
    1.0 / 256.0,
];
/// Half the width of [`REDUCE_TAPS`].
const REDUCE_RADIUS: u32 = 6;

/// The quarter grid of a `width`×`height` frame: a sample on every
/// [`QUARTER`]-th pixel and row from the first, the last pixel's included.
pub(crate) fn quarter_dims(width: u32, height: u32) -> (u32, u32) {
    (width.div_ceil(QUARTER), height.div_ceil(QUARTER))
}

/// Noise of the detail a level holds, as a share of the pixel noise the profile
/// gives, by level, for the luma and for the colour alike. Measured on flat
/// areas of X-Trans and Bayer frames (X-S10 ISO 3200 and 6400, EOS 6D ISO
/// 1600), at native size and at 2048 px: the levels agree across the two
/// within a third but the finest, where the demosaic has smoothed the native
/// frame and the downscale has not ([`FINEST_NOISE`]). White noise would halve
/// from the second level on; the demosaic leaves more of it in the coarse ones.
const DETAIL_NOISE: [f32; MAX_LEVELS] = [0.70, 0.25, 0.14, 0.075, 0.04, 0.02, 0.01, 0.005];
/// The finest level's share at native size and from half size down.
const FINEST_NOISE: (f32, f32) = (0.70, 1.05);

/// Native-pixel scale up to which Luminance works in full at Smoothness 0, and
/// the factor Smoothness 100 widens it by; a level twice as coarse is untouched.
const LUMA_EXTENT: f32 = 4.0;
const LUMA_EXTENT_GROWTH: f32 = 4.0;
/// The same for Color: its blotches span tens of pixels at high ISO.
const CHROMA_EXTENT: f32 = 16.0;
const CHROMA_EXTENT_GROWTH: f32 = 4.0;

/// Luminance threshold in noise sigmas at Detail 0 and at Detail 100, and its
/// growth along the Luminance slider.
const LUMA_THRESHOLD: (f32, f32) = (3.0, 1.2);
const LUMA_THRESHOLD_AMOUNT: (f32, f32) = (0.6, 1.6);
/// Power of the Luminance slider's mix.
const LUMA_MIX_POWER: i32 = 2;
/// Colour threshold in noise sigmas at Detail 0 and at Detail 100, and its
/// growth along the Color slider.
const CHROMA_THRESHOLD: (f32, f32) = (4.5, 1.5);
const CHROMA_THRESHOLD_AMOUNT: (f32, f32) = (0.75, 1.75);
/// Exponent of the luminance shrinkage at Contrast 0 and at Contrast 100: from
/// near a soft threshold, which takes the threshold off every detail it keeps,
/// to near a hard one, which keeps what passes whole.
const CONTRAST_EXPONENT: (f32, f32) = (0.6, 4.0);
/// Power of the Color slider's mix: most of the colour noise is gone by 25.
const CHROMA_MIX_POWER: i32 = 12;

/// Colour difference, in sigmas of the level's noise, at which the a-trous
/// weight of a neighbour falls to 1/e, at Color Detail 0 and at 100.
const CHROMA_RANGE: (f32, f32) = (8.0, 3.0);
/// The same for the luma (a luminance edge).
const LUMA_RANGE: f32 = 10.0;
/// Share of the local intensity a neighbour may differ by before it is a
/// luminance edge: shading and texture of one colour exchange their colour.
const LUMA_RANGE_RELATIVE: f32 = 0.25;

const LUMA_WEIGHTS: [f32; 3] = [
    crate::color::LUMA_R,
    crate::color::LUMA_G,
    crate::color::LUMA_B,
];
/// Squared luminance detail, in units of the squared threshold, a lone pixel
/// needs against the 3x3 mean around it to count as structure.
const POINT_EXCESS: f32 = 2.5;
/// Squared luminance rise, in units of the squared colour threshold, at which a
/// pixel brighter than its surround is half a light of its own.
const OWN_LIGHT: f32 = 2.8;

/// Steps, in native pixels, of the two plain B3 levels that blur the frame into
/// the local colour the noise frame is read from. The noise frame comes from a
/// blur and not from the level's own planes, which hold a share of each pixel's
/// noise and would lean the weights and the luminance axis with it, so a flat
/// area would drift. A preview scales each step to the buffer and leaves out
/// one under half a pixel: the downscale has averaged that far already.
const LOCAL_COLOUR_STEPS: [f32; 2] = [1.0, 2.0];

/// Least input noise, as a share of the pixel noise, the edge-avoiding ranges
/// are sized for. Sized for the little noise a coarse level holds, the weights
/// turn all-or-nothing and a soft gradient comes out in flat patches.
const RANGE_NOISE_FLOOR: f32 = 0.3;

const B3_TAPS: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
const POOL_TAPS: [f32; 3] = [0.25, 0.5, 0.25];

/// One a-trous level of a [`Plan`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Level {
    /// Tap spacing, px of the buffer.
    pub step: u32,
    /// 1 / range² of the edge-avoiding weight in colour and in luma.
    pub inv_chroma_range: f32,
    pub inv_luma_range: f32,
    /// 1 / threshold² of the luminance and of the colour detail.
    pub inv_luma_threshold: f32,
    pub inv_chroma_threshold: f32,
    /// Share of the sub-threshold luminance and colour detail taken off.
    pub luma_mix: f32,
    pub chroma_mix: f32,
}

impl Level {
    /// A plain B3 blur at `step`: no edge avoided, nothing shrunk.
    pub(crate) fn blur(step: u32) -> Self {
        Self {
            step,
            inv_chroma_range: 0.0,
            inv_luma_range: 0.0,
            inv_luma_threshold: 0.0,
            inv_chroma_threshold: 0.0,
            luma_mix: 0.0,
            chroma_mix: 0.0,
        }
    }

    /// The level on the quarter grid: its taps on every [`QUARTER`]-th pixel.
    pub(crate) fn on_quarter(&self) -> Self {
        Self {
            step: self.step / QUARTER,
            ..*self
        }
    }
}

/// The resolved noise reduction, shared by the CPU and GPU arms.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan {
    /// Share of the native noise variance left by the downscale to this scale.
    pub variance_scale: f32,
    /// Exponent of the luminance shrinkage (Contrast).
    pub contrast: f32,
    /// Share of its own colour a light of its own keeps.
    pub keep_light: f32,
    /// Buffer steps of the plain blurs that make the local colour
    /// ([`LOCAL_COLOUR_STEPS`] at this scale); none = the frame itself.
    pub local_colour_steps: Vec<u32>,
    pub levels: Vec<Level>,
}

impl Plan {
    /// The sensor noise of a pixel at the plan's scale.
    pub(crate) fn pixel_noise(&self, noise: SensorNoise) -> SensorNoise {
        SensorNoise {
            a: (noise.a * self.variance_scale).max(1e-12),
            b: noise.b * self.variance_scale,
            ..noise
        }
    }

    /// The levels that run on the buffer itself, finest first.
    pub(crate) fn fine_levels(&self) -> &[Level] {
        &self.levels[..self.levels.len().min(QUARTER_FROM)]
    }

    /// The levels that run on the quarter grid, finest first; none when the
    /// sliders reach no level from [`QUARTER_FROM`] on.
    pub(crate) fn quarter_levels(&self) -> &[Level] {
        &self.levels[self.levels.len().min(QUARTER_FROM)..]
    }

    /// The smoothing that seeds the quarter grid: the last fine level's, on
    /// the grid. `None` = no quarter level.
    pub(crate) fn quarter_seed(&self) -> Option<Level> {
        (!self.quarter_levels().is_empty()).then(|| self.levels[QUARTER_FROM - 1].on_quarter())
    }

    /// Pixels of the frame a pixel's fine levels read, per axis: five taps per
    /// level and the 3x3 pool of the last one's shrinkage, each reading the
    /// local colour.
    pub(crate) fn fine_reach(&self) -> u32 {
        let local: u32 = self.local_colour_steps.iter().map(|step| 2 * step).sum();
        self.fine_levels().last().map_or(0, |level| {
            4 * level.step - 2 + pool_spacing(level.step) + local
        })
    }

    /// Pixels of the frame a pixel's quarter cut reads, per axis: five taps of
    /// the seed and of every quarter level and the last one's pool on the grid,
    /// the next grid sample the bilinear return reads, and the reduce taps.
    pub(crate) fn quarter_reach(&self) -> u32 {
        let (Some(seed), Some(last)) = (self.quarter_seed(), self.quarter_levels().last()) else {
            return 0;
        };
        let taps: u32 = self
            .quarter_levels()
            .iter()
            .map(|level| 2 * level.on_quarter().step)
            .sum();
        let samples = 2 * seed.step + taps + pool_spacing(last.on_quarter().step) + 1;
        QUARTER * samples + REDUCE_RADIUS
    }

    /// Pixels of the frame a pixel's result reads, per axis, on a buffer that
    /// is its own canvas.
    pub(crate) fn reach(&self) -> u32 {
        self.fine_reach().max(self.quarter_reach())
    }
}

/// Spacing of the 3x3 pool a level's shrinkage reads its detail energy from.
pub(crate) fn pool_spacing(step: u32) -> u32 {
    (step / 2).max(1)
}

fn lerp((from, to): (f32, f32), t: f32) -> f32 {
    from + (to - from) * t
}

/// Weight of a level of native-pixel scale `extent` for a part that works in
/// full up to `full`: 1 up to it, 0 from twice it, linear in octaves between.
/// Continuous in the preview scale, so no size rounds a level in or out.
fn level_weight(extent: f32, full: f32) -> f32 {
    (1.0 - (extent / full).log2()).clamp(0.0, 1.0)
}

/// Resolve the sliders and the preview scale. `None` = the identity fast path.
pub(crate) fn plan(
    luma: &NoiseReduction,
    chroma: &ColorNoiseReduction,
    scale: DetailScale,
) -> Option<Plan> {
    let unit = |value: i32| value.clamp(0, 100) as f32 / 100.0;
    let luma_amount = unit(luma.luminance);
    let chroma_amount = unit(chroma.amount);
    if luma_amount <= 0.0 && chroma_amount <= 0.0 {
        return None;
    }
    let luma_mix = 1.0 - (1.0 - luma_amount).powi(LUMA_MIX_POWER);
    let chroma_mix = 1.0 - (1.0 - chroma_amount).powi(CHROMA_MIX_POWER);
    let luma_threshold = lerp(LUMA_THRESHOLD, unit(luma.luminance_detail))
        * lerp(LUMA_THRESHOLD_AMOUNT, luma_amount);
    let chroma_threshold =
        lerp(CHROMA_THRESHOLD, unit(chroma.detail)) * lerp(CHROMA_THRESHOLD_AMOUNT, chroma_amount);
    let chroma_range = lerp(CHROMA_RANGE, unit(chroma.detail));
    let luma_extent = LUMA_EXTENT * LUMA_EXTENT_GROWTH.powf(unit(luma.smoothness));
    let chroma_extent = CHROMA_EXTENT * CHROMA_EXTENT_GROWTH.powf(unit(chroma.smoothness));

    // The downscale averages 1/factor² native pixels into one.
    let factor = scale.factor();
    let mut levels = Vec::with_capacity(MAX_LEVELS);
    let mut noise_by_level = DETAIL_NOISE;
    noise_by_level[0] = lerp(FINEST_NOISE, (2.0 * (1.0 - factor)).clamp(0.0, 1.0));
    for (index, &detail_noise) in noise_by_level.iter().enumerate() {
        let step = 1_u32 << index;
        let extent = step as f32 / factor;
        // Noise left in the level's input: the details from this level up.
        let input_noise = noise_by_level[index..]
            .iter()
            .map(|share| share * share)
            .sum::<f32>()
            .sqrt()
            .max(RANGE_NOISE_FLOOR);
        let inv_square = |value: f32| 1.0 / (value * value);
        levels.push(Level {
            step,
            inv_chroma_range: inv_square(chroma_range * input_noise),
            inv_luma_range: inv_square(LUMA_RANGE * input_noise),
            inv_luma_threshold: inv_square(luma_threshold * detail_noise),
            inv_chroma_threshold: inv_square(chroma_threshold * detail_noise),
            luma_mix: luma_mix * level_weight(extent, luma_extent),
            chroma_mix: chroma_mix * level_weight(extent, chroma_extent),
        });
    }
    while levels
        .last()
        .is_some_and(|level| level.luma_mix <= 0.0 && level.chroma_mix <= 0.0)
    {
        levels.pop();
    }
    if levels.is_empty() {
        return None;
    }
    Some(Plan {
        variance_scale: factor * factor,
        contrast: CONTRAST_EXPONENT.0
            * (CONTRAST_EXPONENT.1 / CONTRAST_EXPONENT.0).powf(unit(luma.luminance_contrast)),
        keep_light: light_colour(chroma_amount),
        local_colour_steps: LOCAL_COLOUR_STEPS
            .iter()
            .filter_map(|&native| scale.px_or_skip(native))
            .map(|step| step.round() as u32)
            .collect(),
        levels,
    })
}

#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The noise frame of a local colour: the reciprocal noise sigma of each
/// channel and of the luma. A detail splits into its luma, the same on every
/// channel, and what is left of each channel: the luma is the working space's,
/// so taking the colour part off leaves the luminance grain as it is whatever
/// the noise of each channel (a luma read along the local colour would take
/// the blue channel's noise under a tungsten light), and the split adds up, so
/// no channel is scaled by a noisy ratio.
/// Mirrored in `shaders/nr_planes.wgsl`.
struct NoiseFrame {
    inv_sigma: [f32; 3],
    inv_luma_sigma: f32,
    /// The local luma in noise sigmas.
    intensity: f32,
}

/// Most of the level's own colour at a pixel the local colour may read: the
/// blur carries a light into the dark around it, where the light's shot noise
/// would pass the rim and the surround for noise. Twice leaves a flat area to
/// the blurred colour alone, which does not follow the pixel's noise.
const LOCAL_COLOUR_BOUND: f32 = 2.0;

impl NoiseFrame {
    /// The frame at `local`, the blurred colour, bounded by `own`, the level's
    /// colour at the pixel: the raw channels' variance at that colour carried
    /// onto the buffer, each channel's alone and the luma's with the
    /// correlation the camera matrix puts between the channels.
    #[inline]
    fn at(local: [f32; 3], own: [f32; 3], noise: &SensorNoise) -> Self {
        let signal = [0, 1, 2].map(|c| local[c].min(LOCAL_COLOUR_BOUND * own[c]).max(0.0));
        let sensor = noise
            .to_sensor
            .map(|row| noise.a + noise.b * dot(row, signal).max(0.0));
        let variance: [f32; 3] = std::array::from_fn(|c| dot(noise.variance_gain[c], sensor));
        let inv_luma_sigma = 1.0 / dot(noise.variance_gain[3], sensor).sqrt();
        Self {
            inv_sigma: variance.map(|v| 1.0 / v.sqrt()),
            inv_luma_sigma,
            intensity: dot(LUMA_WEIGHTS, signal) * inv_luma_sigma,
        }
    }

    /// A colour difference as what is left of each channel past its luma, and
    /// the luma, each in its noise sigmas.
    #[inline]
    fn split(&self, delta: [f32; 3]) -> ([f32; 3], f32) {
        let luma = dot(LUMA_WEIGHTS, delta);
        (
            // In the channel's sigma, not that of channel minus luma: the two
            // differ by a near-constant factor per camera, which the measured
            // thresholds absorb, and the cut multiplies the same sigma back.
            [0, 1, 2].map(|c| (delta[c] - luma) * self.inv_sigma[c]),
            luma * self.inv_luma_sigma,
        )
    }
}

/// One separable pass of the edge-avoiding a-trous smoothing: B3 taps at the
/// level's step, the centre in full and each neighbour weighted by how close it
/// is to the taps' plain mean in colour and in luma, edges clamped. The mean,
/// not the centre tap, is the reference, so a lone outlier cannot turn every
/// neighbour away and pass through all the levels as a coloured speck.
/// Mirrored in `shaders/nr_planes.wgsl` (`nr_smooth`).
#[allow(clippy::too_many_arguments)] // source, local colour, target, the geometry and the level
fn smooth_pass(
    src: &[[f32; 3]],
    local: &[[f32; 3]],
    dst: &mut [[f32; 3]],
    w: usize,
    h: usize,
    horizontal: bool,
    level: &Level,
    noise: &SensorNoise,
) {
    let step = level.step as isize;
    dst.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let taps: [[f32; 3]; 5] = std::array::from_fn(|k| {
                let offset = (k as isize - 2) * step;
                if horizontal {
                    src[y * w + (x as isize + offset).clamp(0, w as isize - 1) as usize]
                } else {
                    src[(y as isize + offset).clamp(0, h as isize - 1) as usize * w + x]
                }
            });
            let mut mean = [0.0_f32; 3];
            for (tap, weight) in taps.iter().zip(B3_TAPS) {
                for c in 0..3 {
                    mean[c] += weight * tap[c];
                }
            }
            let frame = NoiseFrame::at(local[y * w + x], mean, noise);
            let relative = LUMA_RANGE_RELATIVE * frame.intensity;
            let inv_luma =
                level.inv_luma_range / (1.0 + level.inv_luma_range * relative * relative);
            // The centre counts in full: on a hard edge every neighbour is far
            // from the mean and the pixel stays itself.
            let mut sum = taps[2].map(|c| B3_TAPS[2] * c);
            let mut total = B3_TAPS[2];
            for k in [0, 1, 3, 4] {
                let (colour, luma) = frame.split([0, 1, 2].map(|c| taps[k][c] - mean[c]));
                let distance =
                    dot(colour, colour) * level.inv_chroma_range + luma * luma * inv_luma;
                let weight = B3_TAPS[k] * (-distance).exp();
                for c in 0..3 {
                    sum[c] += weight * taps[k][c];
                }
                total += weight;
            }
            *out = sum.map(|c| c / total);
        }
    });
}

/// Share of a detail kept: none up to the threshold (`ratio` = squared detail
/// over squared threshold), rising to all of it past it, the faster the higher
/// the exponent.
#[inline]
fn kept(ratio: f32, exponent: f32) -> f32 {
    if ratio > 1.0 {
        1.0 - ratio.powf(-exponent)
    } else {
        0.0
    }
}

type RgbPlane<'a> = &'a [[f32; 3]];

/// Shrink one level's detail (`fine - coarse`) off the frame, read in the noise
/// frame of the local colour. The energy of its luma and of its colour is
/// pooled over 3x3 pixels, so a texture is told from a noise peak; a lone
/// luminance detail still counts when it clears the threshold by
/// [`POINT_EXCESS`]. Mirrored in `shaders/nr_planes.wgsl` (`nr_shrink`).
fn shrink_pass(
    pixels: &mut [[f32; 3]],
    (fine, coarse, local): (RgbPlane<'_>, RgbPlane<'_>, RgbPlane<'_>),
    w: usize,
    h: usize,
    level: &Level,
    plan: &Plan,
    noise: &SensorNoise,
) {
    let spacing = pool_spacing(level.step) as isize;
    pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, px) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let at = |dx: isize, dy: isize| {
                (y as isize + dy * spacing).clamp(0, h as isize - 1) as usize * w
                    + (x as isize + dx * spacing).clamp(0, w as isize - 1) as usize
            };
            let frame = NoiseFrame::at(local[i], coarse[i], noise);
            let mut luma_energy = 0.0_f32;
            let mut colour_energy = 0.0_f32;
            for (dy, weight_y) in POOL_TAPS.iter().enumerate() {
                for (dx, weight_x) in POOL_TAPS.iter().enumerate() {
                    let q = at(dx as isize - 1, dy as isize - 1);
                    let (colour, luma) = frame.split([0, 1, 2].map(|c| fine[q][c] - coarse[q][c]));
                    luma_energy += weight_y * weight_x * luma * luma;
                    // Three channels hold two colour components.
                    colour_energy += weight_y * weight_x * 0.5 * dot(colour, colour);
                }
            }
            let (colour, luma) = frame.split([0, 1, 2].map(|c| fine[i][c] - coarse[i][c]));
            let luma_ratio = luma_energy.max(luma * luma / POINT_EXCESS) * level.inv_luma_threshold;
            let chroma_ratio = colour_energy * level.inv_chroma_threshold;
            let rise = luma.max(0.0);
            let rise = rise * rise * level.inv_chroma_threshold;
            let own_light = plan.keep_light * rise * rise / (rise * rise + OWN_LIGHT * OWN_LIGHT);
            let luma_cut = level.luma_mix * (1.0 - kept(luma_ratio, plan.contrast));
            let chroma_cut = level.chroma_mix * (1.0 - kept(chroma_ratio, 1.0).max(own_light));
            let cut = [0, 1, 2].map(|c| {
                luma_cut * luma / frame.inv_luma_sigma + chroma_cut * colour[c] / frame.inv_sigma[c]
            });
            let share = cut_share(*px, cut);
            for c in 0..3 {
                px[c] -= share * cut[c];
            }
        }
    });
}

/// The share of `cut` a pixel takes so that no channel at or above zero ends
/// below it. Under a saturated light the darker channels hold less than the
/// colour detail read around them; taking all of it drives them negative, and
/// the clip prints black specks and the quarter grid's blocks. One share for
/// the three channels keeps the direction of the cut. Mirrored in
/// `shaders/nr_planes.wgsl` (`cut_share`).
#[inline]
fn cut_share(px: [f32; 3], cut: [f32; 3]) -> f32 {
    (0..3).fold(1.0_f32, |share, c| {
        if cut[c] > px[c] && px[c] >= 0.0 {
            share.min(px[c] / cut[c])
        } else {
            share
        }
    })
}

/// Smoothed luma below which a smoothed chroma stays absolute, and the bound of
/// the luma ratio that carries it to a pixel.
const CHROMA_LUMA_FLOOR: f32 = 1e-6;
const CHROMA_LUMA_RATIO_MAX: f32 = 1.0;

/// The factor that carries a smoothed chroma to a pixel's own luma, so the pixel
/// takes the neighbourhood's chromaticity rather than its absolute chroma. Added
/// at the pixel's luma, an absolute chroma larger than that luma (a saturated
/// light) drives a channel negative on the darker pixels of the neighbourhood.
/// Only scaled down: on a noisy flat a pixel brighter than its neighbourhood is
/// noise, and raising its chroma prints the luma noise into the colour
/// (measured on an X-H2 frame at ISO 1250: +23% fine texture in the dark
/// background). Mirrored in `shaders/starved_chroma.wgsl` and
/// `shaders/contrast_equalizer.wgsl`.
#[inline]
pub(crate) fn chroma_luma_scale(y: f32, y_smooth: f32) -> f32 {
    if y_smooth > CHROMA_LUMA_FLOOR {
        (y / y_smooth).clamp(0.0, CHROMA_LUMA_RATIO_MAX)
    } else {
        1.0
    }
}

// Chroma scales derived from the working-space luma (BT.2020 convention:
// 2*(1-Kb), 2*(1-Kr)) so the Y/Cb/Cr split stays self-consistent with LUMA_*.
const CB_SCALE: f32 = 2.0 * (1.0 - crate::color::LUMA_B);
const CR_SCALE: f32 = 2.0 * (1.0 - crate::color::LUMA_R);

#[inline]
pub(super) fn rgb_to_ycbcr(rgb: [f32; 3]) -> (f32, f32, f32) {
    let y = crate::color::luma_linear(rgb);
    let cb = (rgb[2] - y) / CB_SCALE;
    let cr = (rgb[0] - y) / CR_SCALE;
    (y, cb, cr)
}

#[inline]
pub(super) fn ycbcr_to_rgb(y: f32, cb: f32, cr: f32) -> [f32; 3] {
    let r = y + CR_SCALE * cr;
    let b = y + CB_SCALE * cb;
    let g = (y - crate::color::LUMA_R * r - crate::color::LUMA_B * b) / crate::color::LUMA_G;
    [r, g, b]
}

#[cfg(test)]
#[path = "noise_reduction_tests.rs"]
mod tests;
