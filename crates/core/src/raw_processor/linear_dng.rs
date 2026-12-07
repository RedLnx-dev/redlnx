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

//! Streaming, camera-space RGB LinearRaw DNG, using rawler's existing TIFF writer.

use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::Path;

use image::{DynamicImage, Rgb, RgbImage};
use rawler::RawImage;
use rawler::decoders::{RawDecodeParams, RawMetadata, WellKnownIFD};
use rawler::dng::writer::DngWriter;
use rawler::formats::tiff::reader::{GenericTiffReader, TiffReader};
use rawler::formats::tiff::{Rational, SRational, Value};
use rawler::rawsource::RawSource;
use rawler::tags::{DngTag, ExifTag, TiffCommonTag};

const PANORAMA_PRIVATE_PREFIX: &[u8] = b"RedLnx\0PANO-v1\0";

pub(super) fn read_panorama_normalization_ev(path: &Path) -> Option<f32> {
    super::raw_cfa::read_generated_normalization_ev(path, PANORAMA_PRIVATE_PREFIX, Some(34892))
}

/// A RedLnx panorama: its stitched canvas is not any lens's image geometry.
pub fn is_generated_panorama(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dng"))
        && read_panorama_normalization_ev(path).is_some()
}

/// Borrowed sensor storage with a rebased active band. Demosaic callers retain
/// their kernel's halo and discard it afterwards; no full RGB source is needed.
pub fn raw_linear_band(
    frame: &super::RawLinearFrame,
    first_row: usize,
    rows: usize,
) -> Result<super::RawLinearFrame, String> {
    if rows == 0
        || first_row
            .checked_add(rows)
            .is_none_or(|end| end > frame.height)
    {
        return Err("Invalid RAW demosaic band".into());
    }
    let mut band = frame.clone();
    band.height = rows;
    band.crop_y += first_row;
    band.cfa = frame.cfa.as_ref().map(|cfa| cfa.shift(0, first_row));
    band.cfa_pattern = band.cfa.as_ref().map(|cfa| cfa.name.clone());
    Ok(band)
}

pub struct LinearDngMetadata {
    raw: RawImage,
    metadata: RawMetadata,
    calibration: Vec<(u16, Value)>,
    pub orientation: u16,
    /// Focal length in pixels of the unrotated active image, if EXIF supplies 35mm equivalence.
    pub focal_pixels: Option<f64>,
    pub focal_mm: Option<f32>,
}

impl LinearDngMetadata {
    pub fn camera_make(&self) -> &str {
        &self.raw.clean_make
    }
    pub fn camera_model(&self) -> &str {
        &self.raw.clean_model
    }

    pub fn wb_coeffs(&self) -> [f32; 4] {
        self.raw.wb_coeffs
    }

    pub fn camera_to_srgb(&self) -> [[f32; 3]; 3] {
        let xyz_to_cam = super::wb_color::build_xyz_to_cam_from_color_matrix(
            &self.raw.color_matrix,
            &self.raw.wb_coeffs,
        );
        let camera_to_xyz = super::wb_color::adapt_cam_to_xyz_to_d50(
            super::wb_color::invert_xyz_to_cam_3x3(&xyz_to_cam),
            &self.raw.wb_coeffs,
        );
        let xyz_to_srgb = [
            [3.133_856, -1.616_867, -0.490_615],
            [-0.978_768, 1.916_142, 0.033_454],
            [0.071_945, -0.228_991, 1.405_243],
        ];
        std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                (0..3)
                    .map(|k| xyz_to_srgb[r][k] * camera_to_xyz[k][c])
                    .sum()
            })
        })
    }
}

