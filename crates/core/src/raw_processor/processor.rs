#![allow(unused_imports)]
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

//! Split from raw_processor.rs for maintainability (behaviour/API-neutral).

use super::*;
use image::{GrayImage, Luma};
use palette::{FromColor, Lab, Lch, Srgb, Xyz};
use redlnx_common::{
    ColorDistribution, ExifMetadata, ExposureMetrics, FocusMetrics, HistogramData, ImageDimensions,
    ImageFeatures, SceneType,
};
use std::path::Path;

/// How much of a raw the tag-string recovery reads for the preview APP1.
const EMBEDDED_EXIF_HEAD_BYTES: u64 = 256 * 1024;

/// rawler skips the Linear Raw black/white correction when the two level
/// lists differ in length (a `BlackLevelRepeatDim` cell against one white per
/// component), leaving unscaled integer samples. Both become one level per
/// component; the cell average is exact for the uniform cells DNGs write.
fn align_linear_levels(raw: &mut rawler::RawImage) {
    let cpp = raw.cpp;
    let black = raw.blacklevel.as_vec();
    if black.len() != cpp && black.len().is_multiple_of(cpp) {
        let cells = (black.len() / cpp) as f32;
        let levels: Vec<rawler::formats::tiff::Rational> = (0..cpp)
            .map(|c| {
                let mean = black.iter().skip(c).step_by(cpp).sum::<f32>() / cells;
                rawler::formats::tiff::Rational::new_f32(mean, 1000)
            })
            .collect();
        raw.blacklevel = rawler::rawimage::BlackLevel::new(&levels, 1, 1, cpp);
    }
    if raw.whitelevel.0.len() == 1 && cpp > 1 {
        raw.whitelevel.0 = vec![raw.whitelevel.0[0]; cpp];
    }
}

