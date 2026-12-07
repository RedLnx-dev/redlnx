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
// Demosaic seam: dispatches Bayer/X-Trans CFA data to the per-method
// kernels (RCD, VNG-dual, Markesteijn) and applies the
// camera-to-working-space colour matrix. The bilinear 3x3 averager below
// is kept only as a fallback for frames too small for the full kernels.

use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

use crate::color::{build_cam_to_working, mat3_mul_vec3};
use crate::pipeline::LinearImage;
use crate::{RenderError, Result};

pub(crate) mod input;
pub(crate) mod method;
pub(crate) mod reduced;
use method::default_method;
pub use method::{DemosaicIntent, DemosaicMethod};

// Darktable reference (`exif_highlight_preservation`): Fuji DR100/200/400
// maps to +0/+1/+2 EV on top of its scene-raw default, i.e. effectively
// `-RawExposureBias` for modern RAFs (-0.7/-1.7/-2.7). RedLnx keeps the
// measured +0.2 EV Fuji calibration offset on top.
const FUJI_RAW_EXPOSURE_BIAS_OFFSET_EV: f64 = 0.2;
// What a RAF without the 0x9650 tag is treated as: the DR200 value.
const FUJI_RAW_EXPOSURE_BIAS_FALLBACK_EV: f32 = 1.9;
// Median of the measured Fuji model deltas below — the best estimate for a
// Fuji body that is in neither the tag nor the table.
const FUJI_UNKNOWN_MODEL_DELTA_EV: f32 = -0.33;
// The RawExposureBias of a RAF at DR100 inside the analog range: every DR100
// frame of the X-H2 and X-S10 sample (1,186 RAFs) carries it, DR200/DR400 one
// and two stops more, an X-H2 at extended ISO 12800 0.2 EV more.
const FUJI_DR100_RAW_EXPOSURE_BIAS_EV: f32 = -0.7;

/// One classification of rawler's `clean_make`, shared by the per-model table
/// and the per-maker fallback so the two cannot disagree on what counts as a
/// Canon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Maker {
    Fujifilm,
    Nikon,
    Sony,
    Canon,
    Unknown,
}

impl Maker {
    fn from_clean_make(make: &str) -> Self {
        let m = make.to_ascii_lowercase();
        if m.contains("fuji") {
            Self::Fujifilm
        } else if m.contains("nikon") {
            Self::Nikon
        } else if m.contains("sony") {
            Self::Sony
        } else if m.contains("canon") {
            Self::Canon
        } else {
            Self::Unknown
        }
    }

    /// Scene-grey lift for a body this maker ships that the table does not
    /// name: the median of that maker's measured models. Canon and Sony rest
    /// on a single measured body each, so their value is a best estimate for
    /// the maker, not a second measurement of it.
    fn scene_grey_ev(self) -> f32 {
        match self {
            Self::Fujifilm => FUJI_RAW_EXPOSURE_BIAS_FALLBACK_EV + FUJI_UNKNOWN_MODEL_DELTA_EV,
            Self::Nikon => 0.48,
            Self::Sony => 0.82,
            Self::Canon => 0.83,
            Self::Unknown => 0.0,
        }
    }
}

/// How a table row composes with the rest of the seam.
#[derive(Clone, Copy, Debug)]
enum ModelBaseline {
    /// The whole scene-grey lift for that body, replacing the maker value.
    Total(f32),
    /// Added to the Fuji per-file `RawExposureBias` lift, which stays in
    /// front of the table: it tracks the DR mode shot by shot — two stops
    /// between DR100 and DR400 — and one constant per model cannot.
    OnTopOfRawBias(f32),
}