/// Reads calibration and capture EXIF without retaining another full sensor plane.
pub fn read_linear_dng_metadata(path: &Path) -> Result<LinearDngMetadata, String> {
    let source = RawSource::new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let mut raw = decoder
        .raw_image(&source, &params, true)
        .map_err(|e| e.to_string())?;
    raw.data = rawler::RawImageData::Float(Vec::new());
    let mut metadata = decoder
        .raw_metadata(&source, &params)
        .map_err(|e| e.to_string())?;
    if raw.color_matrix.is_empty()
        || raw.wb_coeffs[..3]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err(
            "Panorama source has no valid camera color calibration or white balance".into(),
        );
    }
    let orientation = raw.orientation.to_u16().max(1);
    let focal_mm = metadata
        .exif
        .focal_length
        .filter(|v| v.d != 0)
        .map(|v| v.as_f32());
    let mut equivalent = None;
    let mut calibration = Vec::new();
    // Geometry-dependent opcodes, crop, CFA, noise and black calibration are left
    // out: they do not describe the demosaiced, reprojected panorama.
    for kind in [WellKnownIFD::Root, WellKnownIFD::Raw, WellKnownIFD::Exif] {
        if let Some(ifd) = decoder.ifd(kind).map_err(|e| e.to_string())? {
            // The band demosaic path cannot apply later, geometry-dependent DNG corrections.
            for tag in [51009_u16, 51022] {
                if let Some(entry) = ifd.get_entry(tag) {
                    let empty = matches!(&entry.value,
                        Value::Byte(bytes) | Value::Undefined(bytes) if bytes.as_slice() == [0, 0, 0, 0]);
                    if !empty {
                        return Err(format!(
                            "Panorama cannot preserve source correction tag {tag}: {}",
                            path.display()
                        ));
                    }
                }
            }
            if let Some(entry) = ifd.get_entry(41989_u16) {
                let mm = entry.force_u32(0);
                if mm > 0 {
                    equivalent = Some(f64::from(mm));
                }
            }
            for tag in [
                50721_u16, 50722, 50723, 50724, 50725, 50726, 50727, 50728, 50729, 50730, 50731,
                50732, 50734, 50735, 50737, 50738, 50739, 50778, 50779, 50931, 50932, 50934, 50936,
                50937, 50938, 50939, 50940, 50941, 50964, 50965, 50981, 50982, 51107, 51108, 51109,
                51110,
            ] {
                if let Some(entry) = ifd.get_entry(tag) {
                    calibration.push((tag, entry.value.clone()));
                }
            }
        }
    }
    let crop = raw.crop_area.or(raw.active_area);
    let diagonal = crop.map_or_else(
        || (raw.width as f64).hypot(raw.height as f64),
        |r| (r.d.w as f64).hypot(r.d.h as f64),
    );
    // NEF and several other TIFF decoders do not implement `ifd(Exif)`.
    if equivalent.is_none()
        && source.buf().len() >= 4
        && GenericTiffReader::is_tiff(source.buf())
        && let Ok(tiff) = GenericTiffReader::new(&mut source.reader(), 0, 0, Some(4), &[])
    {
        equivalent = tiff
            .find_first_ifd_with_tag(41989_u16)
            .and_then(|ifd| ifd.get_entry(41989_u16))
            .map(|entry| entry.force_u32(0))
            .filter(|v| *v > 0)
            .map(f64::from);
    }
    let focal_pixels = equivalent.map(|f| diagonal * f / 36_f64.hypot(24.0));
    metadata.unique_image_id = None;
    metadata.exif.orientation = Some(1);
    Ok(LinearDngMetadata {
        raw,
        metadata,
        calibration,
        orientation,
        focal_pixels,
        focal_mm,
    })
}