/// Linear sRGB to XYZ, Bradford-adapted to D50 (Lindbloom); each row sums to
/// the D50 white, so equal camera channels map to a neutral.
const MONOCHROME_CAM_TO_XYZ_D50: [[f32; 4]; 3] = [
    [0.436_074_7, 0.385_064_9, 0.143_080_4, 0.0],
    [0.222_504_5, 0.716_878_6, 0.060_616_9, 0.0],
    [0.013_932_2, 0.097_104_5, 0.714_173_3, 0.0],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExifExtractionSource {
    /// Stable diagnostic key for the primary EXIF link, now read natively.
    KamadakExif,
    RawlerFallback,
    Missing,
    #[default]
    NotAttempted,
}

impl ExifExtractionSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::KamadakExif => "kamadak-exif",
            Self::RawlerFallback => "rawler",
            Self::Missing => "missing",
            Self::NotAttempted => "not-attempted",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ExifExtractionDiagnostics {
    pub metadata: ExifMetadata,
    pub source: ExifExtractionSource,
    pub primary_error: Option<String>,
    pub fallback_error: Option<String>,
    /// Field names filled by the third chain link (embedded-JPEG reader) that
    /// the primary reader (native EXIF or rawler) left empty. Empty when no
    /// recovery ran or nothing was recovered. `raw_tags+N` denotes N tag keys
    /// merged in.
    pub recovered_from_embedded: Vec<String>,
}

impl ExifExtractionDiagnostics {
    pub fn has_any_data(&self) -> bool {
        self.metadata.has_any_data()
    }

    pub fn has_shooting_data(&self) -> bool {
        self.metadata.has_shooting_data()
    }

    pub fn present_field_count(&self) -> usize {
        self.metadata.present_field_count()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RawLinearWbEstimate {
    pub(crate) estimated_cct: u32,
    pub(crate) legacy_model_cct: u32,
    pub(crate) shades_of_gray_cct: u32,
    pub(crate) shades_of_gray_tint: f32,
    pub(crate) shades_of_gray_confidence: f32,
    pub(crate) gray_edge_cct: u32,
    pub(crate) gray_edge_tint: f32,
    pub(crate) gray_edge_confidence: f32,
    pub(crate) neutral_patch_cct: u32,
    pub(crate) neutral_patch_tint: f32,
    pub(crate) neutral_patch_confidence: f32,
    pub(crate) neutral_patch_count: u32,
    /// CCT of the camera's own AWB coefficients through its colour matrix.
    pub(crate) camera_neutral_cct: u32,
    pub(crate) camera_neutral_tint: f32,
    pub(crate) camera_neutral_confidence: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct RgbSampleGrid {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) pixels: Vec<[f32; 3]>,
}

pub(crate) const RAW_LINEAR_CLIP_THRESHOLD: f32 = 0.98;
pub(crate) const RAW_LINEAR_DARK_THRESHOLD: f32 = 0.04;
pub(crate) const RAW_LINEAR_SATURATION_THRESHOLD: f32 = 0.35;
pub(crate) const RAW_LINEAR_NEUTRAL_DELTA_THRESHOLD: f32 = 0.055;
pub(crate) const RAW_LINEAR_EDGE_MIN_ENERGY: f32 = 0.0;

/// Try the robust preview decoder chain when `rawler::extract_preview_pixels`
/// fails. Each step logs whether it produced an image so the cause of a
/// silent skip is recoverable from logs.
pub(crate) fn recover_raw_image_via_fallbacks(
    path: &std::path::Path,
) -> Option<image::DynamicImage> {
    if let Some(image) = crate::preview_decoders::decode_largest_embedded_jpeg(path) {
        tracing::info!(
            "RAW recovered via embedded JPEG scan for {}",
            path.display()
        );
        return Some(image);
    }
    if let Some(image) = crate::preview_decoders::decode_via_rawloader_luma(path) {
        tracing::info!(
            "RAW recovered via rawloader luma decode for {}",
            path.display()
        );
        return Some(image);
    }
    if let Some(image) = crate::preview_decoders::decode_sibling_image(path) {
        tracing::info!("RAW recovered via sibling image next to {}", path.display());
        return Some(image);
    }
    None
}

pub fn apply_exif_orientation(
    image: image::DynamicImage,
    orientation: Option<u16>,
) -> image::DynamicImage {
    match orientation {
        Some(2) => image.fliph(),
        Some(3) => image.rotate180(),
        Some(4) => image.flipv(),
        Some(5) => image.rotate90().fliph(),
        Some(6) => image.rotate90(),
        Some(7) => image.rotate270().fliph(),
        Some(8) => image.rotate270(),
        _ => image,
    }
}

/// Processor for RAW image files.
pub struct RawProcessor {
    /// Maximum dimension for processing.
    pub max_dimension: u32,
    /// Whether to use GPU acceleration.
    pub use_gpu: bool,
}

impl RawProcessor {
    /// Create a new RAW processor with default settings.
    pub fn new() -> Self {
        Self {
            max_dimension: 1024,
            use_gpu: false,
        }
    }

    /// Create with custom max dimension.
    pub fn with_max_dimension(max_dimension: u32) -> Self {
        Self {
            max_dimension,
            use_gpu: false,
        }
    }

    /// Load and decode a RAW file.
    ///
    /// RAW formats: rawler's embedded preview, then FFD8/FFD9 scan → rawloader
    /// luma → sibling JPG, so AI consumers get an image whenever one is
    /// recoverable. Plain images go through `image::open`; HEIF through the
    /// shared item-transform-aware decoder.
    pub fn load_raw(&self, path: &Path) -> Result<image::DynamicImage, Box<dyn std::error::Error>> {
        self.load_raw_with_orientation(path).map(|(image, _)| image)
    }

    pub(super) fn load_raw_with_orientation(
        &self,
        path: &Path,
    ) -> Result<(image::DynamicImage, bool), Box<dyn std::error::Error>> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if matches!(ext.as_str(), "heic" | "heif" | "avif" | "jxl") {
            let decoded = super::nonraw::decode_file(path).map_err(std::io::Error::other)?;
            return Ok((decoded.image, decoded.orientation_baked));
        }
        if crate::files::is_raw_extension(&ext) {
            if let Some(image) = recover_raw_image_via_fallbacks(path) {
                return Ok((image, false));
            }

            // Last resort: some "RAW" extensions (DNG with linear RGB, big TIFFs)
            // can be opened directly by the `image` crate.
            match image::open(path) {
                Ok(img) => return Ok((img, false)),
                Err(direct_open_error) => {
                    let message = format!(
                        "RAW preview extraction failed for {}; all fallbacks failed (direct open: {})",
                        path.display(),
                        direct_open_error,
                    );
                    return Err(std::io::Error::other(message).into());
                }
            }
        }

        let img = image::open(path)?;
        Ok((img, false))
    }

    /// Load a RAW file and auto-orient based on EXIF orientation tag.
    pub fn load_raw_oriented(
        &self,
        path: &Path,
    ) -> Result<image::DynamicImage, Box<dyn std::error::Error>> {
        Ok(self.load_raw_oriented_with_exif(path)?.0)
    }

    /// The oriented decode together with the EXIF that oriented it.
    ///
    /// Orienting the frame already costs one extraction, so a caller that also
    /// needs the metadata takes it from here rather than reading the file twice.
    pub fn load_raw_oriented_with_exif(
        &self,
        path: &Path,
    ) -> Result<(image::DynamicImage, ExifMetadata), Box<dyn std::error::Error>> {
        let (img, orientation_baked) = self.load_raw_with_orientation(path)?;
        let exif = self.extract_exif_metadata(path);
        let image = if orientation_baked {
            img
        } else {
            apply_exif_orientation(img, exif.orientation)
        };
        Ok((image, exif))
    }

    /// Extract EXIF metadata from a RAW file.
    ///
    /// Native EXIF parser first (fills `raw_tags`); rawler's metadata when it
    /// cannot open the file.
    pub fn extract_exif_metadata(&self, path: &Path) -> ExifMetadata {
        self.extract_exif_metadata_diagnostics(path).metadata
    }

    pub fn extract_exif_metadata_diagnostics(&self, path: &Path) -> ExifExtractionDiagnostics {
        self.extract_exif_metadata_diagnostics_with_orientation(path, None)
    }

    pub(super) fn extract_exif_metadata_diagnostics_with_orientation(
        &self,
        path: &Path,
        known_orientation: Option<u16>,
    ) -> ExifExtractionDiagnostics {
        self.resolve_exif_chain(
            path,
            known_orientation,
            crate::exif_normalizer::extract_normalized(path),
        )
    }

    /// The same chain with the head-bounded first link switched off: the golden
    /// gate's reference for what the whole-file read returns.
    #[cfg(test)]
    pub(crate) fn extract_exif_metadata_full_head(&self, path: &Path) -> ExifMetadata {
        self.resolve_exif_chain(
            path,
            None,
            crate::exif_normalizer::extract_normalized_full(path),
        )
        .metadata
    }

    fn resolve_exif_chain(
        &self,
        path: &Path,
        known_orientation: Option<u16>,
        primary: Result<ExifMetadata, Box<dyn std::error::Error>>,
    ) -> ExifExtractionDiagnostics {
        // Links 1-2: native EXIF (TIFF IFD, camera-agnostic) → rawler fallback.
        let (mut metadata, source, primary_error, fallback_error) = match primary {
            Ok(meta) => {
                tracing::debug!(
                    "EXIF via native reader for {}: make={:?}, model={:?}, iso={:?}, lens={:?}",
                    path.display(),
                    meta.make,
                    meta.model,
                    meta.iso,
                    meta.lens,
                );
                (meta, ExifExtractionSource::KamadakExif, None, None)
            }
            Err(err) => {
                let primary_error = err.to_string();
                tracing::debug!(
                    "Native EXIF reader failed for {}: {}; falling back to rawler",
                    path.display(),
                    primary_error,
                );
                match self.extract_exif_via_rawler(path) {
                    Ok(metadata) => (
                        metadata,
                        ExifExtractionSource::RawlerFallback,
                        Some(primary_error),
                        None,
                    ),
                    Err(fallback_error) => (
                        ExifMetadata::default(),
                        ExifExtractionSource::Missing,
                        Some(primary_error),
                        Some(fallback_error),
                    ),
                }
            }
        };

        if known_orientation.is_some() {
            metadata.orientation = known_orientation;
        }

        // Link 3: fill fields the primary reader left empty from the embedded
        // JPEG's EXIF, never overwriting one. rawler resolves typed fields but
        // no tag strings (a RAF's 35 mm focal is only in `raw_tags`); there the
        // preview APP1 sits in the container's first kilobytes, so the head
        // alone answers.
        // A rendered photo has no camera preview to recover from: reading it
        // whole would find its own EXIF again.
        let raw_container = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(crate::files::is_raw_extension);
        let mut recovered_from_embedded = Vec::new();
        let embedded = if !raw_container {
            None
        } else if needs_embedded_recovery(&metadata) {
            crate::preview_decoders::embedded_jpeg_exif(path)
        } else if source == ExifExtractionSource::RawlerFallback && metadata.raw_tags.is_empty() {
            crate::preview_decoders::embedded_jpeg_exif_in_head(path, EMBEDDED_EXIF_HEAD_BYTES)
        } else {
            None
        };
        if let Some(embedded) = embedded {
            merge_fill_holes(&mut metadata, &embedded, &mut recovered_from_embedded);
            if !recovered_from_embedded.is_empty() {
                tracing::debug!(
                    "EXIF embedded-JPEG recovery for {} filled: {:?}",
                    path.display(),
                    recovered_from_embedded,
                );
            }
        }

        // Link 4: a lens the EXIF strings do not name is identified from the
        // makernote lens ID by rawler's lens table (the fallback above already
        // carries rawler's answer).
        if source != ExifExtractionSource::RawlerFallback
            && lens_needs_identification(&metadata)
            && let Some((name, make)) = rawler_identified_lens(path)
        {
            metadata.lens = Some(name);
            metadata.lens_make = Some(make);
        }

        ExifExtractionDiagnostics {
            metadata,
            source,
            primary_error,
            fallback_error,
            recovered_from_embedded,
        }
    }

    /// Extract features from an image.
    pub fn extract_features(&self, img: &image::DynamicImage) -> ImageFeatures {
        let resized = self.resize_if_needed(img);
        let rgb = resized.to_rgb8();
        let (width, height) = (rgb.width(), rgb.height());
        let pixels: Vec<u8> = rgb.into_raw();

        let total_pixels = (width as usize).saturating_mul(height as usize).max(1) as u32;
        let luminance = build_luminance_map(&pixels);
        let avg_lum = compute_avg_luminosity(&luminance);

        let (red_hist, green_hist, blue_hist, luminance_hist) =
            compute_histograms(&pixels, &luminance);
        let dynamic_range = compute_dynamic_range_from_histogram(&luminance_hist, total_pixels);
        let color_distribution = compute_color_distribution(
            &pixels,
            &luminance,
            avg_lum,
            width as usize,
            height as usize,
        );
        let sharpness = compute_sharpness(&luminance, width as usize, height as usize);
        let noise_level = estimate_noise_level(&luminance, width as usize, height as usize);
        let exposure_metrics = compute_exposure_metrics(&luminance_hist, total_pixels, avg_lum);
        let focus_metrics = FocusMetrics {
            sharpness_score: sharpness,
        };

        ImageFeatures {
            image_id: String::new(),
            dimensions: ImageDimensions {
                width,
                height,
                aspect_ratio: width as f32 / height as f32,
                megapixels: (width * height) as f32 / 1_000_000.0,
            },
            color_distribution,
            histogram: Some(HistogramData {
                red: red_hist,
                green: green_hist,
                blue: blue_hist,
                luminance: luminance_hist.clone(),
                rgb: luminance_hist,
            }),
            scene_type: None,
            exposure_metrics,
            focus_metrics,
            noise_level,
            sharpness,
            dynamic_range,
            scene_scores: Vec::new(),
            scene_type_scores: Vec::new(),
            axis_scores: Vec::new(),
            scene_attributes: Vec::new(),
            exif: Default::default(),
            faces: None,
            light_measure: None,
            extracted_at: 0,
        }
    }

    /// Decode normalized pre-demosaic RAW data for WB estimators.
    pub fn extract_raw_linear_frame(&self, path: &Path) -> Result<RawLinearFrame, String> {
        self.extract_raw_linear_frame_with_dcp_options(path, None, RawDecodeOptions::default())
    }

    pub fn extract_raw_linear_frame_with_dcp_options(
        &self,
        path: &Path,
        dcp_path: Option<&Path>,
        options: RawDecodeOptions,
    ) -> Result<RawLinearFrame, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !crate::files::is_raw_extension(&ext) {
            return Err(format!("unsupported non-raw extension '{}'", ext));
        }

        let mut raw = rawler::decode_file(path).map_err(|error| {
            let error = error.to_string();
            // HE/HE* is JPEG XS (TicoRAW): no open decoder exists to port.
            if error.contains("HighEfficency") {
                "NIKON_HIGH_EFFICIENCY: Nikon High Efficiency NEF (HE/HE*) is not supported yet"
                    .to_string()
            } else {
                format!("failed to decode RAW linear data: {error}")
            }
        })?;
        let dng_opcodes = super::dng_opcode::read_dng_opcode_lists(path);

        let cfa = match &raw.photometric {
            rawler::rawimage::RawPhotometricInterpretation::Cfa(config) => {
                if !config.cfa.is_rgb() || raw.cpp != 1 {
                    return Err(format!(
                        "unsupported CFA pattern '{}' with cpp {}",
                        config.cfa.name, raw.cpp
                    ));
                }
                Some(config.cfa.clone())
            }
            rawler::rawimage::RawPhotometricInterpretation::LinearRaw => {
                if raw.cpp == 2 {
                    return Err(format!(
                        "linear RAW has {} components, expected RGB",
                        raw.cpp
                    ));
                }
                None
            }
            other => return Err(format!("unsupported RAW photometric mode: {other:?}")),
        };

        let monochrome = cfa.is_none() && raw.cpp == 1;

        // All per-maker decode quirks, resolved once — see `maker_quirks`.
        let quirks = super::maker_quirks::MakerQuirks::resolve(
            path,
            &ext,
            &raw.clean_make,
            cfa.is_some(),
            &raw.whitelevel.0,
        );
        let hdr_normalization_ev = if ext == "dng" {
            super::raw_cfa::read_hdr_normalization_ev(path)
                .or_else(|| super::linear_dng::read_panorama_normalization_ev(path))
        } else {
            None
        };

        // White-level override must land BEFORE rawler's `apply_scaling` so
        // its vectorized normalization runs against the corrected white.
        // A marked float merge has its own extended white, not an ADC ceiling.
        if hdr_normalization_ev.is_none()
            && let Some(corrected_white) = quirks.white_level_override.clone()
        {
            raw.whitelevel.0 = corrected_white;
        }

        super::dng_opcode_apply::apply_opcode_list1(&mut raw, &dng_opcodes);

        let crop = raw.crop_area.or(raw.active_area);
        let raw_width = raw.width;
        let raw_height = raw.height;
        let cpp = raw.cpp;
        let (crop_x, crop_y, width, height) = if let Some(crop) = crop {
            let x = crop.p.x.min(raw_width.saturating_sub(1));
            let y = crop.p.y.min(raw_height.saturating_sub(1));
            let w = crop.d.w.min(raw_width.saturating_sub(x));
            let h = crop.d.h.min(raw_height.saturating_sub(y));
            (x, y, w, h)
        } else {
            (0, 0, raw_width, raw_height)
        };

        if width == 0 || height == 0 {
            return Err("RAW linear crop is empty".to_string());
        }

        // CFA phase is rebased once to the same active origin both products use.
        let cfa = cfa.map(|pattern| pattern.shift(crop_x, crop_y));
        let bayer_model_source = if options.bayer_model_source {
            match cfa.as_ref() {
                Some(cfa) => {
                    BayerModelSource::from_raw_image(&raw, width, height, crop_x, crop_y, cfa)?
                }
                None => None,
            }
        } else {
            None
        };
        let sensor_levels = cfa.is_some().then(|| {
            (
                raw.blacklevel.as_bayer_array(),
                raw.whitelevel.as_bayer_array()[0],
            )
        });
        if cfa.is_none() {
            align_linear_levels(&mut raw);
        }
        raw.apply_scaling()
            .map_err(|error| format!("failed to normalize RAW linear data: {error}"))?;

        // Read camera profile metadata before consuming `raw.data` below.
        // `raw.cam_to_xyz()` pseudoinverses the full 4x3 `xyz_to_cam`, NaN on
        // 3-channel cameras (degenerate 4th row); the first 3 rows are
        // inverted directly instead, cam_to_xyz[i][3] = 0. A monochrome sensor
        // has no channel balance to undo.
        let wb_coeffs = match raw.as_shot_white_xy {
            _ if monochrome => [1.0; 4],
            Some(xy) => {
                super::CaptureWhite::coefficients_at(&raw.color_matrix, &raw.camera_calibration, xy)
                    .unwrap_or(raw.wb_coeffs)
            }
            None => raw.wb_coeffs,
        };
        // Capture the maker and model before `raw.data` is moved out below.
        let camera_make = raw.clean_make.clone();
        let camera_model = raw.clean_model.clone();
        // rawler keeps the profile in `color_matrix` (by illuminant);
        // `decode_file` leaves `xyz_to_cam` at zero. Rebuilt as 4×3, as
        // rawler's `develop_params` does.
        let xyz_to_cam_raw = build_xyz_to_cam_from_color_matrix(&raw.color_matrix, &wb_coeffs);
        let xyz_to_cam_daylight = daylight_color_matrix(&raw.color_matrix);
        let mut cam_to_xyz_embedded = invert_xyz_to_cam_3x3(&xyz_to_cam_raw);
        // A one-channel ColorMatrix has no 3x3 inverse: the replicated grey
        // takes linear sRGB primaries, whose white is D50, so it stays neutral.
        if monochrome && cam_to_xyz_embedded.iter().flatten().any(|v| !v.is_finite()) {
            cam_to_xyz_embedded = MONOCHROME_CAM_TO_XYZ_D50;
        }
        // The as-shot anchor reads the unadapted matrix: the CCT estimates the
        // scene illuminant. Adapting to D50 first collapses it to ~5000K.
        let capture_white = super::CaptureWhite::from_color_matrices(
            &raw.color_matrix,
            &raw.camera_calibration,
            &wb_coeffs,
        );
        let as_shot_neutral = super::wb_color::as_shot_anchor(
            capture_white.as_ref(),
            compute_camera_neutral_estimate(&wb_coeffs, &cam_to_xyz_embedded),
        );
        let cam_to_xyz_embedded = adapt_cam_to_xyz_to_d50(cam_to_xyz_embedded, &wb_coeffs);
        let dcp_profile = dcp_path
            .map(super::load_dcp_profile)
            .transpose()?
            .map(std::sync::Arc::new);
        let profile_decode = dcp_profile
            .as_ref()
            .and_then(|profile| profile.cam_to_xyz(as_shot_neutral.0 as f32, &wb_coeffs));
        let cam_to_xyz = profile_decode.unwrap_or(cam_to_xyz_embedded);
        let decoding_profile = profile_decode.and(dcp_profile.as_deref());
        let capture_white =
            capture_white.map(|white| white.decoded_with(&cam_to_xyz, decoding_profile));

        // Generated float merges normalize into the existing sensor [0,1] contract.
        // Native rendering restores that offset through its existing lift;
        // an explicit DCP already reads the compensated DNG BaselineExposure.
        let hdr_normalization_ev = hdr_normalization_ev.filter(|_| dcp_profile.is_none());

        let data = match raw.data {
            rawler::RawImageData::Float(data) => data,
            rawler::RawImageData::Integer(_) => {
                return Err("RAW linear data was not normalized to float".to_string());
            }
        };
        // The pipeline is RGB: the single channel is replicated, not a grey path.
        let (data, cpp) = if monochrome {
            (data.iter().flat_map(|&v| [v, v, v]).collect(), 3)
        } else {
            (data, cpp)
        };

        // The CFA descriptor is rebased to the visible/cropped area (correct
        // ONLY if rawler's pattern is full-sensor-absolute; darktable rebases
        // exactly once) — X-Trans no-shift A/B escape lives in `maker_quirks`.
        let cfa_pattern = cfa.as_ref().map(|pattern| pattern.name.clone());

        Ok(RawLinearFrame {
            rendered_source: false,
            orientation_baked: false,
            monochrome,
            width,
            height,
            cfa_pattern,
            data_width: raw_width,
            data: data.into(),
            crop_x,
            crop_y,
            cpp,
            cfa,
            wb_coeffs,
            cam_to_xyz,
            as_shot_neutral,
            capture_white,
            dcp_profile,
            dng_baseline_exposure: super::dcp_profile::read_dng_baseline_exposure(path),
            camera_make,
            camera_model,
            raw_exposure_bias_ev: quirks.raw_exposure_bias_ev,
            highlight_preservation_ev: quirks.highlight_preservation_ev.or(hdr_normalization_ev),
            dng_opcodes,
            bayer_model_source,
            sensor_levels,
            xyz_to_cam_daylight,
        })
    }

    /// Improve WB-related feature signals with pre-demosaic RAW data when available.
    pub fn augment_features_with_raw_linear_wb(
        &self,
        path: &Path,
        features: &mut ImageFeatures,
    ) -> Result<(), String> {
        let frame = self.extract_raw_linear_frame(path)?;
        let Some(estimate) = compute_raw_linear_wb_estimate(&frame) else {
            return Err("RAW linear WB estimate unavailable".to_string());
        };
        merge_raw_linear_wb_estimate(&mut features.color_distribution, estimate);
        Ok(())
    }

    pub fn augment_features_with_raw_metadata_wb(
        &self,
        path: &Path,
        features: &mut ImageFeatures,
    ) -> Result<(), String> {
        let estimate = self.raw_metadata_wb_estimate_dummy(path)?;
        merge_raw_linear_wb_estimate(&mut features.color_distribution, estimate);
        Ok(())
    }

    pub(super) fn raw_metadata_wb_estimate_dummy(
        &self,
        path: &Path,
    ) -> Result<RawLinearWbEstimate, String> {
        let params = rawler::decoders::RawDecodeParams::default();
        let raw_source = rawler::rawsource::RawSource::new_for_metadata(path)
            .map_err(|error| format!("failed to open RAW metadata: {error}"))?;
        let decoder = rawler::get_decoder(&raw_source)
            .map_err(|error| format!("failed to resolve RAW decoder: {error}"))?;
        let raw = decoder
            .raw_image(&raw_source, &params, true)
            .map_err(|error| format!("failed to decode RAW metadata: {error}"))?;
        let xyz_to_cam = build_xyz_to_cam_from_color_matrix(&raw.color_matrix, &raw.wb_coeffs);
        let cam_to_xyz = invert_xyz_to_cam_3x3(&xyz_to_cam);
        let (camera_neutral_cct, camera_neutral_tint, camera_neutral_confidence) =
            compute_camera_neutral_estimate(&raw.wb_coeffs, &cam_to_xyz);
        if camera_neutral_cct == 0 {
            return Err("RAW metadata WB estimate unavailable".to_string());
        }
        Ok(RawLinearWbEstimate {
            camera_neutral_cct,
            camera_neutral_tint,
            camera_neutral_confidence,
            ..RawLinearWbEstimate::default()
        })
    }

    /// Resize image if needed.
    pub fn resize_if_needed(&self, img: &image::DynamicImage) -> image::DynamicImage {
        let (width, height) = (img.width(), img.height());
        let max = width.max(height);

        if max > self.max_dimension {
            let ratio = self.max_dimension as f32 / max as f32;
            let new_width = (width as f32 * ratio) as u32;
            let new_height = (height as f32 * ratio) as u32;

            img.resize(new_width, new_height, image::imageops::FilterType::Lanczos3)
        } else {
            img.clone()
        }
    }

    /// Fallback EXIF extraction via rawler's built-in metadata.
    fn extract_exif_via_rawler(&self, path: &Path) -> Result<ExifMetadata, String> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let is_raw = crate::files::is_raw_extension(&ext);
        if !is_raw {
            return Err(format!("unsupported non-raw extension '{}'", ext));
        }

        let params = rawler::decoders::RawDecodeParams::default();
        let rawfile = match rawler::rawsource::RawSource::new_for_metadata(path) {
            Ok(file) => file,
            Err(err) => {
                tracing::debug!(
                    "Failed to open RAW metadata for {}: {}",
                    path.display(),
                    err
                );
                return Err(format!("failed to open RAW metadata: {}", err));
            }
        };
        let decoder = match rawler::get_decoder(&rawfile) {
            Ok(decoder) => decoder,
            Err(err) => {
                tracing::debug!("Failed to get RAW decoder for {}: {}", path.display(), err);
                return Err(format!("failed to get RAW decoder: {}", err));
            }
        };
        let metadata = match decoder.raw_metadata(&rawfile, &params) {
            Ok(metadata) => metadata,
            Err(err) => {
                tracing::debug!(
                    "Failed to decode RAW metadata for {}: {}",
                    path.display(),
                    err
                );
                return Err(format!("failed to decode RAW metadata: {}", err));
            }
        };

        // rawler does not carry the source extension; stamp it here so the
        // fallback path matches the primary reader's `raw_format` instead of leaving None.
        let mut mapped = map_rawler_metadata(metadata);
        mapped.raw_format = Some(ext);
        Ok(mapped)
    }
}