/// Per-model scene-grey lift, measured on reference renders of 17 zero-slider
/// scenes over 9 bodies, chain noise floor 0.018 EV. The key is the model and
/// not the maker because two bodies of the same maker sit up to 0.9 EV apart
/// from that same reference.
///
/// Nikon D750 (n=3, centre of the cluster) anchors the absolute level: the
/// measurement fixes bodies only relative to each other, so every other row is
/// a displacement from it. Measure a new row against the same anchor; a body
/// fitted on its own brings its own absolute level.
///
/// Keyed on rawler `clean_make` / `clean_model`. Canon EOS R3 is absent on
/// purpose: its files carry Highlight Tone Priority, whose +1.0 EV recovery
/// has never been calibrated on a sample, so its measurement mixes two
/// unknowns and would pin the wrong one.
const MODEL_SCENE_GREY_EV: &[(Maker, &str, ModelBaseline)] = &[
    (Maker::Canon, "EOS 5D Mark III", ModelBaseline::Total(0.83)),
    (
        Maker::Fujifilm,
        "X-H2",
        ModelBaseline::OnTopOfRawBias(-0.38),
    ),
    (
        Maker::Fujifilm,
        "X-S10",
        ModelBaseline::OnTopOfRawBias(-0.28),
    ),
    (Maker::Nikon, "D3100", ModelBaseline::Total(0.39)),
    (Maker::Nikon, "D5100", ModelBaseline::Total(0.46)),
    (Maker::Nikon, "D750", ModelBaseline::Total(0.50)),
    (Maker::Nikon, "Z 9", ModelBaseline::Total(0.67)),
    (Maker::Sony, "ILCE-7M2", ModelBaseline::Total(0.82)),
];

/// rawler yields the catalog `clean_model` ("D5100") when it recognises the
/// camera and the raw EXIF string ("NIKON D5100") when it does not — its DNG
/// decoder takes the second branch whenever its catalog lookup misses. Both
/// spellings must hit the same row, or the calibration would silently not
/// apply to exactly the files that already went through a converter.
fn model_matches(model: &str, key: &str) -> bool {
    let m = model.trim();
    if m.eq_ignore_ascii_case(key) {
        return true;
    }
    m.len() > key.len()
        && m.as_bytes()[m.len() - key.len() - 1] == b' '
        && m.get(m.len() - key.len()..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(key))
}

fn model_baseline(maker: Maker, model: &str) -> Option<ModelBaseline> {
    MODEL_SCENE_GREY_EV
        .iter()
        .find(|(mk, key, _)| *mk == maker && model_matches(model, key))
        .map(|(_, _, baseline)| *baseline)
}

/// Scene-grey lift in EV for one frame (a BaselineExposure-equivalent — see
/// the call site).
fn scene_grey_norm_ev_for_metadata(
    make: &str,
    model: &str,
    raw_exposure_bias_ev: Option<f32>,
) -> f32 {
    let maker = Maker::from_clean_make(make);
    let entry = model_baseline(maker, model);
    if let Some(reb) = raw_exposure_bias_ev.filter(|ev| ev.is_finite()) {
        let delta = match entry {
            Some(ModelBaseline::OnTopOfRawBias(d)) => d,
            _ => 0.0,
        };
        return fuji_raw_exposure_bias_lift_ev(reb) + delta;
    }
    match entry {
        Some(ModelBaseline::Total(ev)) => ev,
        Some(ModelBaseline::OnTopOfRawBias(delta)) => FUJI_RAW_EXPOSURE_BIAS_FALLBACK_EV + delta,
        None => maker.scene_grey_ev(),
    }
}

fn fuji_raw_exposure_bias_lift_ev(reb: f32) -> f32 {
    let reb_ev = (f64::from(reb) * 100.0).round() / 100.0;
    (-reb_ev + FUJI_RAW_EXPOSURE_BIAS_OFFSET_EV) as f32
}

/// Per-file highlight-headroom recovery in EV (e.g. Canon HTP, through the
/// frame's `highlight_preservation_ev`), added on top of the scene-grey base.
/// `None` -> 0.0.
fn highlight_preservation_lift_ev(highlight_preservation_ev: Option<f32>) -> f32 {
    highlight_preservation_ev
        .filter(|ev| ev.is_finite())
        .unwrap_or(0.0)
}

