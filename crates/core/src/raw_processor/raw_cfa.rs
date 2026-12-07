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

//! Undeveloped Bayer samples and a lossless IEEE-float CFA DNG container.
//!
//! The float container follows darktable's dt_imageio_dng_write_float contract;
//! encoding and metadata serialization use the existing rawler dependency.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use image::{DynamicImage, Rgb, RgbImage};
use rawler::decoders::{RawDecodeParams, RawMetadata, WellKnownIFD};
use rawler::dng::writer::DngWriter;
use rawler::dng::{CropMode, DngCompression, DngPhotometricConversion};
use rawler::formats::tiff::{SRational, Value};
use rawler::imgop::{Dim2, Point, Rect};
use rawler::rawimage::{BlackLevel, RawPhotometricInterpretation, WhiteLevel};
use rawler::rawsource::RawSource;
use rawler::tags::{DngTag, TiffCommonTag};
use rawler::{RawImage, RawImageData};
use serde::Serialize;

const HDR_PRIVATE_PREFIX: &[u8] = b"RedLnx\0HDR-v1\0";

#[derive(Clone, Debug, Serialize)]
pub struct CfaCapture {
    pub exposure_seconds: f64,
    pub aperture: f32,
    pub iso: u32,
    pub camera_make: String,
    pub camera_model: String,
    pub camera_serial: Option<String>,
    pub orientation: u16,
}

/// `data` and `pattern` share the full sensor origin, before any develop edits.
pub struct RawCfaFrame {
    pub width: usize,
    pub height: usize,
    pub pattern: [u8; 4],
    /// Left, top, right, bottom in full-sensor coordinates.
    pub active_area: [usize; 4],
    pub data: Vec<f32>,
    pub capture: CfaCapture,
    raw: RawImage,
    metadata: RawMetadata,
    calibration: Vec<(u16, Value)>,
}

fn capture(metadata: &RawMetadata) -> Result<CfaCapture, String> {
    let exposure = metadata
        .exif
        .exposure_time
        .as_ref()
        .filter(|v| v.d != 0)
        .map(|v| f64::from(v.n) / f64::from(v.d))
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or("HDR source has no valid exposure time")?;
    let aperture = metadata
        .exif
        .fnumber
        .as_ref()
        .filter(|v| v.d != 0)
        .map(|v| v.as_f32())
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or("HDR source has no valid aperture")?;
    let iso = metadata
        .exif
        .iso_speed
        .or(metadata.exif.iso_speed_ratings.map(u32::from))
        .filter(|v| *v > 0)
        .ok_or("HDR source has no valid ISO")?;
    Ok(CfaCapture {
        exposure_seconds: exposure,
        aperture,
        iso,
        camera_make: metadata.make.clone(),
        camera_model: metadata.model.clone(),
        camera_serial: metadata.exif.serial_number.clone(),
        orientation: metadata.exif.orientation.unwrap_or(1),
    })
}

pub fn read_capture(path: &Path) -> Result<CfaCapture, String> {
    let source = RawSource::new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
    let metadata = decoder
        .raw_metadata(&source, &RawDecodeParams::default())
        .map_err(|e| e.to_string())?;
    capture(&metadata)
}