impl Default for RawProcessor {
    fn default() -> Self {
        Self::new()
    }
}

/// True when the lens string names no lens: absent, a placeholder ("----"), or
/// focal and aperture alone ("28-75mm", "18.0-55.0 mm f/3.5-5.6"). Also the
/// name a Sony body composes from focal and aperture for a lens on an adapter
/// ("DT 15-30mm F2.8 SAM"), which rawler replaces only when the lens ID
/// identifies the lens.
fn lens_needs_identification(metadata: &ExifMetadata) -> bool {
    let Some(lens) = metadata.lens.as_deref() else {
        return true;
    };
    let names_lens = lens
        .chars()
        .any(|c| c.is_ascii_alphabetic() && !matches!(c.to_ascii_lowercase(), 'm' | 'f'));
    let sony_composed = lens.starts_with("DT ")
        && metadata
            .make
            .as_deref()
            .is_some_and(|make| make.trim().eq_ignore_ascii_case("sony"));
    !names_lens || sony_composed
}

/// The lens rawler's lens table identifies from the makernote lens ID, as
/// (full name, maker); `None` when the ID leaves it unknown or ambiguous.
fn rawler_identified_lens(path: &Path) -> Option<(String, String)> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if !crate::files::is_raw_extension(&extension) {
        return None;
    }
    let rawfile = rawler::rawsource::RawSource::new_for_metadata(path).ok()?;
    let decoder = rawler::get_decoder(&rawfile).ok()?;
    let lens = decoder
        .raw_metadata(&rawfile, &rawler::decoders::RawDecodeParams::default())
        .ok()?
        .lens?;
    Some((lens.lens_name, lens.lens_make))
}

