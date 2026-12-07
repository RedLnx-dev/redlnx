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
use rayon::prelude::*;
use redlnx_common::{
    ColorDistribution, ExifMetadata, ExposureMetrics, FocusMetrics, HistogramData, ImageDimensions,
    ImageFeatures, SceneType,
};
use std::path::Path;
use std::sync::Arc;

/// Linear sensor data, or authoritative rendered RGB in linear Rec.2020 D65.
/// Sensor samples retain the existing normalized/clamped access semantics.
#[derive(Debug, Clone)]
pub struct RawLinearFrame {
    pub(crate) rendered_source: bool,
    pub(crate) orientation_baked: bool,
    pub(crate) monochrome: bool,
    pub width: usize,
    pub height: usize,
    pub cfa_pattern: Option<String>,
    pub(crate) data_width: usize,
    /// The decoded plane is immutable on the hot render path and shared by
    /// session snapshots. Pre-demosaic mutators retain value semantics through
    /// `Arc::make_mut`, so an actual write still gets an isolated buffer.
    pub(crate) data: Arc<[f32]>,
    pub(crate) crop_x: usize,
    pub(crate) crop_y: usize,
    pub(crate) cpp: usize,
    pub(crate) cfa: Option<rawler::CFA>,
    /// Camera AWB multipliers (R, G1, B, G2) decoded from the RAW. Present
    /// for almost every modern camera; absent or all-zero on rare formats.
    pub(crate) wb_coeffs: [f32; 4],
    /// 3x4 camera RGBG → CIE XYZ (D50), from the camera's profile.
    pub(crate) cam_to_xyz: [[f32; 4]; 3],
    /// Capture illuminant estimated from the embedded camera matrix before an
    /// optional DCP replaces it with a white-balanced effective transform.
    /// Caching keeps the WB slider anchor independent from profile selection.
    pub(crate) as_shot_neutral: (u32, f32, f32),
    pub(crate) capture_white: Option<super::CaptureWhite>,
    pub(crate) dcp_profile: Option<Arc<super::DcpProfile>>,
    pub(crate) dng_baseline_exposure: Option<f32>,
    /// Cleaned camera maker (rawler `clean_make`, e.g. "Fujifilm"). Picks the
    /// render crate's per-maker scene-grey lift, the stand-in for DNG
    /// `BaselineExposure` (Fuji ~+1.9 EV, others much lower), which rawler
    /// does not decode.
    pub(crate) camera_make: String,
    /// Cleaned camera model string (rawler `clean_model`, e.g. "D750",
    /// "EOS 5D Mark III", "X-S10"), empty when the decoder cannot name the
    /// camera. Keys the render crate's per-model scene-grey table.
    ///
    /// rawler returns the raw EXIF string ("NIKON D750") when its catalog
    /// lookup misses (always so on its DNG path): do not assume the short form.
    pub(crate) camera_model: String,
    /// Fuji RAF per-file `RawExposureBias` (maker RAF tag 0x9650), in EV.
    /// Used by render as the per-shot BaselineExposure-equivalent input;
    /// `None` preserves the per-maker fallback table.
    pub(crate) raw_exposure_bias_ev: Option<f32>,
    /// Per-file highlight-headroom recovery in EV, added to the per-maker
    /// scene-grey lift, for a RAW the maker under-exposed to protect
    /// highlights: Canon HTP (Highlight Tone Priority) On/Enhanced →
    /// `Some(1.0)`. Disjoint from `raw_exposure_bias_ev` (Fuji uses that), so
    /// the two never double-count.
    pub(crate) highlight_preservation_ev: Option<f32>,
    pub(crate) dng_opcodes: DngOpcodeLists,
    pub(crate) bayer_model_source: Option<BayerModelSource>,
    /// Sensor black per 2x2 CFA phase and the effective white level, in ADU,
    /// that normalized `data` as `(raw - black) / (white - black)`.
    pub(crate) sensor_levels: Option<([f32; 4], f32)>,
    /// The camera's embedded XYZ-to-camera ColorMatrix for daylight, before a
    /// DCP calibration replaces `cam_to_xyz`: the TreeNet Bayer input's colour
    /// contract (RawForge's `rgb_xyz_matrix`).
    pub(crate) xyz_to_cam_daylight: Option<[[f32; 3]; 3]>,
}