/// Decode one source at a time; cancellation is observed before/after the
/// decoder (which has no interrupt hook), and every normalization row.
pub fn decode_cfa(path: &Path, cancelled: &dyn Fn() -> bool) -> Result<RawCfaFrame, String> {
    check_cancelled(cancelled)?;
    let source = RawSource::new(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
    let params = RawDecodeParams::default();
    let mut metadata = decoder
        .raw_metadata(&source, &params)
        .map_err(|e| e.to_string())?;
    let capture = capture(&metadata)?;
    let mut calibration = Vec::new();
    // These tags are independent of geometry and of the original pixel encoding.
    let retained = [
        50708, 50709, 50721, 50722, 50723, 50724, 50725, 50726, 50727, 50728, 50729, 50730, 50731,
        50732, 50733, 50734, 50735, 50737, 50738, 50739, 50778, 50779, 50879, 50931, 50932, 50934,
        50936, 50937, 50938, 50939, 50940, 50941, 50942, 50964, 50965, 50981, 50982, 51107, 51108,
        51109, 51110,
    ];
    for kind in [WellKnownIFD::Root, WellKnownIFD::Raw] {
        if let Some(ifd) = decoder.ifd(kind).map_err(|e| e.to_string())? {
            for tag in [51008_u16, 51009, 51022, 50715, 50716] {
                if let Some(entry) = ifd.get_entry(tag) {
                    // Empty opcode lists contain only the big-endian count.
                    let empty_opcode = tag >= 51000
                        && matches!(&entry.value,
                        Value::Byte(bytes) | Value::Undefined(bytes) if bytes.as_slice() == [0, 0, 0, 0]);
                    if !empty_opcode {
                        return Err(format!(
                            "HDR cannot preserve source correction tag {tag}; source is unsupported"
                        ));
                    }
                }
            }
            for tag in retained {
                if let Some(entry) = ifd.get_entry(tag) {
                    calibration.push((tag, entry.value.clone()));
                }
            }
        }
    }
    let mut raw = decoder
        .raw_image(&source, &params, false)
        .map_err(|e| e.to_string())?;
    check_cancelled(cancelled)?;
    if matches!(&raw.data, RawImageData::Float(_)) {
        return Err(
            "HDR merging already merged or floating-point DNG sources is unsupported".into(),
        );
    }
    let pattern = match &raw.photometric {
        RawPhotometricInterpretation::Cfa(config)
            if raw.cpp == 1
                && config.cfa.width == 2
                && config.cfa.height == 2
                && config.cfa.is_rgb() =>
        {
            let p = config.cfa.flat_pattern();
            [p[0], p[1], p[2], p[3]]
        }
        _ => {
            return Err(
                "HDR requires Bayer CFA RAW sources; linear RGB and X-Trans are unsupported".into(),
            );
        }
    };
    if pattern.iter().filter(|&&v| v == 0).count() != 1
        || pattern.iter().filter(|&&v| v == 1).count() != 2
        || pattern.iter().filter(|&&v| v == 2).count() != 1
    {
        return Err("HDR requires a standard RGB Bayer pattern".into());
    }
    if raw.width < 32 || raw.height < 32 || raw.fuji_rotation_width.is_some() {
        return Err("HDR source has unsupported sensor geometry".into());
    }
    if raw.color_matrix.is_empty()
        || raw.wb_coeffs[..3]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0)
    {
        return Err("HDR source has no valid camera color calibration or white balance".into());
    }
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let quirks = super::maker_quirks::MakerQuirks::resolve(
        path,
        &ext,
        &raw.clean_make,
        true,
        &raw.whitelevel.0,
    );
    if quirks.raw_exposure_bias_ev.is_some() || quirks.highlight_preservation_ev.is_some() {
        return Err("HDR source uses an unsupported capture exposure mode".into());
    }
    if let Some(white) = quirks.white_level_override {
        raw.whitelevel.0 = white;
    }
    if raw.blacklevel.cpp != 1
        || !matches!(
            (raw.blacklevel.width, raw.blacklevel.height),
            (1, 1) | (2, 2)
        )
        || raw.blacklevel.levels.len() != raw.blacklevel.width * raw.blacklevel.height
        || !matches!(raw.whitelevel.0.len(), 1 | 4)
    {
        return Err("HDR source has unsupported spatial black/white calibration".into());
    }
    let blacks = raw.blacklevel.as_bayer_array();
    let whites = raw.whitelevel.as_bayer_array();
    if blacks
        .iter()
        .zip(whites)
        .any(|(b, w)| !b.is_finite() || w <= *b)
    {
        return Err("HDR source has invalid black/white levels".into());
    }
    let raw_data = std::mem::replace(&mut raw.data, RawImageData::Float(Vec::new()));
    let mut data = match raw_data {
        RawImageData::Float(data) => data,
        RawImageData::Integer(data) => data.into_iter().map(f32::from).collect(),
    };
    if data.len()
        != raw
            .width
            .checked_mul(raw.height)
            .ok_or("HDR source dimensions overflow")?
    {
        return Err("HDR source has an invalid CFA sample count".into());
    }
    for (y, row) in data.chunks_mut(raw.width).enumerate() {
        check_cancelled(cancelled)?;
        for (x, sample) in row.iter_mut().enumerate() {
            let phase = (y % 2) * 2 + x % 2;
            *sample = (*sample - blacks[phase]).max(0.0) / (whites[phase] - blacks[phase]);
            if !sample.is_finite() {
                return Err("HDR source contains nonfinite CFA samples".into());
            }
        }
    }
    let full = Rect::new(Point::new(0, 0), Dim2::new(raw.width, raw.height));
    let active = raw.active_area.unwrap_or(full);
    let active_area = [
        active.p.x,
        active.p.y,
        active.p.x + active.d.w,
        active.p.y + active.d.h,
    ];
    if active.d.w == 0
        || active.d.h == 0
        || active_area[2] > raw.width
        || active_area[3] > raw.height
    {
        return Err("HDR source has an invalid active area".into());
    }
    // Identity belongs to the derived file, not to the reference capture.
    metadata.unique_image_id = None;
    metadata.exif.orientation = Some(raw.orientation.to_u16().max(1));
    raw.dng_tags.clear();
    Ok(RawCfaFrame {
        width: raw.width,
        height: raw.height,
        pattern,
        active_area,
        data,
        capture,
        raw,
        metadata,
        calibration,
    })
}