/// True when the primary reader left make, lens, white balance or shooting
/// data empty: only then does the embedded-JPEG recovery pay its file read.
pub(crate) fn needs_embedded_recovery(metadata: &ExifMetadata) -> bool {
    metadata.make.is_none()
        || metadata.lens.is_none()
        || metadata.white_balance.is_none()
        || !metadata.has_shooting_data()
}

/// Merge `extra` (embedded-JPEG EXIF) into the fields `base` left `None`,
/// pushing each filled name to `recovered`. `raw_format` is never touched
/// (the container extension wins); `raw_tags` gains only missing keys.
pub(crate) fn merge_fill_holes(
    base: &mut ExifMetadata,
    extra: &ExifMetadata,
    recovered: &mut Vec<String>,
) {
    macro_rules! fill {
        ($field:ident) => {
            if base.$field.is_none() && extra.$field.is_some() {
                base.$field = extra.$field.clone();
                recovered.push(stringify!($field).to_string());
            }
        };
    }
    fill!(make);
    fill!(model);
    fill!(lens);
    fill!(lens_make);
    fill!(focal_length);
    fill!(aperture);
    fill!(shutter_speed);
    fill!(iso);
    fill!(date_taken);
    fill!(exposure_compensation);
    fill!(flash);
    fill!(metering_mode);
    fill!(white_balance);
    fill!(gps);
    fill!(gps_altitude_meters);
    fill!(orientation);
    fill!(software);
    fill!(artist);
    fill!(copyright);

    let mut added_tags = 0usize;
    for (key, value) in &extra.raw_tags {
        if !base.raw_tags.contains_key(key) {
            base.raw_tags.insert(key.clone(), value.clone());
            added_tags += 1;
        }
    }
    if added_tags > 0 {
        recovered.push(format!("raw_tags+{added_tags}"));
    }
}