/// Stops the sensor's analog gain sits under the EXIF ISO, which the scene gain
/// of [`colour_matrix_terms`] lifts back: a Fuji DR200/DR400 frame, a D-Range
/// Priority one or an extended ISO past the analog range records its RAW at a
/// lower gain (its RawExposureBias past DR100's), Canon HTP at half the gain.
/// The sensor noise is the profile's at `ISO / 2^headroom`.
pub(crate) fn analog_headroom_ev(frame: &RawLinearFrame) -> f32 {
    if let Some(reb) = frame.raw_exposure_bias_ev().filter(|ev| ev.is_finite()) {
        return (FUJI_DR100_RAW_EXPOSURE_BIAS_EV - reb).max(0.0);
    }
    if Maker::from_clean_make(frame.camera_make()) == Maker::Canon {
        return highlight_preservation_lift_ev(frame.highlight_preservation_ev()).max(0.0);
    }
    0.0
}

/// Stage 1 of the demosaic seam: demosaic only. Returns camera-RGB linear
/// (before colour matrix, scene-grey and BaselineExposure lift), in the
/// camera's native primaries. Compose with `apply_colour_matrix` for the full
/// conversion.
///
/// `target_long` is the interactive preview's long-side budget: below the
/// scale gate it selects the CFA-downsample kernel (Bayer native/2, X-Trans
/// native/3) and the caller's `resize_max_dim` refines the small buffer to the
/// exact size. `None` (export / full_res) keeps the full kernel.
pub fn demosaic_to_camera_linear(
    frame: &RawLinearFrame,
    intent: DemosaicIntent,
    target_long: Option<u32>,
) -> Result<LinearImage> {
    Ok(
        demosaic_to_camera_linear_cancellable(frame, intent, target_long, &|| false)?
            .expect("never-abort predicate cannot supersede a demosaic"),
    )
}

/// [`demosaic_to_camera_linear`] under the interactive path's cooperative-abort
/// contract: `Ok(None)` = superseded, nothing built.
///
/// The probe runs per row in the reduced preview kernels and per outer
/// tile-row band in the Markesteijn and RCD ports, whose bands are disjoint,
/// so a skipped band changes no pixel another writes. Tile interiors are not
/// probed: their multi-pass scratch is live there.
/// `demosaic_to_camera_linear` is this function under a never-abort predicate.
pub fn demosaic_to_camera_linear_cancellable(
    frame: &RawLinearFrame,
    intent: DemosaicIntent,
    target_long: Option<u32>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    let scale = target_long.map(|t| t as f32 / frame.width.max(frame.height) as f32);
    demosaic_impl(
        frame,
        move |cfa, width, height| Ok(default_method(cfa, width, height, intent, scale)),
        should_abort,
    )
}

pub fn resolved_method(
    frame: &RawLinearFrame,
    intent: DemosaicIntent,
    target_long: Option<u32>,
) -> Option<DemosaicMethod> {
    let cfa = frame.cfa()?;
    let scale = target_long.map(|t| t as f32 / frame.width.max(frame.height) as f32);
    Some(default_method(
        cfa,
        frame.width,
        frame.height,
        intent,
        scale,
    ))
}

/// Run one exact registered kernel for diagnostics and reproducible A/Bs.
pub fn demosaic_with_method(frame: &RawLinearFrame, method: DemosaicMethod) -> Result<LinearImage> {
    let selected = demosaic_impl(
        frame,
        move |cfa, _, _| {
            let is_xtrans = cfa.width > 2 || cfa.height > 2;
            if method.supports(is_xtrans) {
                Ok(method)
            } else {
                Err(RenderError::Pipeline(format!(
                    "demosaic method {method:?} is incompatible with CFA '{}'",
                    cfa.name
                )))
            }
        },
        &|| false,
    )?;
    Ok(selected.expect("never-abort predicate cannot supersede a demosaic"))
}