fn merged_preview(
    reference: &RawCfaFrame,
    data: &[f32],
    area: [usize; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<DynamicImage, String> {
    let [left, top, right, bottom] = area;
    let (sw, sh) = (right - left, bottom - top);
    let longest = sw.max(sh);
    let preview_long = (longest / 2).min(1024);
    let width = (sw * preview_long / longest).max(1);
    let height = (sh * preview_long / longest).max(1);
    let xyz_to_cam = super::wb_color::build_xyz_to_cam_from_color_matrix(
        &reference.raw.color_matrix,
        &reference.raw.wb_coeffs,
    );
    let matrix = super::wb_color::adapt_cam_to_xyz_to_d50(
        super::wb_color::invert_xyz_to_cam_3x3(&xyz_to_cam),
        &reference.raw.wb_coeffs,
    );
    if matrix.iter().flatten().any(|v| !v.is_finite()) {
        return Err("HDR source color matrix is singular".into());
    }
    // D50 PCS XYZ to linear sRGB, with the standard Bradford white adaptation.
    let xyz_to_srgb = [
        [3.133_856, -1.616_867, -0.490_615],
        [-0.978_768, 1.916_142, 0.033_454],
        [0.071_945, -0.228_991, 1.405_243],
    ];
    let camera_to_srgb: [[f32; 3]; 3] = std::array::from_fn(|r| {
        std::array::from_fn(|c| (0..3).map(|k| xyz_to_srgb[r][k] * matrix[k][c]).sum())
    });
    let mut image = RgbImage::new(width as u32, height as u32);
    for y in 0..height {
        check_cancelled(cancelled)?;
        let y0 = ((top + y * sh / height) + 1) & !1;
        let y1 = (top + (y + 1) * sh / height).min(bottom - 1);
        for x in 0..width {
            let x0 = ((left + x * sw / width) + 1) & !1;
            let x1 = (left + (x + 1) * sw / width).min(right - 1);
            let mut camera = [0_f32; 3];
            let mut counts = [0_u32; 3];
            for yy in (y0..y1).step_by(2) {
                for xx in (x0..x1).step_by(2) {
                    for phase in 0..4 {
                        let color = reference.pattern[phase] as usize;
                        camera[color] += data[(yy + phase / 2) * reference.width + xx + phase % 2];
                        counts[color] += 1;
                    }
                }
            }
            for c in 0..3 {
                camera[c] /= counts[c].max(1) as f32;
            }
            let luminance: f32 = (0..3).map(|c| matrix[1][c] * camera[c]).sum();
            let gain = 1.0 / (1.0 + luminance.max(0.0));
            let rgb = std::array::from_fn(|r| {
                let linear: f32 = (0..3)
                    .map(|c| camera_to_srgb[r][c] * camera[c])
                    .sum::<f32>()
                    .max(0.0)
                    * gain;
                (redlnx_common::utils::srgb_encode(linear) * 255.0).round() as u8
            });
            image.put_pixel(x as u32, y as u32, Rgb(rgb));
        }
    }
    Ok(DynamicImage::ImageRgb8(image))
}

/// The CFA period of `path`, 2 for Bayer and 6 for X-Trans, from the decoder's
/// metadata pass: no sample is decoded.
pub fn cfa_width(path: &Path) -> Option<usize> {
    let source = RawSource::new_for_metadata(path).ok()?;
    let decoder = rawler::get_decoder(&source).ok()?;
    let image = decoder
        .raw_image(&source, &RawDecodeParams::default(), true)
        .ok()?;
    match image.photometric {
        RawPhotometricInterpretation::Cfa(config) => Some(config.cfa.width),
        _ => None,
    }
}

pub fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("HDR merge cancelled".into())
    } else {
        Ok(())
    }
}