/// rawler's GPS IFD in the same decimal `[lat, lon]` shape the primary EXIF link
/// produces (`exif_normalizer::resolve_gps`): DMS rationals, sign from the
/// hemisphere ref, both coordinates or nothing.
fn rawler_gps(gps: Option<&rawler::exif::ExifGPS>) -> Option<[f64; 2]> {
    fn signed(
        dms: Option<&[rawler::formats::tiff::Rational; 3]>,
        reference: Option<&String>,
        negative: char,
    ) -> Option<f64> {
        let dms = dms?;
        let mut degrees = 0.0f64;
        for (part, scale) in dms.iter().zip([1.0f64, 60.0, 3600.0]) {
            if part.d == 0 {
                return None;
            }
            degrees += (part.n as f64 / part.d as f64) / scale;
        }
        let negative = reference
            .and_then(|value| value.trim().chars().next())
            .is_some_and(|hemisphere| hemisphere.eq_ignore_ascii_case(&negative));
        Some(if negative { -degrees } else { degrees })
    }

    let gps = gps?;
    let lat = signed(
        gps.gps_latitude.as_ref(),
        gps.gps_latitude_ref.as_ref(),
        'S',
    )?;
    let lon = signed(
        gps.gps_longitude.as_ref(),
        gps.gps_longitude_ref.as_ref(),
        'W',
    )?;
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some([lat, lon])
}