pub fn encode_camera_preview(
    rgb: &[[f32; 3]],
    width: usize,
    height: usize,
    matrix: [[f32; 3]; 3],
) -> Result<DynamicImage, String> {
    if rgb.len()
        != width
            .checked_mul(height)
            .ok_or("Preview dimensions overflow")?
    {
        return Err("Invalid panorama preview sample count".into());
    }
    let mut image = RgbImage::new(width as u32, height as u32);
    for (pixel, camera) in image.pixels_mut().zip(rgb) {
        let linear: [f32; 3] = std::array::from_fn(|r| {
            (0..3)
                .map(|c| matrix[r][c] * camera[c])
                .sum::<f32>()
                .max(0.0)
        });
        let luminance = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
        // A bounded display-only shoulder leaves the scene-linear DNG unchanged.
        let shoulder = 1.0 / (1.0 + luminance.max(0.0));
        *pixel =
            Rgb(linear
                .map(|v| (redlnx_common::utils::srgb_encode(v * shoulder) * 255.0).round() as u8));
    }
    Ok(DynamicImage::ImageRgb8(image))
}

pub type LinearDngStrip<'a> = dyn FnMut(usize, usize, &mut [f32]) -> Result<(), String> + 'a;

/// Supplies one bounded interleaved camera-RGB strip at a time. Extended white
/// preserves compensated highlights; the generated marker restores its scale
/// through existing native decode compensation and standard BaselineExposure.
/// Cancellation or errors remove only the exclusively created output file.
#[allow(clippy::too_many_arguments)]
pub fn write_linear_dng(
    reference: &LinearDngMetadata,
    width: usize,
    height: usize,
    white_level: u32,
    preview: &DynamicImage,
    path: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
    strip: &mut LinearDngStrip<'_>,
) -> Result<(), String> {
    let pixels = width
        .checked_mul(height)
        .ok_or("Panorama DNG dimensions overflow")?;
    if white_level == 0
        || white_level > 131_072
        || width == 0
        || height == 0
        || width > u16::MAX as usize
        || height > u16::MAX as usize
        || pixels as u64 * 12 + 16_777_216 >= u32::MAX as u64
    {
        return Err("Panorama dimensions exceed the supported classic TIFF DNG container".into());
    }
    check_cancelled(cancelled)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("Cannot create panorama output {}: {e}", path.display()))?;
    let outcome = (|| -> Result<(), String> {
        let mut stream = BufWriter::with_capacity(1_048_576, file);
        let mut writer = DngWriter::new(&mut stream, [1, 4, 0, 0]).map_err(|e| e.to_string())?;
        writer
            .load_base_tags(&reference.raw)
            .map_err(|e| e.to_string())?;
        writer
            .load_metadata(&reference.metadata)
            .map_err(|e| e.to_string())?;
        let wb = &reference.raw.wb_coeffs;
        let green = wb[1];
        writer.as_shot_neutral(std::array::from_fn::<_, 3, _>(|c| {
            Rational::new(((green / wb[c]) * 1_000_000.0).round() as u32, 1_000_000)
        }));
        let mut matrices: Vec<_> = reference.raw.color_matrix.iter().collect();
        matrices.sort_by_key(|(illuminant, _)| u16::from(**illuminant));
        for (slot, (illuminant, matrix)) in matrices.into_iter().take(2).enumerate() {
            let values: Vec<_> = matrix
                .iter()
                .take(9)
                .map(|v| SRational::new((*v * 1_000_000.0).round() as i32, 1_000_000))
                .collect();
            writer.color_matrix(slot + 1, *illuminant, values);
        }
        for (tag, value) in &reference.calibration {
            writer.root_ifd_mut().add_untyped_tag(*tag, value.clone());
        }
        // Do not copy EXIF pixel dimensions or orientation from a single source.
        writer.exif_ifd_mut().add_untyped_tag(40962, width as u32);
        writer.exif_ifd_mut().add_untyped_tag(40963, height as u32);
        let root = writer.root_ifd_mut();
        root.add_tag(TiffCommonTag::Software, "RedLnx Panorama v1");
        let normalization_ev = (white_level as f32).log2();
        let baseline_ev = reference
            .calibration
            .iter()
            .rev()
            .find(|(tag, _)| *tag == 50730)
            .map_or(0.0, |(_, value)| value.force_f32(0));
        root.add_tag(
            DngTag::BaselineExposure,
            SRational::new(
                ((baseline_ev + normalization_ev) * 1_000_000.0).round() as i32,
                1_000_000,
            ),
        );
        let mut private_data = PANORAMA_PRIVATE_PREFIX.to_vec();
        private_data.extend_from_slice(&normalization_ev.to_le_bytes());
        root.add_tag(DngTag::DNGPrivateData, Value::Byte(private_data));
        root.add_tag(TiffCommonTag::Orientation, 1_u16);
        root.add_tag(TiffCommonTag::NewSubFileType, 0_u32);
        root.add_tag(TiffCommonTag::ImageWidth, width as u32);
        root.add_tag(TiffCommonTag::ImageLength, height as u32);
        root.add_tag(TiffCommonTag::BitsPerSample, [32_u16, 32, 32]);
        root.add_tag(TiffCommonTag::SampleFormat, [3_u16, 3, 3]);
        root.add_tag(TiffCommonTag::SamplesPerPixel, 3_u16);
        root.add_tag(TiffCommonTag::Compression, 1_u16);
        root.add_tag(TiffCommonTag::PhotometricInt, 34892_u16);
        root.add_tag(ExifTag::PlanarConfiguration, 1_u16);
        root.add_tag(DngTag::BlackLevelRepeatDim, [1_u16, 1]);
        root.add_tag(DngTag::BlackLevel, [0_u16, 0, 0]);
        root.add_tag(DngTag::WhiteLevel, [white_level, white_level, white_level]);
        root.add_tag(DngTag::ActiveArea, [0_u32, 0, height as u32, width as u32]);
        root.add_tag(DngTag::DefaultCropOrigin, [0_u32, 0]);
        root.add_tag(DngTag::DefaultCropSize, [width as u32, height as u32]);
        root.add_tag(
            DngTag::DefaultScale,
            [Rational::new(1, 1), Rational::new(1, 1)],
        );
        root.add_tag(DngTag::BestQualityScale, Rational::new(1, 1));
        const ROWS: usize = 32;
        root.add_tag(TiffCommonTag::RowsPerStrip, ROWS as u32);
        let mut offsets = Vec::new();
        let mut lengths = Vec::new();
        let mut data = vec![0_f32; width * ROWS * 3];
        let mut bytes = vec![0_u8; width * ROWS * 12];
        for y in (0..height).step_by(ROWS) {
            check_cancelled(cancelled)?;
            let rows = ROWS.min(height - y);
            let count = width * rows * 3;
            strip(y, rows, &mut data[..count])?;
            for (value, encoded) in data[..count].iter().zip(bytes.as_chunks_mut::<4>().0) {
                if !value.is_finite() || !(0.0..=white_level as f32).contains(value) {
                    return Err("Panorama writer received nonfinite or out-of-white samples".into());
                }
                *encoded = value.to_le_bytes();
            }
            offsets.push(
                writer
                    .dng
                    .write_data(&bytes[..count * 4])
                    .map_err(|e| e.to_string())?,
            );
            lengths.push((count * 4) as u32);
            progress((y + rows) as f32 / height as f32);
        }
        writer
            .root_ifd_mut()
            .add_tag(TiffCommonTag::StripOffsets, offsets.as_slice());
        writer
            .root_ifd_mut()
            .add_tag(TiffCommonTag::StripByteCounts, lengths.as_slice());
        let mut embedded = writer.subframe(1);
        embedded.preview(preview, 0.92).map_err(|e| e.to_string())?;
        embedded
            .ifd_mut()
            .add_tag(TiffCommonTag::Orientation, 1_u16);
        embedded.finalize().map_err(|e| e.to_string())?;
        check_cancelled(cancelled)?;
        writer.close().map_err(|e| e.to_string())?;
        stream.flush().map_err(|e| e.to_string())?;
        stream.get_ref().sync_all().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if outcome.is_err() {
        let _ = std::fs::remove_file(path);
    }
    outcome
}

pub fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Panorama merge cancelled".into())
    } else {
        Ok(())
    }
}