/// Only our float container carries this normalization offset. Ordinary DNG
/// BaselineExposure semantics stay untouched, including explicit DCP rendering.
pub(super) fn read_hdr_normalization_ev(path: &Path) -> Option<f32> {
    read_generated_normalization_ev(path, HDR_PRIVATE_PREFIX, None)
}

pub(super) fn read_generated_normalization_ev(
    path: &Path,
    prefix: &[u8],
    photometric: Option<u32>,
) -> Option<f32> {
    let source = RawSource::new_for_metadata(path).ok()?;
    let decoder = rawler::get_decoder(&source).ok()?;
    let ifd = decoder.ifd(WellKnownIFD::Root).ok()??;
    let value = &ifd.get_entry(DngTag::DNGPrivateData)?.value;
    let bytes = match value {
        Value::Byte(bytes) | Value::Undefined(bytes) => bytes,
        _ => return None,
    };
    if bytes.len() != prefix.len() + 4 || !bytes.starts_with(prefix) {
        return None;
    }
    if ifd.get_entry(TiffCommonTag::SampleFormat)?.force_u32(0) != 3
        || ifd.get_entry(TiffCommonTag::BitsPerSample)?.force_u32(0) != 32
        || photometric.is_some_and(|expected| {
            ifd.get_entry(TiffCommonTag::PhotometricInt)
                .is_none_or(|entry| entry.force_u32(0) != expected)
        })
    {
        return None;
    }
    let ev = f32::from_le_bytes(bytes[prefix.len()..].try_into().ok()?);
    let white = ifd.get_entry(DngTag::WhiteLevel)?.force_u32(0);
    (ev.is_finite()
        && (0.0..=17.0).contains(&ev)
        && white > 0
        && ((white as f32).log2() - ev).abs() < 1e-5)
        .then_some(ev)
}

struct InterruptibleWriter<'a> {
    output: BufWriter<File>,
    cancelled: &'a dyn Fn() -> bool,
    progress: &'a mut dyn FnMut(f32),
    bytes: u64,
    next_check: u64,
    image_bytes: u64,
}

impl Write for InterruptibleWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.bytes >= self.next_check {
            if (self.cancelled)() {
                return Err(io::Error::other("HDR merge cancelled"));
            }
            (self.progress)((self.bytes as f32 / self.image_bytes as f32).min(0.99));
            self.next_check = self.bytes.saturating_add(65_536);
        }
        let written = self.output.write(bytes)?;
        self.bytes += written as u64;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

impl Seek for InterruptibleWriter<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.output.seek(position)
    }
}