fn rawler_gps_altitude(gps: Option<&rawler::exif::ExifGPS>) -> Option<f64> {
    let gps = gps?;
    let value = gps.gps_altitude.as_ref().filter(|value| value.d != 0)?;
    let altitude = f64::from(value.n) / f64::from(value.d);
    match gps.gps_altitude_ref.unwrap_or(0) {
        0 => Some(altitude),
        1 => Some(-altitude),
        _ => None,
    }
}

/// The embedded ColorMatrix for D65, else for another daylight illuminant in
/// LibRaw's DNG order, else the lowest-numbered one: a fixed pick, since the
/// map's iteration order is not.
fn daylight_color_matrix(
    color_matrix: &std::collections::HashMap<rawler::imgop::xyz::Illuminant, Vec<f32>>,
) -> Option<[[f32; 3]; 3]> {
    use rawler::imgop::xyz::Illuminant;
    let flat = [
        Illuminant::D65,
        Illuminant::Daylight,
        Illuminant::D55,
        Illuminant::D75,
        Illuminant::D50,
        Illuminant::Flash,
    ]
    .iter()
    .find_map(|illuminant| color_matrix.get(illuminant))
    .or_else(|| {
        color_matrix
            .iter()
            .min_by_key(|(illuminant, _)| **illuminant as u16)
            .map(|(_, matrix)| matrix)
    })?;
    (flat.len() >= 9)
        .then(|| std::array::from_fn(|row| std::array::from_fn(|col| flat[row * 3 + col])))
}

