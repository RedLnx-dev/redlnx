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

//! Camera-space RAW panorama assembly. This new CPU-only merge operation has no
//! GPU implementation; the caller admits the entire job through the Governor.
//! RAW development operators and their CPU/GPU routing remain unchanged.

mod blend;
mod registration;

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::{DynamicImage, GrayImage, Luma};
use redlnx_core::RawProcessor;
use redlnx_core::linear_dng::{self, LinearDngMetadata};
use serde::{Deserialize, Serialize};

use registration::Point;

const FEATURE_PROXY_EDGE: usize = 1200;
const SEAM_PROXY_EDGE: usize = 1024;
const SOURCE_BAND_ROWS: usize = 128;
const SOURCE_HALO: usize = 24;
const RENDER_BAND_ROWS: usize = 256;
const RENDER_TILE_EDGE: usize = 512;
const BLEND_HALO: usize = 128;
const BLEND_LEVELS: usize = 6;
const MAX_PATCH_PIXELS: usize = 16_777_216;

/// Conservative whole-job admission estimate, independent of the eventual
/// projection/crop. Native decoding of the finished output is a separate job.
pub fn working_memory_bytes(inputs: &[PathBuf]) -> Result<u64, String> {
    if !(2..=32).contains(&inputs.len()) {
        return Err("Panorama requires 2–32 RAW sources".into());
    }
    let (mut width, mut height) = (0_u64, 0_u64);
    for path in inputs {
        let (w, h) = redlnx_core::image_dimensions::probe_dimensions(path)
            .ok_or_else(|| format!("Cannot read panorama source dimensions: {}", path.display()))?;
        if w <= 0 || h <= 0 {
            return Err(format!(
                "Invalid panorama source dimensions: {}",
                path.display()
            ));
        }
        width = width.max(w as u64);
        height = height.max(h as u64);
    }
    let count = inputs.len() as u64;
    let proxy_pixels = (FEATURE_PROXY_EDGE * FEATURE_PROXY_EDGE) as u64;
    let proxies = count * proxy_pixels * 12;
    let feature_and_match_storage = count * 2200 * 80 + count * count * 2200 * 32;
    let common = proxies + feature_and_match_storage + 64 * 1024 * 1024;
    // Allow optical-black padding around the reported active crop and decoder,
    // reconstruction, normalized-plane and temporary allocation coexistence.
    let decoding = (width + 256)
        .saturating_mul(height + 256)
        .saturating_mul(32)
        .saturating_add(width * (SOURCE_BAND_ROWS + 2 * SOURCE_HALO) as u64 * 28);
    // AKAZE: nine float planes, four sublevels, four geometrically smaller octaves,
    // plus RGB copies, detector/derivative workspaces and the input float image.
    let features = proxy_pixels * 224;
    let seams = count * (SEAM_PROXY_EDGE * SEAM_PROXY_EDGE) as u64 * 16
        + (SEAM_PROXY_EDGE * SEAM_PROXY_EDGE) as u64 * 8;
    let tile_pixels =
        ((RENDER_TILE_EDGE + 2 * BLEND_HALO) * (RENDER_BAND_ROWS + 2 * BLEND_HALO)) as u64;
    let rendering = u16::MAX as u64 * RENDER_BAND_ROWS as u64 * 12
        + MAX_PATCH_PIXELS as u64 * 12
        + tile_pixels * 112
        + 1440 * 1440 * 32;
    Ok(common.saturating_add(decoding.max(features).max(seams).max(rendering)))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanoramaProjection {
    Perspective,
    #[default]
    Cylindrical,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PanoramaOptions {
    pub projection: PanoramaProjection,
    pub auto_crop: bool,
}

impl Default for PanoramaOptions {
    fn default() -> Self {
        Self {
            projection: PanoramaProjection::Cylindrical,
            auto_crop: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct PanoramaProgress {
    pub fraction: f32,
    pub stage: &'static str,
}

#[derive(Debug, Serialize)]
pub struct PanoramaMergeResult {
    pub algorithm_version: &'static str,
    pub width: usize,
    pub height: usize,
    pub source_count: usize,
    pub projection: PanoramaProjection,
    pub auto_crop: bool,
    pub exposure_gains: Vec<f32>,
    pub normalization_ev: f32,
    pub focal_pixels: f64,
    /// Row-major homographies: oriented source pixels -> central pinhole camera.
    /// The selected common projection is applied after these transforms.
    pub transforms: Vec<[f64; 9]>,
    /// Input order: whether the lens vignetting profile was removed at decode.
    pub vignetting_corrected: Vec<bool>,
    pub duration_seconds: f64,
}

struct Feature {
    point: Point,
    descriptor: [u64; 8],
}

struct Proxy {
    width: usize,
    height: usize,
    rgb: Vec<[f32; 3]>,
}

impl Proxy {
    fn sample(&self, x: f64, y: f64) -> Option<[f32; 3]> {
        bilinear(&self.rgb, self.width, self.height, x, y)
    }
}

struct Source {
    path: PathBuf,
    spool: PathBuf,
    width: usize,
    height: usize,
    raw_width: usize,
    raw_height: usize,
    orientation: u16,
    proxy_scale: f64,
    proxy: Proxy,
    features: Vec<Feature>,
    metadata: LinearDngMetadata,
    vignetting_corrected: bool,
}

impl Source {
    fn raw_point(&self, p: Point) -> Point {
        oriented_to_raw(p, self.raw_width, self.raw_height, self.orientation)
    }
    fn preview_at(&self, p: Point) -> Option<[f32; 3]> {
        self.proxy.sample(
            (p[0] + 0.5) * self.proxy.width as f64 / self.width as f64 - 0.5,
            (p[1] + 0.5) * self.proxy.height as f64 / self.height as f64 - 0.5,
        )
    }
    fn edge_weight(&self, p: Point) -> f32 {
        let dx = p[0].min(self.width as f64 - 1.0 - p[0]);
        let dy = p[1].min(self.height as f64 - 1.0 - p[1]);
        (dx.min(dy) / self.width.min(self.height) as f64).clamp(0.0, 0.25) as f32
    }
    /// Seam preference: radial centrality, so seams fall where neighbors are
    /// equally off-axis (residual falloff and projection error grow with radius),
    /// tapered to zero within 5% of the frame border.
    fn seam_weight(&self, p: Point) -> f32 {
        let cx = (self.width as f64 - 1.0) * 0.5;
        let cy = (self.height as f64 - 1.0) * 0.5;
        let radius = (p[0] - cx).hypot(p[1] - cy) / cx.hypot(cy);
        (1.0 - radius).max(0.0) as f32 * (self.edge_weight(p) / 0.05).min(1.0)
    }
}

pub(super) fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    linear_dng::check_cancelled(cancelled)
}

fn report(progress: &mut dyn FnMut(PanoramaProgress), fraction: f32, stage: &'static str) {
    progress(PanoramaProgress { fraction, stage });
}

/// Projection-independent work: decoded sources spooled to scratch files, their
/// registration, exposure gains and the leveled camera model. It is read-only
/// after construction, so any number of renders may reuse it.
pub struct PanoramaRegistration {
    sources: Vec<Source>,
    transforms: Vec<registration::Homography>,
    anchor: usize,
    gains: Vec<f32>,
    focal: f64,
    center: Point,
    _scratch: ScratchDirectory,
}

/// Produces a complete scene-linear LinearRaw DNG with its own merged JPEG preview.
/// Inputs are read-only; source spools live beside the output.
pub fn merge_panorama(
    inputs: &[PathBuf],
    output: &Path,
    options: PanoramaOptions,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(PanoramaProgress),
) -> Result<PanoramaMergeResult, String> {
    let started = Instant::now();
    ensure_absent(output)?;
    let registration =
        PanoramaRegistration::prepare(inputs, output_directory(output), cancelled, progress)?;
    let result = registration.render(output, options, cancelled, progress)?;
    Ok(PanoramaMergeResult {
        duration_seconds: started.elapsed().as_secs_f64(),
        ..result
    })
}

impl PanoramaRegistration {
    /// Sensor planes are decoded individually, demosaiced in haloed bands and
    /// spooled into a unique directory created under `scratch_parent`.
    pub fn prepare(
        inputs: &[PathBuf],
        scratch_parent: &Path,
        cancelled: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(PanoramaProgress),
    ) -> Result<Self, String> {
        if !(2..=32).contains(&inputs.len()) {
            return Err("Panorama requires 2–32 distinct RAW sources".into());
        }
        let mut seen = HashSet::new();
        for input in inputs {
            let canonical = input
                .canonicalize()
                .map_err(|e| format!("{}: {e}", input.display()))?;
            let key = canonical.to_string_lossy().into_owned();
            let key = if cfg!(windows) {
                key.to_lowercase()
            } else {
                key
            };
            if !seen.insert(key) {
                return Err(format!("Repeated panorama source: {}", input.display()));
            }
        }
        check_cancelled(cancelled)?;
        let scratch = ScratchDirectory::new(scratch_parent)?;
        let mut sources = Vec::with_capacity(inputs.len());
        for (i, input) in inputs.iter().enumerate() {
            report(progress, 0.28 * i as f32 / inputs.len() as f32, "decode");
            let source = prepare_source(
                input,
                scratch.path.join(format!("source-{i}.rgb")),
                cancelled,
            )?;
            if let Some(reference) = sources.first() {
                let reference: &Source = reference;
                if reference.metadata.camera_make() != source.metadata.camera_make()
                    || reference.metadata.camera_model() != source.metadata.camera_model()
                {
                    return Err("Panorama sources must use the same camera color space".into());
                }
            }
            sources.push(source);
        }
        let pairs = inputs.len() * (inputs.len() - 1) / 2;
        let mut connections = Vec::new();
        let mut pair = 0;
        for a in 0..sources.len() {
            for b in a + 1..sources.len() {
                report(
                    progress,
                    0.28 + 0.22 * pair as f32 / pairs as f32,
                    "matching",
                );
                if let Some(connection) = registration::connect(a, b, &sources, cancelled)? {
                    connections.push(connection);
                }
                pair += 1;
            }
        }
        report(progress, 0.50, "registration");
        let (mut transforms, anchor) = registration::register(&sources, &connections, cancelled)?;
        let gains = blend::exposure_gains(&sources, &connections, anchor, cancelled)?;
        let focal = sources[anchor].metadata.focal_pixels.unwrap_or_else(|| {
            // Same fallback used by OpenPano when its focal estimate is unavailable.
            0.5 * (sources[anchor].width + sources[anchor].height) as f64
        });
        let center = [
            (sources[anchor].width as f64 - 1.0) * 0.5,
            (sources[anchor].height as f64 - 1.0) * 0.5,
        ];
        registration::level_and_center(&sources, &mut transforms, focal, center)?;
        Ok(Self {
            sources,
            transforms,
            anchor,
            gains,
            focal,
            center,
            _scratch: scratch,
        })
    }

    /// Projects, seams, blends and writes one output. Source spools are only
    /// reopened for reading; the blended canvas spools beside `output`.
    pub fn render(
        &self,
        output: &Path,
        options: PanoramaOptions,
        cancelled: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(PanoramaProgress),
    ) -> Result<PanoramaMergeResult, String> {
        let started = Instant::now();
        ensure_absent(output)?;
        check_cancelled(cancelled)?;
        let (sources, gains, anchor) = (&self.sources, &self.gains, self.anchor);
        report(progress, 0.53, "seams");
        let mut geometry = blend::Geometry::new(
            sources,
            &self.transforms,
            options.projection,
            self.focal,
            self.center,
        )?;
        let seams = blend::Seams::new(sources, &geometry, gains, options.auto_crop, cancelled)?;
        geometry.set_crop(seams.crop)?;
        let scratch = ScratchDirectory::new(output_directory(output))?;
        let canvas_path = scratch.path.join("panorama.rgb");
        report(progress, 0.58, "blending");
        let (mut preview, white_level) = blend::render_canvas(
            sources,
            &geometry,
            &seams,
            gains,
            &canvas_path,
            cancelled,
            &mut |p| report(progress, 0.58 + 0.31 * p, "blending"),
        )?;
        redlnx_render::operators::highlights::bridge_clip_to_white(
            &mut preview.rgb,
            sources[anchor].metadata.wb_coeffs(),
        );
        let preview = linear_dng::encode_camera_preview(
            &preview.rgb,
            preview.width,
            preview.height,
            sources[anchor].metadata.camera_to_srgb(),
        )?;
        let mut canvas = BufReader::with_capacity(
            1_048_576,
            File::open(&canvas_path).map_err(|e| e.to_string())?,
        );
        let mut bytes = vec![0_u8; geometry.width * 32 * 12];
        report(progress, 0.89, "writing");
        linear_dng::write_linear_dng(
            &sources[anchor].metadata,
            geometry.width,
            geometry.height,
            white_level,
            &preview,
            output,
            cancelled,
            &mut |p| report(progress, 0.89 + 0.11 * p, "writing"),
            &mut |_y, rows, data| {
                let count = geometry.width * rows * 12;
                canvas
                    .read_exact(&mut bytes[..count])
                    .map_err(|e| e.to_string())?;
                for (sample, raw) in data.iter_mut().zip(bytes[..count].as_chunks::<4>().0) {
                    *sample = f32::from_le_bytes(*raw);
                }
                Ok(())
            },
        )?;
        let result = PanoramaMergeResult {
            algorithm_version: "redlnx-panorama-v2",
            width: geometry.width,
            height: geometry.height,
            source_count: sources.len(),
            projection: options.projection,
            auto_crop: options.auto_crop,
            exposure_gains: gains.clone(),
            normalization_ev: (white_level as f32).log2(),
            focal_pixels: self.focal,
            transforms: self
                .transforms
                .iter()
                .map(|h| std::array::from_fn(|i| h[(i / 3, i % 3)]))
                .collect(),
            vignetting_corrected: sources.iter().map(|s| s.vignetting_corrected).collect(),
            duration_seconds: started.elapsed().as_secs_f64(),
        };
        report(progress, 1.0, "complete");
        Ok(result)
    }
}

fn ensure_absent(output: &Path) -> Result<(), String> {
    if output.exists() {
        return Err(format!(
            "Panorama output already exists: {}",
            output.display()
        ));
    }
    Ok(())
}

fn output_directory(output: &Path) -> &Path {
    output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn prepare_source(
    path: &Path,
    spool: PathBuf,
    cancelled: &dyn Fn() -> bool,
) -> Result<Source, String> {
    check_cancelled(cancelled)?;
    let metadata = linear_dng::read_linear_dng_metadata(path)?;
    let mut frame = RawProcessor::new()
        .extract_raw_linear_frame(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    check_cancelled(cancelled)?;
    if frame.width < 64 || frame.height < 64 {
        return Err("Panorama source is too small for registration".into());
    }
    if frame.highlight_preservation_ev().is_some() || frame.raw_exposure_bias_ev().is_some() {
        return Err("Panorama source uses unsupported HDR/exposure preservation metadata".into());
    }
    if let Some(cfa) = frame.cfa()
        && (cfa.width != 2 || cfa.height != 2 || !cfa.is_rgb())
    {
        return Err("Panorama v1 supports Bayer and RGB LinearRaw sources".into());
    }
    // LinearRaw has no CFA left for native pre-demosaic reconstruction. Reuse
    // the canonical source reconstruction before producing camera-space RGB.
    let highlight_headroom = redlnx_render::operators::highlights::apply_with_outcome(
        &mut frame,
        redlnx_common::HlReconMode::Opposed,
    )
    .headroom;
    let devignette = vignetting_gain(path, frame.width, frame.height);
    let (cx, cy) = (
        (frame.width as f32 - 1.0) * 0.5,
        (frame.height as f32 - 1.0) * 0.5,
    );
    let inverse_half_diagonal = 1.0 / cx.hypot(cy).max(1.0);
    check_cancelled(cancelled)?;
    let step = frame.width.max(frame.height).div_ceil(FEATURE_PROXY_EDGE);
    let pw = frame.width.div_ceil(step);
    let ph = frame.height.div_ceil(step);
    let mut proxy = vec![[0_f32; 3]; pw * ph];
    let mut counts = vec![0_u32; pw * ph];
    let mut output = BufWriter::with_capacity(
        1_048_576,
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&spool)
            .map_err(|e| e.to_string())?,
    );
    const BAND: usize = SOURCE_BAND_ROWS;
    const HALO: usize = SOURCE_HALO;
    let mut bytes = vec![0_u8; frame.width * BAND * 12];
    for y in (0..frame.height).step_by(BAND) {
        check_cancelled(cancelled)?;
        let rows = BAND.min(frame.height - y);
        let first = y.saturating_sub(HALO);
        let end = (y + rows + HALO).min(frame.height);
        let band = linear_dng::raw_linear_band(&frame, first, end - first)?;
        let rgb = if let Some(cfa) = band.cfa() {
            redlnx_render::operators::demosaic_bayer_rcd::demosaic(&band, cfa)
        } else {
            (0..band.height)
                .flat_map(|yy| (0..band.width).map(move |xx| (xx, yy)))
                .map(|(xx, yy)| std::array::from_fn(|c| band.sample(xx, yy, c).unwrap_or(0.0)))
                .collect()
        };
        check_cancelled(cancelled)?;
        let active = &rgb[(y - first) * frame.width..(y - first + rows) * frame.width];
        for (i, pixel) in active.iter().enumerate() {
            let x = i % frame.width;
            let yy = y + i / frame.width;
            let pi = (yy * ph / frame.height) * pw + x * pw / frame.width;
            let gain = devignette.as_ref().map_or(1.0, |gain| {
                gain((x as f32 - cx).hypot(yy as f32 - cy) * inverse_half_diagonal)
            });
            for c in 0..3 {
                let sample = pixel[c];
                if !sample.is_finite() {
                    return Err("Panorama source demosaic produced nonfinite samples".into());
                }
                let sample = sample.max(0.0) * highlight_headroom * gain;
                proxy[pi][c] += sample;
                bytes[(i * 3 + c) * 4..(i * 3 + c + 1) * 4].copy_from_slice(&sample.to_le_bytes());
            }
            counts[pi] += 1;
        }
        output
            .write_all(&bytes[..rows * frame.width * 12])
            .map_err(|e| e.to_string())?;
    }
    output.flush().map_err(|e| e.to_string())?;
    for (pixel, count) in proxy.iter_mut().zip(counts) {
        for v in pixel {
            *v /= count.max(1) as f32;
        }
    }
    let (width, height) = oriented_size(frame.width, frame.height, metadata.orientation);
    let (opw, oph) = oriented_size(pw, ph, metadata.orientation);
    let oriented: Vec<_> = (0..oph)
        .flat_map(|y| (0..opw).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = oriented_to_raw([x as f64, y as f64], pw, ph, metadata.orientation);
            proxy[p[1] as usize * pw + p[0] as usize]
        })
        .collect();
    let mut gray = GrayImage::new(opw as u32, oph as u32);
    for (pixel, camera) in gray.pixels_mut().zip(&oriented) {
        // Photometric compression is only for feature descriptors, never the output RAW.
        let luma = 0.25 * camera[0] + 0.5 * camera[1] + 0.25 * camera[2];
        let value = (12.0 * luma).ln_1p() / 13_f32.ln();
        *pixel = Luma([(value.clamp(0.0, 1.0) * 255.0).round() as u8]);
    }
    let raw_width = frame.width;
    let raw_height = frame.height;
    drop(frame);
    let extractor = akaze::Akaze {
        maximum_features: 2200,
        ..akaze::Akaze::new(0.0004)
    };
    let (keypoints, descriptors) = extractor.extract(&DynamicImage::ImageLuma8(gray));
    check_cancelled(cancelled)?;
    let features = keypoints
        .iter()
        .zip(descriptors)
        .map(|(keypoint, descriptor)| Feature {
            point: [
                (keypoint.point.0 as f64 + 0.5) * width as f64 / opw as f64 - 0.5,
                (keypoint.point.1 as f64 + 0.5) * height as f64 / oph as f64 - 0.5,
            ],
            descriptor: std::array::from_fn(|i| {
                u64::from_le_bytes(
                    descriptor.bytes()[i * 8..(i + 1) * 8]
                        .try_into()
                        .expect("eight-byte descriptor word"),
                )
            }),
        })
        .collect::<Vec<_>>();
    if features.len() < 24 {
        return Err(format!("Too few panorama features in {}", path.display()));
    }
    Ok(Source {
        path: path.to_path_buf(),
        spool,
        width,
        height,
        raw_width,
        raw_height,
        orientation: metadata.orientation,
        proxy_scale: (width as f64 / opw as f64).max(height as f64 / oph as f64),
        proxy: Proxy {
            width: opw,
            height: oph,
            rgb: oriented,
        },
        features,
        metadata,
        vignetting_corrected: devignette.is_some(),
    })
}

/// Develop's lens-profile precedence (embedded spline, else lensfun PA) at full
/// strength, as a gain over the radius normalized to the half-diagonal. Global
/// exposure gains cannot model radial falloff, which otherwise shows at seams.
fn vignetting_gain(path: &Path, width: usize, height: usize) -> Option<Box<dyn Fn(f32) -> f32>> {
    let exif = RawProcessor::new().extract_exif_metadata(path);
    let aspect = width as f64 / height.max(1) as f64;
    let (_, correction) = crate::lens_profile::resolve_for_source(path, &exif, aspect, None)?;
    if let Some(spline) = correction.embedded.and_then(|embedded| embedded.vignetting) {
        return Some(Box::new(move |radius| spline.at(radius)));
    }
    let pa = correction.vignetting?;
    Some(Box::new(move |radius| pa.gain(radius * radius)))
}

fn oriented_size(width: usize, height: usize, orientation: u16) -> (usize, usize) {
    if (5..=8).contains(&orientation) {
        (height, width)
    } else {
        (width, height)
    }
}

fn oriented_to_raw(p: Point, width: usize, height: usize, orientation: u16) -> Point {
    let w = width as f64 - 1.0;
    let h = height as f64 - 1.0;
    match orientation {
        2 => [w - p[0], p[1]],
        3 => [w - p[0], h - p[1]],
        4 => [p[0], h - p[1]],
        5 => [p[1], p[0]],
        6 => [p[1], h - p[0]],
        7 => [w - p[1], h - p[0]],
        8 => [w - p[1], p[0]],
        _ => p,
    }
}

fn bilinear(data: &[[f32; 3]], width: usize, height: usize, x: f64, y: f64) -> Option<[f32; 3]> {
    if !x.is_finite()
        || !y.is_finite()
        || x < 0.0
        || y < 0.0
        || x > width.saturating_sub(1) as f64
        || y > height.saturating_sub(1) as f64
    {
        return None;
    }
    let x0 = x as usize;
    let y0 = y as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = (x - x0 as f64) as f32;
    let fy = (y - y0 as f64) as f32;
    Some(std::array::from_fn(|c| {
        (data[y0 * width + x0][c] * (1.0 - fx) + data[y0 * width + x1][c] * fx) * (1.0 - fy)
            + (data[y1 * width + x0][c] * (1.0 - fx) + data[y1 * width + x1][c] * fx) * fy
    }))
}

struct ScratchDirectory {
    path: PathBuf,
    parent: PathBuf,
}
impl ScratchDirectory {
    fn new(parent: &Path) -> Result<Self, String> {
        let parent = parent
            .canonicalize()
            .map_err(|e| format!("Panorama scratch directory: {e}"))?;
        let path = parent.join(format!(".redlnx-panorama-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).map_err(|e| format!("Panorama scratch directory: {e}"))?;
        Ok(Self { path, parent })
    }
}
impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        // Only the unique directory created by this invocation is ever removed.
        if let Ok(resolved) = self.path.canonicalize()
            && resolved.parent() == Some(self.parent.as_path())
            && resolved
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with(".redlnx-panorama-"))
        {
            let _ = std::fs::remove_dir_all(&resolved);
        }
    }
}