/// The output is exclusively created. Any failed or cancelled write closes and
/// removes only that newly created file, leaving existing files untouched.
pub fn write_float_dng(
    reference: &RawCfaFrame,
    data: Vec<f32>,
    active_area: [usize; 4],
    white_level: u32,
    path: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    check_cancelled(cancelled)?;
    let [left, top, right, bottom] = active_area;
    let pixels = reference
        .width
        .checked_mul(reference.height)
        .ok_or("DNG dimensions overflow")?;
    if white_level == 0
        || data.len() != pixels
        || left >= right
        || top >= bottom
        || right > reference.width
        || bottom > reference.height
        || reference.width > u16::MAX as usize
        || reference.height > u16::MAX as usize
        || pixels as u64 * 4 + 16_777_216 >= u32::MAX as u64
    {
        return Err("HDR DNG dimensions exceed the supported classic TIFF container".into());
    }
    let preview = merged_preview(reference, &data, active_area, cancelled)?;
    let mut raw = reference.raw.clone();
    raw.data = RawImageData::Float(data);
    raw.bps = 32;
    raw.blacklevel = BlackLevel::zero(1, 1, 1);
    // Native CFA access clamps to [0,1]. An extended white level keeps every
    // recovered highlight in that range after decode, without quantizing floats.
    raw.whitelevel = WhiteLevel::new(vec![white_level]);
    raw.blackareas.clear();
    let strip_threshold = std::env::var("RAWLER_DNG_MULTISTRIP_THRESHOLD")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    let rows_per_strip = if raw.height > strip_threshold {
        std::env::var("RAWLER_DNG_ROWS_PER_STRIP")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(256)
    } else {
        raw.height
    };
    if rows_per_strip == 0 || rows_per_strip > u32::MAX as usize {
        return Err("invalid RAWLER_DNG_ROWS_PER_STRIP".into());
    }
    raw.active_area = Some(Rect::new(
        Point::new(left, top),
        Dim2::new(right - left, bottom - top),
    ));
    if let Some(crop) = raw.crop_area {
        let x = crop.p.x.max(left);
        let y = crop.p.y.max(top);
        let r = (crop.p.x + crop.d.w).min(right);
        let b = (crop.p.y + crop.d.h).min(bottom);
        raw.crop_area =
            (x < r && y < b).then(|| Rect::new(Point::new(x, y), Dim2::new(r - x, b - y)));
    }
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("cannot create HDR output {}: {e}", path.display()))?;
    let outcome = (|| -> Result<(), String> {
        let mut stream = InterruptibleWriter {
            output: BufWriter::with_capacity(262_144, file),
            cancelled,
            progress,
            bytes: 0,
            next_check: 0,
            image_bytes: pixels as u64 * 4,
        };
        let mut writer = DngWriter::new(&mut stream, [1, 4, 0, 0]).map_err(|e| e.to_string())?;
        writer.load_base_tags(&raw).map_err(|e| e.to_string())?;
        writer
            .load_metadata(&reference.metadata)
            .map_err(|e| e.to_string())?;
        let mut frame = writer.subframe_on_root(0);
        frame
            .raw_image(
                &raw,
                CropMode::Best,
                DngCompression::Uncompressed,
                DngPhotometricConversion::Original,
                1,
            )
            .map_err(|e| e.to_string())?;
        // rawler writes one RowsPerStrip value for every strip; TIFF requires
        // this tag to have a scalar count even when the last strip is shorter.
        frame
            .ifd_mut()
            .add_tag(TiffCommonTag::RowsPerStrip, rows_per_strip as u32);
        frame.finalize().map_err(|e| e.to_string())?;
        let mut embedded = writer.subframe(1);
        embedded
            .preview(&preview, 0.90)
            .map_err(|e| e.to_string())?;
        embedded.ifd_mut().add_tag(
            TiffCommonTag::Orientation,
            reference.metadata.exif.orientation.unwrap_or(1),
        );
        embedded.finalize().map_err(|e| e.to_string())?;
        for (tag, value) in &reference.calibration {
            writer.root_ifd_mut().add_untyped_tag(*tag, value.clone());
        }
        let source_ev = reference
            .calibration
            .iter()
            .rev()
            .find(|(tag, _)| *tag == 50730)
            .map_or(0.0, |(_, value)| value.force_f32(0));
        let baseline_ev = source_ev + (white_level as f32).log2();
        writer.root_ifd_mut().add_tag(
            DngTag::BaselineExposure,
            SRational::new((baseline_ev * 1_000_000.0).round() as i32, 1_000_000),
        );
        let mut private_data = HDR_PRIVATE_PREFIX.to_vec();
        private_data.extend_from_slice(&(white_level as f32).log2().to_le_bytes());
        writer
            .root_ifd_mut()
            .add_tag(DngTag::DNGPrivateData, Value::Byte(private_data));
        writer
            .root_ifd_mut()
            .add_tag(TiffCommonTag::Software, "RedLnx HDR");
        writer
            .root_ifd_mut()
            .add_tag(DngTag::DNGVersion, [1_u8, 4, 0, 0]);
        // Avoid stale profile identifiers/digests and source sidecar edits.
        writer.root_ifd_mut().remove_tag(DngTag::RawDataUniqueID);
        writer.close().map_err(|e| e.to_string())?;
        stream.flush().map_err(|e| e.to_string())?;
        stream
            .output
            .get_ref()
            .sync_all()
            .map_err(|e| e.to_string())?;
        check_cancelled(cancelled)?;
        (stream.progress)(1.0);
        Ok(())
    })();
    if let Err(error) = outcome {
        if let Err(cleanup) = std::fs::remove_file(path) {
            return Err(format!(
                "{error}; cannot remove incomplete HDR output {}: {cleanup}",
                path.display()
            ));
        }
        return Err(error);
    }
    Ok(())
}