pub(crate) fn map_rawler_metadata(metadata: rawler::decoders::RawMetadata) -> ExifMetadata {
    let exif = metadata.exif;

    ExifMetadata {
        make: Some(metadata.make).filter(|value| !value.trim().is_empty()),
        model: Some(metadata.model).filter(|value| !value.trim().is_empty()),
        lens: exif.lens_model.filter(|value| !value.trim().is_empty()),
        lens_make: exif.lens_make.filter(|value| !value.trim().is_empty()),
        focal_length: exif.focal_length.map(|value| value.as_f32()),
        aperture: exif.fnumber.map(|value| value.as_f32()),
        shutter_speed: exif.exposure_time.map(|value| value.as_f32()),
        iso: exif
            .iso_speed
            .or(exif.iso_speed_ratings.map(|value| value as u32)),
        date_taken: exif.date_time_original.or(exif.create_date),
        exposure_compensation: exif.exposure_bias.map(|value| {
            if value.d == 0 {
                0.0
            } else {
                value.n as f32 / value.d as f32
            }
        }),
        flash: exif.flash.map(|value| value > 0),
        metering_mode: exif.metering_mode.map(|value| value.to_string()),
        // rawler exposes the raw EXIF WhiteBalance code (0/1); decode it to the
        // same string the primary reader emits instead of a bare "0".
        white_balance: exif
            .white_balance
            .map(crate::exif_normalizer::decode_white_balance),
        gps: rawler_gps(exif.gps.as_ref()),
        gps_altitude_meters: rawler_gps_altitude(exif.gps.as_ref()),
        orientation: exif.orientation,
        // rawler's ExifMetadata does not decode Software/ProcessingSoftware;
        // the native links of the chain fill it.
        software: None,
        artist: exif
            .artist
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        copyright: exif
            .copyright
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        // raw_format is stamped by the caller (extract_exif_via_rawler) from the
        // path extension; map_rawler_metadata has no path of its own.
        raw_format: None,
        raw_tags: std::collections::HashMap::new(),
    }
}
