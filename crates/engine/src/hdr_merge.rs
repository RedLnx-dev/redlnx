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

//! Streaming RAW-domain HDR. CFA-free registration and same-phase sampling are
//! informed by darktable's hdr_alignment.cc (GPL-3.0-or-later). Coherent exposure
//! selection with feathering is informed by Javier Celaya's HDRMerge
//! ImageStack.cpp (GPL-3.0-or-later). See NOTICE for provenance.

mod alignment;

use std::path::{Path, PathBuf};

use redlnx_core::raw_cfa::{
    RawCfaFrame, check_cancelled, decode_cfa, read_capture, write_float_dng,
};
use serde::{Deserialize, Serialize};

use alignment::{Proxy, Translation, align};

pub use alignment::Translation as HdrTranslation;

pub const ALGORITHM_VERSION: &str = "redlnx-cfa-hdr-1";

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HdrDeghost {
    Off,
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HdrOptions {
    pub auto_align: bool,
    pub deghost: HdrDeghost,
}

impl HdrDeghost {
    /// Relative scene disagreement tolerated before a Bayer channel conflicts.
    /// Medium is the calibrated default (~0.09 EV); Low ~0.14 EV, High ~0.06 EV.
    /// The sensor noise allowance is shared so High does not flag plain noise.
    fn relative_tolerance(self) -> Option<f32> {
        match self {
            Self::Off => None,
            Self::Low => Some(0.10),
            Self::Medium => Some(0.065),
            Self::High => Some(0.04),
        }
    }
}

impl Default for HdrOptions {
    fn default() -> Self {
        Self {
            auto_align: true,
            deghost: HdrDeghost::Medium,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct HdrProgress {
    pub fraction: f32,
    pub stage: &'static str,
}

#[derive(Debug, Serialize)]
pub struct HdrMergeResult {
    pub width: usize,
    pub height: usize,
    pub reference_index: usize,
    /// Multipliers into the longest-exposure reference's linear radiance units.
    pub exposure_scales: Vec<f32>,
    /// Input ordinal order. Maps reference sensor coordinates into each source:
    /// rotate about the sensor center, then add the center displacement (dx,dy).
    pub translations: Vec<HdrTranslation>,
    pub ghost_fraction: f32,
    /// Exposure headroom supported by the inputs, not a measured noise floor.
    pub dynamic_range_gain_ev: f32,
    /// Exposure compensation for native develop's normalized sensor samples.
    pub normalization_ev: f32,
    pub algorithm_version: &'static str,
    pub active_area: [usize; 4],
    pub options: HdrOptions,
}

/// Caller admits this CPU merge through the export Governor before dispatch.
/// At peak there are four full CFA f32 planes; stack length affects decode work
/// and tiny metadata only. No develop edits or demosaic enter the merge.
pub fn merge_hdr(
    inputs: &[PathBuf],
    output: &Path,
    options: HdrOptions,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(HdrProgress),
) -> Result<HdrMergeResult, String> {
    if !(2..=32).contains(&inputs.len()) {
        return Err("HDR requires between 2 and 32 RAW sources".into());
    }
    if !output
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("dng"))
    {
        return Err("HDR output must have a .dng extension".into());
    }
    if output.exists() {
        return Err(format!("HDR output already exists: {}", output.display()));
    }
    let mut canonical = std::collections::HashSet::new();
    let mut captures = Vec::with_capacity(inputs.len());
    for path in inputs {
        check_cancelled(cancelled)?;
        let resolved = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if !canonical.insert(resolved) {
            return Err("HDR selection contains a repeated source".into());
        }
        captures.push(read_capture(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let mut order: Vec<usize> = (0..inputs.len()).collect();
    order.sort_by(|a, b| {
        captures[*b]
            .exposure_seconds
            .total_cmp(&captures[*a].exposure_seconds)
    });
    let reference_index = order[0];
    let capture = &captures[reference_index];
    for candidate in &captures {
        if candidate.camera_make != capture.camera_make
            || candidate.camera_model != capture.camera_model
            || candidate.camera_serial != capture.camera_serial
            || candidate.orientation != capture.orientation
            || candidate.iso != capture.iso
            || (candidate.aperture / capture.aperture - 1.0).abs() > 0.01
        {
            return Err("HDR sources must share camera, orientation, ISO and aperture".into());
        }
    }
    let exposure_scales: Vec<f32> = captures
        .iter()
        .map(|c| (capture.exposure_seconds / c.exposure_seconds) as f32)
        .collect();
    if exposure_scales
        .iter()
        .any(|v| !v.is_finite() || *v > 65_536.0)
    {
        return Err("HDR exposure range exceeds the supported 16 stops".into());
    }
    if exposure_scales[order[inputs.len() - 1]] < 1.1 {
        return Err("HDR sources do not form an exposure bracket".into());
    }
    let scales_by_rank: Vec<f32> = order.iter().map(|&i| exposure_scales[i]).collect();
    emit(progress, 0.02, "decoding");
    let mut anchor = decode_cfa(&inputs[reference_index], cancelled)?;
    if anchor.width % 2 != 0 || anchor.height % 2 != 0 {
        return Err("HDR requires an even Bayer sensor width and height".into());
    }
    let (width, height) = (anchor.width, anchor.height);
    let (bw, bh) = (width / 2, height / 2);
    let proxy = if options.auto_align {
        Some(Proxy::from_frame(&anchor, 1.0, cancelled)?)
    } else {
        None
    };
    let mut selected = vec![0_u8; bw * bh];
    let mut saturated = vec![0_u8; bw * bh];
    for by in 0..bh {
        check_cancelled(cancelled)?;
        for bx in 0..bw {
            let (_, maximum) = block(&anchor, bx * 2, by * 2, Translation::default())
                .ok_or("invalid reference CFA block")?;
            saturated[by * bw + bx] = u8::from(maximum >= 0.96);
        }
    }
    let mut ghosts = vec![0_u8; bw * bh];
    let mut translations = vec![Translation::default(); inputs.len()];
    let mut active = anchor.active_area;
    for (rank, &ordinal) in order.iter().enumerate().skip(1) {
        check_cancelled(cancelled)?;
        emit(
            progress,
            0.04 + 0.38 * (rank - 1) as f32 / (inputs.len() - 1) as f32,
            if proxy.is_some() {
                "aligning"
            } else {
                "decoding"
            },
        );
        let frame = decode_cfa(&inputs[ordinal], cancelled)?;
        compatible_frame(&anchor, &frame)?;
        // Without alignment every frame keeps the identity translation, which
        // samples sites directly and shares the anchor's checked active area.
        if let Some(proxy) = &proxy {
            let moving = Proxy::from_frame(&frame, exposure_scales[ordinal], cancelled)?;
            let translation = align(proxy, &moving, cancelled)
                .map_err(|e| format!("cannot align {}: {e}", inputs[ordinal].display()))?;
            translations[ordinal] = translation;
            // A period-2 interpolation footprint needs a two-site safety margin.
            let [l, t, r, b] = frame.active_area;
            let [mx, my] = translation.border_displacement(width, height);
            active[0] =
                active[0].max((l as f32 - translation.dx + mx + 2.0).ceil().max(0.0) as usize);
            active[1] =
                active[1].max((t as f32 - translation.dy + my + 2.0).ceil().max(0.0) as usize);
            active[2] =
                active[2].min((r as f32 - translation.dx - mx - 2.0).floor().max(0.0) as usize);
            active[3] =
                active[3].min((b as f32 - translation.dy - my - 2.0).floor().max(0.0) as usize);
        }
        update_anchor(
            &mut anchor,
            &frame,
            translations[ordinal],
            (&mut selected, &mut saturated, &mut ghosts),
            (rank, &scales_by_rank),
            options.deghost.relative_tolerance(),
            cancelled,
        )?;
    }
    if active[0] + 32 >= active[2] || active[1] + 32 >= active[3] {
        return Err("HDR alignment leaves no usable common image area".into());
    }
    drop(proxy);
    drop(saturated);
    let ghost_fraction = ghosts.iter().filter(|&&v| v != 0).count() as f32 / ghosts.len() as f32;
    // An empty ghost map feathers to itself.
    let feather = if options.deghost == HdrDeghost::Off {
        ghosts
    } else {
        emit(progress, 0.43, "deghosting");
        feather_ghosts(&ghosts, bw, bh, cancelled)?
    };
    let mut sum = vec![0_f32; width * height];
    let mut weights = vec![0_f32; width * height];
    for (rank, &ordinal) in order.iter().enumerate() {
        check_cancelled(cancelled)?;
        emit(
            progress,
            0.45 + 0.43 * rank as f32 / inputs.len() as f32,
            "merging",
        );
        let frame = decode_cfa(&inputs[ordinal], cancelled)?;
        compatible_frame(&anchor, &frame)?;
        accumulate(
            &frame,
            translations[ordinal],
            exposure_scales[ordinal],
            rank,
            (&selected, &feather),
            (&mut sum, &mut weights),
            cancelled,
        )?;
    }
    let mut peak = exposure_scales[order[inputs.len() - 1]];
    for (y, row) in sum.chunks_mut(width).enumerate() {
        check_cancelled(cancelled)?;
        for (x, value) in row.iter_mut().enumerate() {
            let i = y * width + x;
            *value = if weights[i] > 1e-12 {
                *value / weights[i]
            } else {
                anchor.data[i]
            };
            peak = peak.max(*value);
        }
    }
    drop(weights);
    anchor.data.clear();
    anchor.data.shrink_to_fit();
    let white_level = peak.ceil() as u32;
    emit(progress, 0.90, "writing");
    write_float_dng(
        &anchor,
        sum,
        active,
        white_level,
        output,
        cancelled,
        &mut |fraction| emit(progress, 0.90 + 0.10 * fraction, "writing"),
    )?;
    Ok(HdrMergeResult {
        width: active[2] - active[0],
        height: active[3] - active[1],
        reference_index,
        dynamic_range_gain_ev: exposure_scales[order[inputs.len() - 1]].log2(),
        normalization_ev: (white_level as f32).log2(),
        exposure_scales,
        translations,
        ghost_fraction,
        algorithm_version: ALGORITHM_VERSION,
        active_area: active,
        options,
    })
}

fn emit(progress: &mut dyn FnMut(HdrProgress), fraction: f32, stage: &'static str) {
    progress(HdrProgress { fraction, stage });
}

fn compatible_frame(reference: &RawCfaFrame, frame: &RawCfaFrame) -> Result<(), String> {
    if reference.width != frame.width
        || reference.height != frame.height
        || reference.pattern != frame.pattern
        || reference.active_area != frame.active_area
    {
        return Err("HDR sources have incompatible sensor dimensions, crop or CFA phase".into());
    }
    Ok(())
}

struct Sample {
    value: f32,
    maximum: f32,
}

/// Four samples from the same phase of the Bayer lattice, including the two
/// greens separately. Interpolation never mixes camera colors or G1/G2 sites.
fn sample(frame: &RawCfaFrame, x: usize, y: usize, shift: Translation) -> Option<Sample> {
    if shift.dx.abs() < 0.0001 && shift.dy.abs() < 0.0001 && shift.rotation_radians == 0.0 {
        let v = frame.data[y * frame.width + x];
        return Some(Sample {
            value: v,
            maximum: v,
        });
    }
    let px = (x % 2) as f32;
    let py = (y % 2) as f32;
    let [source_x, source_y] = shift.map(x as f32, y as f32, frame.width, frame.height);
    let sx = (source_x - px) * 0.5;
    let sy = (source_y - py) * 0.5;
    let ix = sx.floor();
    let iy = sy.floor();
    let x0 = 2 * ix as isize + x as isize % 2;
    let y0 = 2 * iy as isize + y as isize % 2;
    if x0 < 0 || y0 < 0 || x0 + 2 >= frame.width as isize || y0 + 2 >= frame.height as isize {
        return None;
    }
    let x0 = x0 as usize;
    let y0 = y0 as usize;
    let a = frame.data[y0 * frame.width + x0];
    let b = frame.data[y0 * frame.width + x0 + 2];
    let c = frame.data[(y0 + 2) * frame.width + x0];
    let d = frame.data[(y0 + 2) * frame.width + x0 + 2];
    let fx = sx - ix;
    let fy = sy - iy;
    Some(Sample {
        value: (a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy,
        maximum: a.max(b).max(c).max(d),
    })
}

fn block(frame: &RawCfaFrame, x: usize, y: usize, shift: Translation) -> Option<([f32; 4], f32)> {
    let mut values = [0.0; 4];
    let mut maximum = 0_f32;
    for (phase, value) in values.iter_mut().enumerate() {
        let s = sample(frame, x + phase % 2, y + phase / 2, shift)?;
        *value = s.value;
        maximum = maximum.max(s.maximum);
    }
    Some((values, maximum))
}

fn update_anchor(
    anchor: &mut RawCfaFrame,
    frame: &RawCfaFrame,
    shift: Translation,
    maps: (&mut [u8], &mut [u8], &mut [u8]),
    (rank, scales): (usize, &[f32]),
    relative_tolerance: Option<f32>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let (selected, saturated, ghosts) = maps;
    let width = anchor.width;
    for by in 0..anchor.height / 2 {
        check_cancelled(cancelled)?;
        let y = by * 2;
        for bx in 0..width / 2 {
            let x = bx * 2;
            let m = by * (width / 2) + bx;
            let Some((values, maximum)) = block(frame, x, y, shift) else {
                continue;
            };
            let positions = [
                y * width + x,
                y * width + x + 1,
                (y + 1) * width + x,
                (y + 1) * width + x + 1,
            ];
            let old_scale = scales[selected[m] as usize];
            let new_scale = scales[rank];
            if saturated[m] != 0 {
                // Brightest usable exposure determines every color in a block.
                for (phase, &i) in positions.iter().enumerate() {
                    anchor.data[i] = values[phase] * new_scale;
                }
                selected[m] = rank as u8;
                saturated[m] = u8::from(maximum >= 0.96);
                ghosts[m] = 0;
                continue;
            }
            if maximum >= 0.96 {
                continue;
            }
            let Some(relative) = relative_tolerance else {
                continue;
            };
            let mut conflicts = 0;
            for (phase, &i) in positions.iter().enumerate() {
                let a = anchor.data[i];
                let b = values[phase] * new_scale;
                if a / old_scale < 0.015 || values[phase] < 0.015 {
                    continue;
                }
                // Relative scene disagreement plus a sensor-domain noise allowance.
                let tolerance = relative * a.max(b) + 0.0025 * old_scale.max(new_scale);
                if (a - b).abs() > tolerance {
                    conflicts += 1;
                }
            }
            if conflicts >= 2 {
                ghosts[m] = 255;
            }
        }
    }
    Ok(())
}

fn feather_ghosts(
    mask: &[u8],
    width: usize,
    height: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let mut expanded = vec![0_u8; mask.len()];
    // Cover interpolation footprints and motion boundaries before feathering.
    for y in 0..height {
        check_cancelled(cancelled)?;
        for x in 0..width {
            let mut value = 0;
            for yy in y.saturating_sub(2)..=(y + 2).min(height - 1) {
                for xx in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                    value = value.max(mask[yy * width + xx]);
                }
            }
            expanded[y * width + x] = value;
        }
    }
    let mut feather = expanded.clone();
    for y in 0..height {
        check_cancelled(cancelled)?;
        for x in 0..width {
            if expanded[y * width + x] != 0 {
                continue;
            }
            let mut sum = 0_u32;
            let mut count = 0;
            for yy in y.saturating_sub(3)..=(y + 3).min(height - 1) {
                for xx in x.saturating_sub(3)..=(x + 3).min(width - 1) {
                    sum += u32::from(expanded[yy * width + xx]);
                    count += 1;
                }
            }
            feather[y * width + x] = (sum / count) as u8;
        }
    }
    Ok(feather)
}

fn accumulate(
    frame: &RawCfaFrame,
    shift: Translation,
    scale: f32,
    rank: usize,
    maps: (&[u8], &[u8]),
    accumulators: (&mut [f32], &mut [f32]),
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let (selected, feather) = maps;
    let (sum, weights) = accumulators;
    let width = frame.width;
    for by in 0..frame.height / 2 {
        check_cancelled(cancelled)?;
        let y = by * 2;
        for bx in 0..width / 2 {
            let x = bx * 2;
            let m = by * (width / 2) + bx;
            let opacity = f32::from(feather[m]) / 255.0;
            let chosen = selected[m] as usize == rank;
            if opacity == 1.0 && !chosen {
                continue;
            }
            let Some((values, maximum)) = block(frame, x, y, shift) else {
                continue;
            };
            for (phase, &v) in values.iter().enumerate() {
                let i = (y + phase / 2) * width + x + phase % 2;
                let hat = if maximum >= 0.98 {
                    0.0
                } else {
                    (v.min(1.0 - v) * 2.0).max(0.0)
                };
                // Exposure-squared inverse-variance proxy favors clean long
                // exposures in static shadows. Motion selects one coherent time.
                let weight =
                    (1.0 - opacity) * hat / (scale * scale) + if chosen { opacity } else { 0.0 };
                sum[i] += v * scale * weight;
                weights[i] += weight;
            }
        }
    }
    Ok(())
}