fn demosaic_impl(
    frame: &RawLinearFrame,
    select: impl FnOnce(&rawler::CFA, usize, usize) -> Result<DemosaicMethod>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<LinearImage>> {
    let width = frame.width;
    let height = frame.height;
    if width == 0 || height == 0 {
        return Err(RenderError::Pipeline("empty RAW frame".into()));
    }
    if let Some(cfa) = frame.cfa() {
        if !cfa.is_rgb() {
            return Err(RenderError::Pipeline(format!(
                "non-RGB CFA pattern '{}' not supported in MVP",
                cfa.name
            )));
        }
        // Every arm returns camera-RGB; `method::default_method` holds the
        // policy. Full arms return native-sized buffers, the reduced preview
        // arms their own smaller dims, which `resize_max_dim` refines.
        let method = select(cfa, width, height)?;
        // Junction check before the kernel: a full-kernel dispatch has no
        // interior seam, so this is the last place a superseded caller can
        // decline the whole pass rather than pay it.
        if should_abort() {
            return Ok(None);
        }
        let Some((pixels, out_w, out_h)): Option<(Vec<[f32; 3]>, u32, u32)> = (match method {
            DemosaicMethod::XtransDt1 => {
                super::demosaic_xtrans_dt::demosaic_1pass_cancellable(frame, cfa, should_abort)
                    .map(|px| (px, width as u32, height as u32))
            }
            DemosaicMethod::XtransDt3 => {
                super::demosaic_xtrans_dt::demosaic_3pass_cancellable(frame, cfa, should_abort)
                    .map(|px| (px, width as u32, height as u32))
            }
            DemosaicMethod::BayerBilinear => {
                // Sub-margin (<10px) frame: bilinear, so a tiny input never
                // panics or yields zeros. No real sensor reaches it.
                let px: Vec<[f32; 3]> = (0..height)
                    .flat_map(|y| (0..width).map(move |x| (x, y)))
                    .map(|(x, y)| bayer_bilinear_pixel(frame, cfa, x, y))
                    .collect();
                Some((px, width as u32, height as u32))
            }
            DemosaicMethod::BayerRcd => {
                super::demosaic_bayer_rcd::demosaic_cancellable(frame, cfa, should_abort)
                    .map(|px| (px, width as u32, height as u32))
            }
            DemosaicMethod::BayerDual => Some((
                super::demosaic_bayer_dual::demosaic(frame, cfa),
                width as u32,
                height as u32,
            )),
            DemosaicMethod::BayerVng => Some((
                super::demosaic_bayer_vng::demosaic(frame, cfa),
                width as u32,
                height as u32,
            )),
            DemosaicMethod::BayerHalfSize => reduced::bayer_half_size(frame, cfa, should_abort),
            DemosaicMethod::XtransThirdSize => reduced::xtrans_third_size(frame, cfa, should_abort),
        }) else {
            return Ok(None);
        };
        Ok(Some(LinearImage {
            width: out_w,
            height: out_h,
            pixels,
        }))
    } else if frame.cpp() >= 3 {
        let Some(pixels) =
            crate::pipeline::fill_rows_cancellable(width, height, should_abort, |y, row| {
                for (x, dst) in row.iter_mut().enumerate() {
                    let r = frame.sample(x, y, 0).unwrap_or(0.0);
                    let g = frame.sample(x, y, 1).unwrap_or(0.0);
                    let b = frame.sample(x, y, 2).unwrap_or(0.0);
                    *dst = [r, g, b];
                }
            })
        else {
            return Ok(None);
        };
        Ok(Some(LinearImage {
            width: width as u32,
            height: height as u32,
            pixels,
        }))
    } else {
        Err(RenderError::Pipeline(
            "unknown photometric layout (no CFA and cpp < 3)".into(),
        ))
    }
}

/// Stage 2 of the demosaic seam: in-place camera-RGB -> linear Rec.2020(D65)
/// colour matrix (the working space), then the per-model scene-grey normalization /
/// BaselineExposure-equivalent gain. Consumes the camera-linear
/// `LinearImage` produced by `demosaic_to_camera_linear`; `frame` is
/// still needed for the colour matrix and the camera identity.
///
/// Keep the per-pixel order (matrix, then the three scalar multiplies):
/// `f32` is not associative, so fusing the gain into the matrix would change
/// the low bits.
pub fn apply_colour_matrix(frame: &RawLinearFrame, image: &mut LinearImage) -> Result<()> {
    let matrix = colour_matrix_pixel(frame);
    image.pixels.par_iter_mut().for_each(|px| *px = matrix(*px));
    Ok(())
}

/// [`apply_colour_matrix`] on one pixel, for a reader that samples the matrixed
/// frame without materializing it.
pub(crate) fn colour_matrix_pixel(
    frame: &RawLinearFrame,
) -> impl Fn([f32; 3]) -> [f32; 3] + Sync + use<> {
    let (cam_to_working, scene_grey_gain) = colour_matrix_terms(frame);
    let compress = !frame.is_rendered_source();
    // A profile's HueSatMap is not part of the decode: it follows the white
    // balance row (`dcp::CameraHueSat`).
    move |px| {
        let mut working = mat3_mul_vec3(&cam_to_working, px);
        working[0] *= scene_grey_gain;
        working[1] *= scene_grey_gain;
        working[2] *= scene_grey_gain;
        if compress {
            working = reference_gamut_compression(working);
        }
        working
    }
}

/// ACES Reference Gamut Compression (aces-look `Look.Academy.ReferenceGamutCompress.ctl`)
/// on the working colour, in AP1 through Bradford: each channel's distance from the
/// pixel's maximum is compressed past a threshold, so the colours a camera matrix puts
/// beyond the spectral locus (a violet stage LED) come back inside AP1 continuously
/// instead of reaching the Output Transform's clamp. Colours inside every threshold
/// are returned untouched. Mirrored in `shaders/cam_matrix.wgsl`.
pub(crate) fn reference_gamut_compression(rgb: [f32; 3]) -> [f32; 3] {
    reference_gamut(rgb, false)
}

/// The inverse of [`reference_gamut_compression`] (aces-look
/// `InvLook.Academy.ReferenceGamutCompress.ctl`): a linear edit that belongs before the
/// compression, such as the white balance, runs between this and the compression again.
pub(crate) fn reference_gamut_decompression(rgb: [f32; 3]) -> [f32; 3] {
    reference_gamut(rgb, true)
}

fn reference_gamut(rgb: [f32; 3], inverse: bool) -> [f32; 3] {
    use crate::color::{AP1_TO_LIN_REC2020, LIN_REC2020_TO_AP1};
    // Limits and thresholds per cyan, magenta, yellow distance (R, G, B channels).
    // The limits are the reference's. Its thresholds (0.815, 0.803, 0.880) reach the
    // sRGB and P3 red and blue primaries, which sit at 0.89-0.99 of the AP1 distance:
    // a dark saturated blue came out lighter and violet. 0.95 leaves them nearly alone.
    const LIMIT: [f32; 3] = [1.147, 1.264, 1.312];
    const THRESHOLD: [f32; 3] = [0.95, 0.95, 0.95];
    const POWER: f32 = 1.2;
    let ap1 = mat3_mul_vec3(&LIN_REC2020_TO_AP1, rgb);
    let achromatic = ap1[0].max(ap1[1]).max(ap1[2]);
    if achromatic == 0.0 {
        return rgb;
    }
    let distance: [f32; 3] = std::array::from_fn(|c| (achromatic - ap1[c]) / achromatic.abs());
    if (0..3).all(|c| distance[c] < THRESHOLD[c]) {
        return rgb;
    }
    let compressed: [f32; 3] = std::array::from_fn(|c| {
        let (limit, threshold) = (LIMIT[c], THRESHOLD[c]);
        if distance[c] < threshold {
            return ap1[c];
        }
        let scale = (limit - threshold)
            / (((1.0 - threshold) / (limit - threshold)).powf(-POWER) - 1.0).powf(1.0 / POWER);
        let normalised = (distance[c] - threshold) / scale;
        let power = normalised.powf(POWER);
        let distance = if !inverse {
            threshold + scale * normalised / (1.0 + power).powf(1.0 / POWER)
        } else if distance[c] >= threshold + scale {
            distance[c] // past the curve's asymptote: no inverse (the CTL keeps it)
        } else {
            threshold + scale * (-(power / (power - 1.0))).powf(1.0 / POWER)
        };
        achromatic - distance * achromatic.abs()
    });
    mat3_mul_vec3(&AP1_TO_LIN_REC2020, compressed)
}

/// The matrix and the gain [`apply_colour_matrix`] applies, resolved from the
/// frame alone. The GPU stage binds these as uniforms; a second derivation
/// could drift unnoticed.
pub fn colour_matrix_terms(frame: &RawLinearFrame) -> ([[f32; 3]; 3], f32) {
    if frame.is_rendered_source() {
        return ([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 1.0);
    }
    let cam_to_working = build_cam_to_working(&frame.cam_to_xyz());
    // Scene grey-point normalization: `rawler::apply_scaling` normalizes
    // black/white levels but leaves the metered mid-grey low (Fuji raws are
    // exposed to protect highlights). The lift brings it to ~0.18, the range
    // the XMP-driven operators and the scene->display render expect.
    //
    // A camera-class BaselineExposure-equivalent, keyed on maker and model
    // (bodies of one maker sit up to 0.9 EV apart; see `MODEL_SCENE_GREY_EV`).
    // The Fuji value (~+1.9 EV) on a Sony body over-exposes it by most of a
    // stop. The DNG tag is not used without a DCP: converted Nikon DNGs in
    // the calibration corpus carry zero yet need the measured model lift.
    let base_ev = scene_grey_norm_ev_for_metadata(
        frame.camera_make(),
        frame.camera_model(),
        frame.raw_exposure_bias_ev(),
    );
    let highlight_ev = highlight_preservation_lift_ev(frame.highlight_preservation_ev());
    // Native curves were measured with the scene-grey table (including DNGs
    // whose BaselineExposure is zero). A user-selected DCP instead owns the
    // DNG exposure contract; never sum that tag and the native calibration.
    let base_ev = if frame.dcp_profile().is_some() {
        frame.dng_baseline_exposure().unwrap_or(base_ev)
    } else {
        base_ev
    };
    let profile_ev = frame
        .dcp_profile()
        .map_or(0.0, |p| p.baseline_exposure_offset);
    (
        cam_to_working,
        2.0_f32.powf(base_ev + highlight_ev + profile_ev),
    )
}

/// Bayer 3x3 bilinear: average each colour from its neighbours in a
/// 3x3 window around the target pixel. Only for sub-margin frames.
fn bayer_bilinear_pixel(frame: &RawLinearFrame, cfa: &rawler::CFA, x: usize, y: usize) -> [f32; 3] {
    let half_window: i32 = 1;
    let mut sums = [0.0_f32; 3];
    let mut counts = [0_u32; 3];

    let w = frame.width as i32;
    let h = frame.height as i32;
    let xi = x as i32;
    let yi = y as i32;

    for dy in -half_window..=half_window {
        for dx in -half_window..=half_window {
            let nx = xi + dx;
            let ny = yi + dy;
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            let color = cfa.color_at(ny as usize, nx as usize);
            if color > 2 {
                continue;
            }
            if let Some(v) = frame.raw_value(nx as usize, ny as usize) {
                sums[color] += v;
                counts[color] += 1;
            }
        }
    }

    let mut out = [0.0_f32; 3];
    for c in 0..3 {
        if counts[c] > 0 {
            out[c] = sums[c] / counts[c] as f32;
        }
    }
    out
}

#[cfg(test)]
#[path = "demosaic_tests.rs"]
mod tests;