pub(crate) fn clean_linear_channel(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl RawLinearFrame {
    pub fn is_rendered_source(&self) -> bool {
        self.rendered_source
    }

    pub fn orientation_baked(&self) -> bool {
        self.orientation_baked
    }

    /// AI NR reads the sensor mosaic: a rendered source or a linear DNG has none.
    pub fn skips_sensor_denoise(&self) -> bool {
        self.rendered_source || self.cfa.is_none()
    }

    /// A monochrome sensor (one-component Linear Raw DNG), decoded as neutral RGB.
    pub fn is_monochrome(&self) -> bool {
        self.monochrome
    }

    /// Already-developed linear Rec.2020 D65 pixels, not camera sensor samples.
    /// The source tag keeps LinearDNG (also cpp=3) on the RAW path.
    pub fn from_rendered_working(
        width: usize,
        height: usize,
        pixels: Vec<f32>,
        orientation_baked: bool,
    ) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(pixels.len())
            || pixels.iter().any(|v| !v.is_finite())
        {
            return Err("invalid rendered RGB extent or samples".into());
        }
        Ok(Self {
            rendered_source: true,
            orientation_baked,
            monochrome: false,
            width,
            height,
            cfa_pattern: None,
            data_width: width,
            data: pixels.into(),
            crop_x: 0,
            crop_y: 0,
            cpp: 3,
            cfa: None,
            wb_coeffs: [1.0; 4],
            cam_to_xyz: [[0.0; 4]; 3],
            as_shot_neutral: (6500, 0.0, 1.0),
            capture_white: None,
            dcp_profile: None,
            dng_baseline_exposure: None,
            camera_make: String::new(),
            camera_model: String::new(),
            raw_exposure_bias_ev: None,
            highlight_preservation_ev: None,
            dng_opcodes: DngOpcodeLists::default(),
            bayer_model_source: None,
            sensor_levels: None,
            xyz_to_cam_daylight: None,
        })
    }
    /// The DCP the user selected: it calibrates the frame, carries its look and
    /// owns the DNG exposure contract. Without one the frame decodes through
    /// the body's ColorMatrix.
    pub fn dcp_profile(&self) -> Option<&Arc<super::DcpProfile>> {
        self.dcp_profile.as_ref()
    }

    pub fn dng_baseline_exposure(&self) -> Option<f32> {
        self.dng_baseline_exposure
    }

    pub fn dcp_temperature_for(&self, temperature: i32) -> Option<u32> {
        self.dcp_profile.as_ref().map(|_| {
            if temperature > 0 {
                temperature as u32
            } else {
                self.as_shot_neutral.0
            }
        })
    }

    pub fn dcp_temperature(&self) -> Option<u32> {
        self.dcp_profile.as_ref().map(|profile| {
            profile
                .resolved_temperature
                .unwrap_or(self.as_shot_neutral.0)
        })
    }

    /// Resolve profile calibration at the selected illuminant, keeping the
    /// capture WB anchor intact for the renderer's relative CAT16 operator.
    /// Sensor data and lookup arrays remain shared; only metadata is cloned.
    pub fn for_dcp_temperature(&self, temperature: i32) -> std::borrow::Cow<'_, Self> {
        let Some(kelvin) = self.dcp_temperature_for(temperature) else {
            return std::borrow::Cow::Borrowed(self);
        };
        if self.dcp_temperature() == Some(kelvin) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut resolved = self.clone();
        let profile = Arc::make_mut(resolved.dcp_profile.as_mut().unwrap());
        profile.resolved_temperature = Some(kelvin);
        if let Some(matrix) = profile.cam_to_xyz(kelvin as f32, &self.wb_coeffs) {
            resolved.cam_to_xyz = matrix;
            resolved.capture_white = self
                .capture_white
                .map(|white| white.decoded_with(&matrix, Some(&*profile)));
        }
        std::borrow::Cow::Owned(resolved)
    }

    pub fn with_dcp_profile_for_test(mut self, profile: super::DcpProfile) -> Self {
        if let Some(matrix) = profile.cam_to_xyz(self.as_shot_neutral.0 as f32, &self.wb_coeffs) {
            self.cam_to_xyz = matrix;
            self.capture_white = self
                .capture_white
                .map(|white| white.decoded_with(&matrix, Some(&profile)));
        }
        self.dcp_profile = Some(Arc::new(profile));
        self
    }

    /// Raw f32 buffer of normalized sensor values (full data plane, not cropped).
    /// Layout: row-major, `data_width * cpp` floats per scanline. Use
    /// `crop_offset` plus `data_width` to index into the active area.
    pub fn data(&self) -> &[f32] {
        self.data.as_ref()
    }

    pub fn active_samples(&self) -> Vec<f32> {
        let row_len = self.width.saturating_mul(self.cpp);
        let stride = self.data_width.saturating_mul(self.cpp);
        let mut active = Vec::with_capacity(row_len.saturating_mul(self.height));
        for y in 0..self.height {
            let start = (self.crop_y + y)
                .saturating_mul(stride)
                .saturating_add(self.crop_x.saturating_mul(self.cpp));
            let Some(row) = self.data.get(start..start.saturating_add(row_len)) else {
                return Vec::new();
            };
            active.extend_from_slice(row);
        }
        active
    }

    pub fn replace_active_samples(&mut self, active: &[f32]) -> bool {
        let row_len = self.width.saturating_mul(self.cpp);
        if active.len() != row_len.saturating_mul(self.height) {
            return false;
        }
        let stride = self.data_width.saturating_mul(self.cpp);
        let data = Arc::make_mut(&mut self.data);
        for y in 0..self.height {
            let start = (self.crop_y + y)
                .saturating_mul(stride)
                .saturating_add(self.crop_x.saturating_mul(self.cpp));
            let Some(row) = data.get_mut(start..start.saturating_add(row_len)) else {
                return false;
            };
            row.copy_from_slice(&active[y * row_len..(y + 1) * row_len]);
        }
        true
    }

    /// Stride of the underlying data plane in pixels (not bytes). Always
    /// `>= width`. The active crop starts at `crop_offset` inside this plane.
    pub fn data_width(&self) -> usize {
        self.data_width
    }

    /// Top-left corner of the active crop area inside the full data plane.
    pub fn crop_offset(&self) -> (usize, usize) {
        (self.crop_x, self.crop_y)
    }

    /// Components per pixel. `1` for CFA (Bayer/X-Trans) sources, `>= 3` for
    /// `LinearRaw` photometric interpretation.
    pub fn cpp(&self) -> usize {
        self.cpp
    }

    /// Color filter array descriptor for CFA sources. `None` for linear RAW.
    pub fn cfa(&self) -> Option<&rawler::CFA> {
        self.cfa.as_ref()
    }

    pub fn supports_bayer_model_source(&self) -> bool {
        self.cpp == 1
            && self
                .cfa
                .as_ref()
                .is_some_and(|cfa| cfa.width == 2 && cfa.height == 2 && cfa.is_rgb())
    }

    pub fn bayer_model_source(&self) -> Option<&BayerModelSource> {
        self.bayer_model_source.as_ref()
    }

    /// Release the optional model plane without touching the ordinary frame.
    pub fn drop_bayer_model_source(&mut self) -> bool {
        self.bayer_model_source.take().is_some()
    }

    /// Sensor black per 2x2 CFA phase and effective white level in ADU; `None`
    /// for rendered, linear and synthetic sources.
    pub fn sensor_levels(&self) -> Option<([f32; 4], f32)> {
        self.sensor_levels
    }

    /// The embedded daylight XYZ-to-camera matrix; `None` without one.
    pub fn xyz_to_cam_daylight(&self) -> Option<[[f32; 3]; 3]> {
        self.xyz_to_cam_daylight
    }

    /// Camera AWB multipliers as decoded from the RAW (R, G1, B, G2).
    pub fn wb_coeffs(&self) -> [f32; 4] {
        self.wb_coeffs
    }

    /// Test-only synthetic constructor for a `LinearRaw` (cpp=3, no CFA)
    /// frame, for tests in other crates. `rgb` is a row-major
    /// `width * height * 3` plane of normalized linear samples. Compiled in
    /// every build so the workspace links one variant of this crate; no
    /// production path calls it.
    #[allow(clippy::too_many_arguments)]
    pub fn new_synthetic_for_test(
        width: usize,
        height: usize,
        rgb: Vec<f32>,
        cam_to_xyz: [[f32; 4]; 3],
        wb_coeffs: [f32; 4],
        camera_make: impl Into<String>,
    ) -> Self {
        assert_eq!(
            rgb.len(),
            width * height * 3,
            "rgb plane must be width*height*3 floats"
        );
        let as_shot_neutral =
            super::wb_color::compute_camera_neutral_estimate(&wb_coeffs, &cam_to_xyz);
        Self {
            width,
            height,
            cfa_pattern: None,
            rendered_source: false,
            orientation_baked: false,
            monochrome: false,
            data_width: width,
            data: rgb.into(),
            crop_x: 0,
            crop_y: 0,
            cpp: 3,
            cfa: None,
            wb_coeffs,
            cam_to_xyz,
            as_shot_neutral,
            // Preserve scalar-anchor fixtures; native-anchor tests opt in explicitly.
            capture_white: None,
            dcp_profile: None,
            dng_baseline_exposure: None,
            camera_make: camera_make.into(),
            camera_model: String::new(),
            raw_exposure_bias_ev: None,
            highlight_preservation_ev: None,
            dng_opcodes: DngOpcodeLists::default(),
            bayer_model_source: None,
            sensor_levels: None,
            xyz_to_cam_daylight: None,
        }
    }

    /// Test-only synthetic constructor for a CFA frame (cpp=1, Bayer or
    /// X-Trans), the CFA counterpart of [`Self::new_synthetic_for_test`].
    /// `data` is a row-major `width * height` plane of normalized mosaic
    /// samples, as `apply_scaling` leaves them; `cfa_pattern` is a rawler
    /// pattern string ("RGGB" or the 36-char X-Trans string). Compiled in
    /// every build, never called in production.
    #[allow(clippy::too_many_arguments)]
    pub fn new_synthetic_cfa_for_test(
        width: usize,
        height: usize,
        cfa_pattern: &str,
        data: Vec<f32>,
        cam_to_xyz: [[f32; 4]; 3],
        wb_coeffs: [f32; 4],
        camera_make: impl Into<String>,
    ) -> Self {
        assert_eq!(
            data.len(),
            width * height,
            "cfa data plane must be width*height floats"
        );
        let capture_white = super::CaptureWhite::from_cam_to_xyz(&cam_to_xyz, &wb_coeffs);
        let as_shot_neutral = super::wb_color::as_shot_anchor(
            capture_white.as_ref(),
            super::wb_color::compute_camera_neutral_estimate(&wb_coeffs, &cam_to_xyz),
        );
        Self {
            width,
            height,
            cfa_pattern: Some(cfa_pattern.to_string()),
            rendered_source: false,
            orientation_baked: false,
            monochrome: false,
            data_width: width,
            data: data.into(),
            crop_x: 0,
            crop_y: 0,
            cpp: 1,
            cfa: Some(rawler::CFA::new(cfa_pattern)),
            wb_coeffs,
            cam_to_xyz,
            as_shot_neutral,
            capture_white,
            dcp_profile: None,
            dng_baseline_exposure: None,
            camera_make: camera_make.into(),
            camera_model: String::new(),
            raw_exposure_bias_ev: None,
            highlight_preservation_ev: None,
            dng_opcodes: DngOpcodeLists::default(),
            bayer_model_source: None,
            sensor_levels: None,
            xyz_to_cam_daylight: None,
        }
    }

    /// Test-only CFA constructor whose active area lives inside a padded,
    /// non-contiguous sensor plane. The CFA pattern is already rebased to the
    /// active crop, matching the production decoder contract.
    #[allow(clippy::too_many_arguments)]
    pub fn new_synthetic_cfa_with_layout_for_test(
        width: usize,
        height: usize,
        cfa_pattern: &str,
        active_data: Vec<f32>,
        data_width: usize,
        crop_x: usize,
        crop_y: usize,
        cam_to_xyz: [[f32; 4]; 3],
        wb_coeffs: [f32; 4],
        camera_make: impl Into<String>,
    ) -> Self {
        assert_eq!(active_data.len(), width * height);
        assert!(data_width >= crop_x + width);
        let data_height = crop_y + height + 1;
        let mut data = vec![f32::NAN; data_width * data_height];
        for y in 0..height {
            let src = &active_data[y * width..(y + 1) * width];
            let start = (crop_y + y) * data_width + crop_x;
            data[start..start + width].copy_from_slice(src);
        }
        let capture_white = super::CaptureWhite::from_cam_to_xyz(&cam_to_xyz, &wb_coeffs);
        let as_shot_neutral = super::wb_color::as_shot_anchor(
            capture_white.as_ref(),
            super::wb_color::compute_camera_neutral_estimate(&wb_coeffs, &cam_to_xyz),
        );
        Self {
            width,
            height,
            cfa_pattern: Some(cfa_pattern.to_string()),
            rendered_source: false,
            orientation_baked: false,
            monochrome: false,
            data_width,
            data: data.into(),
            crop_x,
            crop_y,
            cpp: 1,
            cfa: Some(rawler::CFA::new(cfa_pattern)),
            wb_coeffs,
            cam_to_xyz,
            as_shot_neutral,
            capture_white,
            dcp_profile: None,
            dng_baseline_exposure: None,
            camera_make: camera_make.into(),
            camera_model: String::new(),
            raw_exposure_bias_ev: None,
            highlight_preservation_ev: None,
            dng_opcodes: DngOpcodeLists::default(),
            bayer_model_source: None,
            sensor_levels: None,
            xyz_to_cam_daylight: None,
        }
    }

    /// 3x4 matrix converting camera-space RGBG to CIE XYZ (D50).
    pub fn cam_to_xyz(&self) -> [[f32; 4]; 3] {
        self.cam_to_xyz
    }

    /// As-shot scene neutral from the camera's own AWB,
    /// `(cct_kelvin, tint, confidence)` on the `crs:Temperature`/`crs:Tint`
    /// scale: the capture white ([`super::CaptureWhite`]), or the McCamy
    /// estimate when the camera matrices give none. For DNG this is
    /// `AsShotNeutral` (rawler stores its reciprocal in `wb_coeffs`).
    /// `cct == 0`: degenerate input (no matrix / zero coeffs); fall back to
    /// 6500K. Cached at decode, so choosing an external DCP cannot move it.
    pub fn as_shot_neutral(&self) -> (u32, f32, f32) {
        self.as_shot_neutral
    }

    /// The capture white and the camera matrices the white balance sliders
    /// resolve against. The white is independent of DCP selection; the decode
    /// it rebalances follows this frame's `cam_to_xyz`.
    pub fn capture_white(&self) -> Option<super::CaptureWhite> {
        self.capture_white
    }

    /// Cleaned camera maker (e.g. "Fujifilm", "Sony", "Canon"). Drives
    /// the per-camera scene-grey lift in the render crate.
    pub fn camera_make(&self) -> &str {
        &self.camera_make
    }

    /// Cleaned camera model (e.g. "D750", "EOS 5D Mark III"), empty when the
    /// decoder could not name it. Keys the per-model scene-grey table.
    pub fn camera_model(&self) -> &str {
        &self.camera_model
    }

    /// Fuji RAF per-file RawExposureBias in EV, when present.
    pub fn raw_exposure_bias_ev(&self) -> Option<f32> {
        self.raw_exposure_bias_ev
    }

    /// Per-file highlight-headroom recovery in EV (Canon HTP etc.), when the
    /// maker under-exposed the RAW to protect highlights. `None` = no lift.
    pub fn highlight_preservation_ev(&self) -> Option<f32> {
        self.highlight_preservation_ev
    }

    pub fn dng_opcodes(&self) -> &DngOpcodeLists {
        &self.dng_opcodes
    }

    pub fn with_dng_opcodes_for_test(mut self, dng_opcodes: DngOpcodeLists) -> Self {
        self.dng_opcodes = dng_opcodes;
        self
    }

    /// Read a single normalized sample from CFA-position `(x, y)` inside the
    /// active crop. Returns `None` if out of bounds. For CFA frames the
    /// returned value belongs to whichever Bayer color sits at that position
    /// (use `cfa().color_at(y, x)` to know which channel it is).
    pub fn raw_value(&self, x: usize, y: usize) -> Option<f32> {
        self.component_at(x, y, 0)
    }

    /// Replace a single normalized CFA sample in the active crop.
    ///
    /// Narrower than a `data_mut()`: pre-demosaic operators may change a
    /// photosite, not the plane layout. `false` for out-of-bounds coordinates
    /// or non-CFA/empty planes.
    pub fn set_raw_value(&mut self, x: usize, y: usize, value: f32) -> bool {
        self.set_sample(x, y, 0, value)
    }

    /// Read a single channel at pixel `(x, y)`. For CFA sources `channel`
    /// must be `0`. For `LinearRaw` sources `channel` is `0=R, 1=G, 2=B`.
    pub fn sample(&self, x: usize, y: usize, channel: usize) -> Option<f32> {
        self.component_at(x, y, channel)
    }

    pub fn set_sample(&mut self, x: usize, y: usize, channel: usize, value: f32) -> bool {
        if x >= self.width || y >= self.height || channel >= self.cpp {
            return false;
        }
        let source_x = self.crop_x + x;
        let source_y = self.crop_y + y;
        let idx = source_y
            .saturating_mul(self.data_width)
            .saturating_add(source_x)
            .saturating_mul(self.cpp)
            .saturating_add(channel);
        if let Some(slot) = Arc::make_mut(&mut self.data).get_mut(idx) {
            *slot = clean_linear_channel(value);
            true
        } else {
            false
        }
    }

    pub fn apply_dng_gain_map(&mut self, map: &DngGainMap) {
        if self.width == 0 || self.height == 0 || self.cpp == 0 {
            return;
        }
        let stride = self.data_width.saturating_mul(self.cpp);
        let row_start = self.crop_y.saturating_mul(stride);
        let row_end = row_start.saturating_add(self.height.saturating_mul(stride));
        let Some(rows) = Arc::make_mut(&mut self.data).get_mut(row_start..row_end) else {
            return;
        };
        let width = self.width as u32;
        let height = self.height as u32;
        let crop_x = self.crop_x;
        let cpp = self.cpp;
        rows.par_chunks_mut(stride)
            .enumerate()
            .for_each(|(y, row)| {
                let y = y as u32;
                if y < map.top || y >= map.bottom || !(y - map.top).is_multiple_of(map.row_pitch) {
                    return;
                }
                let left = map.left.min(width);
                let right = map.right.min(width);
                for x in (left..right).step_by(map.col_pitch as usize) {
                    for plane in map.plane..map.plane.saturating_add(map.planes) {
                        if plane as usize >= cpp {
                            continue;
                        }
                        let index = (crop_x + x as usize) * cpp + plane as usize;
                        if let Some(value) = row.get_mut(index) {
                            *value = clean_linear_channel(
                                *value * map.gain_at(x, y, width, height, plane),
                            );
                        }
                    }
                }
            });
    }

    pub fn apply_dng_fix_vignette(&mut self, vignette: &DngFixVignetteRadial) {
        if self.width == 0 || self.height == 0 || self.cpp == 0 {
            return;
        }
        let stride = self.data_width.saturating_mul(self.cpp);
        let row_start = self.crop_y.saturating_mul(stride);
        let row_end = row_start.saturating_add(self.height.saturating_mul(stride));
        let Some(rows) = Arc::make_mut(&mut self.data).get_mut(row_start..row_end) else {
            return;
        };
        let width = self.width as u32;
        let height = self.height as u32;
        let crop_x = self.crop_x;
        let cpp = self.cpp;
        rows.par_chunks_mut(stride)
            .enumerate()
            .for_each(|(y, row)| {
                let y = y as u32;
                for x in 0..width {
                    let gain = vignette.gain_at(x, y, width, height);
                    let start = (crop_x + x as usize) * cpp;
                    if let Some(pixel) = row.get_mut(start..start + cpp) {
                        for value in pixel {
                            *value = clean_linear_channel(*value * gain);
                        }
                    }
                }
            });
    }

    pub(crate) fn collect_rgb_samples(&self, max_samples: usize) -> Vec<[f32; 3]> {
        if self.cpp >= 3 {
            self.collect_rgb_pixel_samples(max_samples)
        } else if let Some(cfa) = &self.cfa {
            self.collect_cfa_block_samples(cfa, max_samples)
        } else {
            Vec::new()
        }
    }

    pub(crate) fn collect_rgb_sample_grid(&self, max_dimension: usize) -> RgbSampleGrid {
        if self.cpp >= 3 {
            self.collect_rgb_pixel_grid(max_dimension)
        } else if let Some(cfa) = &self.cfa {
            self.collect_cfa_block_grid(cfa, max_dimension)
        } else {
            RgbSampleGrid {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            }
        }
    }

    fn collect_rgb_pixel_samples(&self, max_samples: usize) -> Vec<[f32; 3]> {
        let total = self.width.saturating_mul(self.height);
        if total == 0 {
            return Vec::new();
        }
        let stride = (total / max_samples.max(1)).max(1);
        let mut samples = Vec::with_capacity((total / stride).min(max_samples.max(1)));

        for sample_idx in (0..total).step_by(stride) {
            let x = sample_idx % self.width;
            let y = sample_idx / self.width;
            if let (Some(r), Some(g), Some(b)) = (
                self.component_at(x, y, 0),
                self.component_at(x, y, 1),
                self.component_at(x, y, 2),
            ) {
                samples.push([r, g, b]);
            }
        }

        samples
    }

    fn collect_cfa_block_samples(&self, cfa: &rawler::CFA, max_samples: usize) -> Vec<[f32; 3]> {
        if cfa.width == 0 || cfa.height == 0 || !cfa.is_rgb() {
            return Vec::new();
        }

        let blocks_x = self.width / cfa.width;
        let blocks_y = self.height / cfa.height;
        let total_blocks = blocks_x.saturating_mul(blocks_y);
        if total_blocks == 0 {
            return Vec::new();
        }

        let stride = (total_blocks / max_samples.max(1)).max(1);
        let mut samples = Vec::with_capacity((total_blocks / stride).min(max_samples.max(1)));

        for block_idx in (0..total_blocks).step_by(stride) {
            let block_x = block_idx % blocks_x;
            let block_y = block_idx / blocks_x;
            let mut sums = [0.0f32; 3];
            let mut counts = [0u32; 3];

            for y in 0..cfa.height {
                for x in 0..cfa.width {
                    let color = cfa.color_at(y, x);
                    if color > 2 {
                        continue;
                    }
                    let sample_x = block_x * cfa.width + x;
                    let sample_y = block_y * cfa.height + y;
                    if let Some(value) = self.component_at(sample_x, sample_y, 0) {
                        sums[color] += value;
                        counts[color] += 1;
                    }
                }
            }

            if counts.iter().all(|count| *count > 0) {
                samples.push([
                    sums[0] / counts[0] as f32,
                    sums[1] / counts[1] as f32,
                    sums[2] / counts[2] as f32,
                ]);
            }
        }

        samples
    }

    fn collect_rgb_pixel_grid(&self, max_dimension: usize) -> RgbSampleGrid {
        if self.width == 0 || self.height == 0 {
            return RgbSampleGrid {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        }

        let step = (self.width.max(self.height) / max_dimension.max(1)).max(1);
        let grid_width = self.width.div_ceil(step);
        let grid_height = self.height.div_ceil(step);
        let mut grid = RgbSampleGrid {
            width: grid_width,
            height: grid_height,
            pixels: Vec::with_capacity(grid_width.saturating_mul(grid_height)),
        };

        for y in (0..self.height).step_by(step) {
            for x in (0..self.width).step_by(step) {
                if let (Some(r), Some(g), Some(b)) = (
                    self.component_at(x, y, 0),
                    self.component_at(x, y, 1),
                    self.component_at(x, y, 2),
                ) {
                    grid.pixels.push([r, g, b]);
                }
            }
        }

        grid
    }

    fn collect_cfa_block_grid(&self, cfa: &rawler::CFA, max_dimension: usize) -> RgbSampleGrid {
        if cfa.width == 0 || cfa.height == 0 || !cfa.is_rgb() {
            return RgbSampleGrid {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        }

        let blocks_x = self.width / cfa.width;
        let blocks_y = self.height / cfa.height;
        if blocks_x == 0 || blocks_y == 0 {
            return RgbSampleGrid {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            };
        }

        let step = (blocks_x.max(blocks_y) / max_dimension.max(1)).max(1);
        let grid_width = blocks_x.div_ceil(step);
        let grid_height = blocks_y.div_ceil(step);
        let mut grid = RgbSampleGrid {
            width: grid_width,
            height: grid_height,
            pixels: Vec::with_capacity(grid_width.saturating_mul(grid_height)),
        };

        for block_y in (0..blocks_y).step_by(step) {
            for block_x in (0..blocks_x).step_by(step) {
                let mut sums = [0.0f32; 3];
                let mut counts = [0u32; 3];
                for y in 0..cfa.height {
                    for x in 0..cfa.width {
                        let color = cfa.color_at(y, x);
                        if color > 2 {
                            continue;
                        }
                        let sample_x = block_x * cfa.width + x;
                        let sample_y = block_y * cfa.height + y;
                        if let Some(value) = self.component_at(sample_x, sample_y, 0) {
                            sums[color] += value;
                            counts[color] += 1;
                        }
                    }
                }
                if counts.iter().all(|count| *count > 0) {
                    grid.pixels.push([
                        sums[0] / counts[0] as f32,
                        sums[1] / counts[1] as f32,
                        sums[2] / counts[2] as f32,
                    ]);
                }
            }
        }

        grid
    }

    fn component_at(&self, x: usize, y: usize, component: usize) -> Option<f32> {
        if x >= self.width || y >= self.height || component >= self.cpp {
            return None;
        }
        let source_x = self.crop_x + x;
        let source_y = self.crop_y + y;
        let idx = (source_y * self.data_width + source_x)
            .saturating_mul(self.cpp)
            .saturating_add(component);
        self.data.get(idx).copied().map(|value| {
            if self.rendered_source {
                value
            } else {
                clean_linear_channel(value)
            }
        })
    }
}

#[cfg(test)]
#[path = "frame_as_shot_profile_independence_tests.rs"]
mod as_shot_profile_independence_tests;
