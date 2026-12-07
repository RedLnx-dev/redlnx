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

//! Image features and metadata types for AI processing.
//!
//! This module provides types for extracting image features,
//! storing metadata, and managing training data for AI models.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Image features extracted for AI analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageFeatures {
    /// Image identifier.
    pub image_id: String,
    /// Image dimensions.
    pub dimensions: ImageDimensions,
    /// Color distribution statistics.
    pub color_distribution: ColorDistribution,
    /// Histogram data (optional).
    pub histogram: Option<HistogramData>,
    /// Detected scene type.
    pub scene_type: Option<SceneLabel>,
    /// Exposure metrics.
    pub exposure_metrics: ExposureMetrics,
    /// Focus metrics.
    pub focus_metrics: FocusMetrics,
    /// Noise estimation.
    pub noise_level: f32,
    /// Sharpness metric (0-100).
    pub sharpness: f32,
    /// Dynamic range estimation in stops.
    pub dynamic_range: f32,
    /// Scene scores as `(label, confidence)`, kept for saved profiles and the
    /// UI; prefer `scene_type_scores`.
    #[serde(default)]
    pub scene_scores: Vec<(String, f32)>,
    /// ML scene classification scores as `(scene_type, confidence)`.
    /// Empty if classifier was not available.
    #[serde(default)]
    pub scene_type_scores: Vec<(SceneLabel, f32)>,
    /// Native multi-axis scene scores as `(axis, value, score)`, flattened from
    /// `MultiAxisClassification.axis_scores`. The alter-ego conditions on
    /// these; `scene_type_scores` keeps the lossy projection for the funnel
    /// and UI.
    #[serde(default)]
    pub axis_scores: Vec<(String, String, f32)>,
    /// Runtime-only scene attributes detected from pixels and EXIF.
    #[serde(default)]
    pub scene_attributes: Vec<SceneAttribute>,
    /// EXIF metadata.
    pub exif: ExifMetadata,
    /// Faces on the same image and their light. `None` when the face
    /// detector did not run; `count == 0` when it found none.
    #[serde(default)]
    pub faces: Option<FaceLight>,
    /// The light measured on the first photo of this photo's light sequence,
    /// carried to this photo. Written once the sequence is planned, never read
    /// from a feature cache entry. `None` when that photo was not measured.
    #[serde(default)]
    pub light_measure: Option<LightMeasure>,
    /// Timestamp when features were extracted.
    pub extracted_at: u64,
}

impl Default for ImageFeatures {
    fn default() -> Self {
        Self {
            image_id: String::new(),
            dimensions: ImageDimensions::default(),
            color_distribution: ColorDistribution::default(),
            histogram: None,
            scene_type: None,
            exposure_metrics: ExposureMetrics::default(),
            focus_metrics: FocusMetrics::default(),
            noise_level: 0.0,
            sharpness: 50.0,
            dynamic_range: 8.0,
            scene_scores: Vec::new(),
            scene_type_scores: Vec::new(),
            axis_scores: Vec::new(),
            scene_attributes: Vec::new(),
            exif: ExifMetadata::default(),
            faces: None,
            light_measure: None,
            extracted_at: 0,
        }
    }
}

/// A photo's light, measured on the first photo of its light sequence (the
/// probe) at that photo's automatic white point and carried to this one: what
/// a style's light is learned from. Read in linear light on the pre-develop
/// base, before any tone operator, so a change to the develop's tone leaves
/// it valid. EV are stops from middle grey: log2 of the luminance over 0.18.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LightMeasure {
    /// Version of what is measured: a measure of another version takes no
    /// part in a light fit or a prediction.
    pub version: u32,
    /// The subject, in EV: the median of the faces' skin, else of the pixels
    /// that vote on the frame.
    pub subject_ev: f32,
    /// The diffuse highlights, in EV: the p95 of the blocks' median brightest
    /// channel, light sources and clipped pixels left out.
    pub highlight_ev: f32,
    /// The shadows, in EV: the p10 of the voting pixels' luminance.
    pub shadow_ev: f32,
    /// Stops between the brightest content and the sensor's clip.
    pub headroom: f32,
    /// Scene light: EV100 less the stops the median sits below the sensor's
    /// clip.
    pub scene_light: f32,
    /// Whether a face was found.
    pub face: bool,
    /// Exposure value at ISO 100 of this photo less the probe's: the stops
    /// the camera exposed this photo under the probe. The subject, highlights
    /// and shadows are the probe's less these stops, the headroom the probe's
    /// plus them.
    pub ev_step: f32,
    /// This photo's preview less the probe's: mean L* and the p95 lightness
    /// percentile, both over 0..1.
    pub lightness_step: f32,
    pub p95_step: f32,
}

/// Faces found on the feature image and their light, in CIE L*a*b* (D65) of
/// the sRGB pixels inside each detection box.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct FaceLight {
    pub count: u32,
    /// Area of the largest face as a share of the frame.
    pub largest_area: f32,
    /// Mean L* of the largest face.
    pub largest_lightness: f32,
    /// Mean L* of every face, weighted by face area.
    pub weighted_lightness: f32,
    /// Mean a* and b* of the central 60% of the largest face box: the skin.
    pub skin_a: f32,
    pub skin_b: f32,
}

/// Image dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageDimensions {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Aspect ratio (width / height).
    pub aspect_ratio: f32,
    /// Megapixel count.
    pub megapixels: f32,
}

impl Default for ImageDimensions {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            aspect_ratio: 1.0,
            megapixels: 0.0,
        }
    }
}

/// Color distribution statistics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorDistribution {
    /// Average RGB values.
    pub avg_rgb: [f32; 3],
    /// Saturation average (0-100).
    pub avg_saturation: f32,
    /// Brightness average (0-100).
    pub avg_brightness: f32,
    /// Contrast metric (0-100).
    pub contrast: f32,
    /// Warmth balance (-100 to +100, negative=cool, positive=warm).
    pub warmth: f32,
    /// Tint balance (-100 to +100, negative=green, positive=magenta).
    pub tint: f32,
    /// Perceptual lightness (CIE L*), 0-100.
    pub perceptual_lightness: f32,
    /// Average chroma (colorfulness) in LCH space.
    pub avg_chroma: f32,
    /// Dominant hue angle in LCH space (0-360 degrees).
    pub dominant_hue: f32,
    /// Skin tone proximity score (0.0 = no skin, 1.0 = strong skin presence).
    pub skin_tone_score: f32,
    /// Color cast magnitude — how far the average color is from neutral gray in Lab.
    pub color_cast_magnitude: f32,
    /// Estimated correlated color temperature (CCT) in Kelvin, derived from image pixels.
    /// 0 means not computed. Typical range: 2000-15000K.
    pub estimated_cct: u32,
    /// Linear RAW mean CCT for WB only; the model-input CCT keeps its trained semantics.
    #[serde(default)]
    pub raw_linear_cct: u32,
    /// 0: historical intensity-dependent legacy tint; 1: mean-normalized tint.
    #[serde(default)]
    pub wb_estimator_version: u8,
    /// Shades-of-Gray (p=6) illuminant estimate in Kelvin. 0 means unavailable.
    #[serde(default)]
    pub shades_of_gray_cct: u32,
    /// Shades-of-Gray tint correction estimate in Tint slider units.
    #[serde(default)]
    pub shades_of_gray_tint: f32,
    /// Confidence for the Shades-of-Gray estimate, 0..1.
    #[serde(default)]
    pub shades_of_gray_confidence: f32,
    /// Gray Edge illuminant estimate in Kelvin. 0 means unavailable.
    #[serde(default)]
    pub gray_edge_cct: u32,
    /// Gray Edge tint correction estimate in Tint slider units.
    #[serde(default)]
    pub gray_edge_tint: f32,
    /// Confidence for the Gray Edge estimate, 0..1.
    #[serde(default)]
    pub gray_edge_confidence: f32,
    /// Near-neutral patch illuminant estimate in Kelvin. 0 means unavailable.
    #[serde(default)]
    pub neutral_patch_cct: u32,
    /// Near-neutral patch tint correction estimate in Tint slider units.
    #[serde(default)]
    pub neutral_patch_tint: f32,
    /// Confidence for near-neutral patch estimate, 0..1.
    #[serde(default)]
    pub neutral_patch_confidence: f32,
    /// Number of sampled pixels accepted as near-neutral patch evidence.
    #[serde(default)]
    pub neutral_patch_count: u32,
    /// Camera-aware illuminant estimate derived from `wb_coeffs` + camera color
    /// matrix embedded in the RAW. Reflects the white point the camera itself
    /// measured at capture time. 0 when the RAW does not expose those tags.
    #[serde(default)]
    pub camera_neutral_cct: u32,
    /// Tint companion to `camera_neutral_cct` in crs: tint units
    /// (negative=green, positive=magenta).
    #[serde(default)]
    pub camera_neutral_tint: f32,
    /// Confidence in the camera-aware estimate (0..1). High by construction
    /// when present: the camera does not miss the illuminant by 2000K.
    #[serde(default)]
    pub camera_neutral_confidence: f32,
    /// White point of the Develop's automatic white balance (Pro) on the
    /// linear base of the first photo of this photo's light sequence, in
    /// Kelvin; its as-shot point when no neutral evidence survives. Written
    /// once the sequence is planned, never read from a feature cache entry. 0
    /// when that photo could not be decoded.
    #[serde(default)]
    pub develop_auto_cct: u32,
    /// Tint companion to `develop_auto_cct`, in crs: tint units.
    #[serde(default)]
    pub develop_auto_tint: f32,
}

impl Default for ColorDistribution {
    fn default() -> Self {
        Self {
            avg_rgb: [128.0, 128.0, 128.0],
            avg_saturation: 50.0,
            avg_brightness: 50.0,
            contrast: 50.0,
            warmth: 0.0,
            tint: 0.0,
            perceptual_lightness: 0.0,
            avg_chroma: 0.0,
            dominant_hue: 0.0,
            skin_tone_score: 0.0,
            color_cast_magnitude: 0.0,
            estimated_cct: 0,
            raw_linear_cct: 0,
            wb_estimator_version: 1,
            shades_of_gray_cct: 0,
            shades_of_gray_tint: 0.0,
            shades_of_gray_confidence: 0.0,
            gray_edge_cct: 0,
            gray_edge_tint: 0.0,
            gray_edge_confidence: 0.0,
            neutral_patch_cct: 0,
            neutral_patch_tint: 0.0,
            neutral_patch_confidence: 0.0,
            neutral_patch_count: 0,
            camera_neutral_cct: 0,
            camera_neutral_tint: 0.0,
            camera_neutral_confidence: 0.0,
            develop_auto_cct: 0,
            develop_auto_tint: 0.0,
        }
    }
}

/// Histogram data for each channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistogramData {
    /// Red channel histogram (256 bins).
    pub red: Vec<u32>,
    /// Green channel histogram (256 bins).
    pub green: Vec<u32>,
    /// Blue channel histogram (256 bins).
    pub blue: Vec<u32>,
    /// Luminance histogram (256 bins).
    pub luminance: Vec<u32>,
    /// RGB combined histogram (256 bins).
    pub rgb: Vec<u32>,
}

impl Default for HistogramData {
    fn default() -> Self {
        Self {
            red: vec![0; 256],
            green: vec![0; 256],
            blue: vec![0; 256],
            luminance: vec![0; 256],
            rgb: vec![0; 256],
        }
    }
}

/// Scene type classification.
///
/// # Legacy: do not build new code on this enum
///
/// Projection vocabulary of the retired 20-class scene model; the runtime is
/// multi-axis only. New consumers read the native axes
/// (`redlnx_ml::scene_multiaxis`) or carry a [`SceneLabel`]. The only producer
/// is the axes→name projection in `redlnx_ml::scene_labels`, the only other
/// boundary the `ImageFeatures` compatibility surface. Not `#[deprecated]`:
/// clippy's `-D warnings` would fail every remaining user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum SceneType {
    /// Landscape/nature scene.
    Landscape,
    /// Desert scene.
    Desert,
    /// Snow or ice scene.
    Snow,
    /// Forest scene.
    Forest,
    /// Water/coast/lake/ocean scene.
    Water,
    /// Portrait/person-focused scene.
    Portrait,
    /// Urban/city scene.
    Urban,
    /// Indoor scene.
    Indoor,
    /// Controlled studio scene.
    Studio,
    /// Night/low-light scene.
    /// Legacy persisted scene; new ML models should use `Astro`, `Concert`, or attributes.
    Night,
    /// Macro/close-up scene.
    /// Legacy persisted scene; new code should use `SceneAttribute::Macro`.
    Macro,
    /// Sports/action scene.
    Sports,
    /// Food photography.
    Food,
    /// Document/archival.
    Document,
    /// Architecture/building.
    Architecture,
    /// Astrophotography.
    Astro,
    /// Underwater scene.
    Underwater,
    /// Wedding/event photography.
    Wedding,
    /// Ceremony scene.
    Ceremony,
    /// Concert/live music scene.
    Concert,
    /// Product/commercial photography.
    /// Legacy persisted scene; new ML taxonomy does not emit this variant.
    Product,
    /// Wildlife photography.
    Wildlife,
    /// Street photography.
    Street,
    /// Black and white artistic.
    /// Legacy persisted scene; new code should use `SceneAttribute::Monochrome`.
    Monochrome,
    /// Panoramic/wide scene.
    /// Legacy persisted scene; new code should use `SceneAttribute::Panorama`.
    Panorama,
    /// HDR scene.
    /// Legacy persisted scene; new code should use `SceneAttribute::HDR`.
    HDR,
    /// Generic/unknown scene.
    #[default]
    Generic,
    /// Unknown scene type.
    Unknown,
}

impl SceneType {
    /// All 28 variants, in declaration order. The single pinned source for
    /// the scene-name set (see [`SceneType::name`] / [`SceneType::from_name`]).
    pub const ALL: [SceneType; 28] = [
        SceneType::Landscape,
        SceneType::Desert,
        SceneType::Snow,
        SceneType::Forest,
        SceneType::Water,
        SceneType::Portrait,
        SceneType::Urban,
        SceneType::Indoor,
        SceneType::Studio,
        SceneType::Night,
        SceneType::Macro,
        SceneType::Sports,
        SceneType::Food,
        SceneType::Document,
        SceneType::Architecture,
        SceneType::Astro,
        SceneType::Underwater,
        SceneType::Wedding,
        SceneType::Ceremony,
        SceneType::Concert,
        SceneType::Product,
        SceneType::Wildlife,
        SceneType::Street,
        SceneType::Monochrome,
        SceneType::Panorama,
        SceneType::HDR,
        SceneType::Generic,
        SceneType::Unknown,
    ];

    /// Canonical variant name, byte-identical to the serde / `Debug` form (no
    /// `serde(rename)`). The single source of the 28 on-disk scene names,
    /// shared by [`SceneLabel`].
    pub const fn name(self) -> &'static str {
        match self {
            SceneType::Landscape => "Landscape",
            SceneType::Desert => "Desert",
            SceneType::Snow => "Snow",
            SceneType::Forest => "Forest",
            SceneType::Water => "Water",
            SceneType::Portrait => "Portrait",
            SceneType::Urban => "Urban",
            SceneType::Indoor => "Indoor",
            SceneType::Studio => "Studio",
            SceneType::Night => "Night",
            SceneType::Macro => "Macro",
            SceneType::Sports => "Sports",
            SceneType::Food => "Food",
            SceneType::Document => "Document",
            SceneType::Architecture => "Architecture",
            SceneType::Astro => "Astro",
            SceneType::Underwater => "Underwater",
            SceneType::Wedding => "Wedding",
            SceneType::Ceremony => "Ceremony",
            SceneType::Concert => "Concert",
            SceneType::Product => "Product",
            SceneType::Wildlife => "Wildlife",
            SceneType::Street => "Street",
            SceneType::Monochrome => "Monochrome",
            SceneType::Panorama => "Panorama",
            SceneType::HDR => "HDR",
            SceneType::Generic => "Generic",
            SceneType::Unknown => "Unknown",
        }
    }

    /// Parse a canonical scene name back into the enum. Unknown names return
    /// `None` — callers treat an unknown scene as skip/`Generic`, never an error.
    pub fn from_name(name: &str) -> Option<SceneType> {
        SceneType::ALL.iter().copied().find(|s| s.name() == name)
    }
}

/// Scene label: a string replacement for [`SceneType`] on serialized fields,
/// written as the bare variant name, so `SceneLabel::from(SceneType::Wedding)`
/// is byte-identical on disk to `SceneType::Wedding`.
///
/// # Interim: not an API to extend
///
/// Exists only so persisted fields keep round-tripping; new code reads the
/// native axes (see [`SceneType`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SceneLabel(pub String);

impl SceneLabel {
    /// Build a label from anything string-like.
    pub fn new(name: impl Into<String>) -> Self {
        SceneLabel(name.into())
    }

    /// The underlying scene name.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Resolve to the legacy enum when the label is one of the 28 known scene
    /// names; `None` for unknown labels (fail-soft, never an error).
    pub fn as_scene_type(&self) -> Option<SceneType> {
        SceneType::from_name(&self.0)
    }
}

impl Default for SceneLabel {
    fn default() -> Self {
        SceneLabel(SceneType::Generic.name().to_string())
    }
}

impl From<SceneType> for SceneLabel {
    fn from(scene: SceneType) -> Self {
        SceneLabel(scene.name().to_string())
    }
}

impl From<&str> for SceneLabel {
    fn from(name: &str) -> Self {
        SceneLabel(name.to_string())
    }
}

impl From<String> for SceneLabel {
    fn from(name: String) -> Self {
        SceneLabel(name)
    }
}

impl std::fmt::Display for SceneLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Runtime scene attributes detected outside the ML classifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneAttribute {
    /// Pixel-level near-monochrome image.
    Monochrome,
    /// Wide panorama aspect ratio.
    Panorama,
    /// HDR capture or HDR filename marker.
    HDR,
    /// Macro capture metadata.
    Macro,
    /// Aerial/wide elevated viewpoint.
    Aerial,
}

/// Exposure metrics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExposureMetrics {
    /// Overall exposure value (EV).
    pub exposure_value: f32,
    /// Shadow clipping percentage (0-100).
    pub shadow_clipping: f32,
    /// Highlight clipping percentage (0-100).
    pub highlight_clipping: f32,
    /// Shadow detail preserved (0-100).
    pub shadow_detail: f32,
    /// Highlight detail preserved (0-100).
    pub highlight_detail: f32,
    /// Midtone balance (-1 to +1).
    pub midtone_balance: f32,
}

impl Default for ExposureMetrics {
    fn default() -> Self {
        Self {
            exposure_value: 0.0,
            shadow_clipping: 0.0,
            highlight_clipping: 0.0,
            shadow_detail: 100.0,
            highlight_detail: 100.0,
            midtone_balance: 0.0,
        }
    }
}

/// Focus metrics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FocusMetrics {
    /// Overall sharpness score (0-100).
    pub sharpness_score: f32,
}

impl Default for FocusMetrics {
    fn default() -> Self {
        Self {
            sharpness_score: 50.0,
        }
    }
}

/// EXIF metadata extraction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ExifMetadata {
    /// Camera manufacturer.
    pub make: Option<String>,
    /// Camera model.
    pub model: Option<String>,
    /// Lens model.
    pub lens: Option<String>,
    /// Lens manufacturer, independent of the camera manufacturer.
    #[serde(default)]
    pub lens_make: Option<String>,
    /// Focal length in mm.
    pub focal_length: Option<f32>,
    /// Aperture (f-number).
    pub aperture: Option<f32>,
    /// Shutter speed in seconds.
    pub shutter_speed: Option<f32>,
    /// ISO speed.
    pub iso: Option<u32>,
    /// Date taken.
    pub date_taken: Option<String>,
    /// Exposure compensation.
    pub exposure_compensation: Option<f32>,
    /// Flash fired.
    pub flash: Option<bool>,
    /// Metering mode.
    pub metering_mode: Option<String>,
    /// White balance setting.
    pub white_balance: Option<String>,
    /// GPS coordinates [lat, lon] if available.
    pub gps: Option<[f64; 2]>,
    /// GPS altitude in meters if available.
    #[serde(default)]
    pub gps_altitude_meters: Option<f64>,
    /// Orientation/rotation.
    pub orientation: Option<u16>,
    /// EXIF `Software` (0x131) or, failing that, `ProcessingSoftware`
    /// (0x000b): the editor/firmware stamp read by the edited/SOOC/unknown
    /// provenance heuristic.
    #[serde(default)]
    pub software: Option<String>,
    /// EXIF `Artist` (0x13B), trimmed.
    #[serde(default)]
    pub artist: Option<String>,
    /// EXIF `Copyright` (0x8298): the photographer part, trimmed.
    #[serde(default)]
    pub copyright: Option<String>,
    /// Raw file format.
    pub raw_format: Option<String>,
    /// Additional raw EXIF tags.
    pub raw_tags: HashMap<String, String>,
}

impl ExifMetadata {
    pub fn has_any_data(&self) -> bool {
        self.make.is_some()
            || self.model.is_some()
            || self.lens.is_some()
            || self.lens_make.is_some()
            || self.focal_length.is_some()
            || self.aperture.is_some()
            || self.shutter_speed.is_some()
            || self.iso.is_some()
            || self.date_taken.is_some()
            || self.exposure_compensation.is_some()
            || self.flash.is_some()
            || self.metering_mode.is_some()
            || self.white_balance.is_some()
            || self.gps.is_some()
            || self.gps_altitude_meters.is_some()
            || self.orientation.is_some()
            || self.software.is_some()
            || self.raw_format.is_some()
            || !self.raw_tags.is_empty()
    }

    pub fn has_shooting_data(&self) -> bool {
        self.focal_length.is_some()
            || self.aperture.is_some()
            || self.shutter_speed.is_some()
            || self.iso.is_some()
    }

    pub fn present_field_count(&self) -> usize {
        let mut count = 0usize;
        count += usize::from(self.make.is_some());
        count += usize::from(self.model.is_some());
        count += usize::from(self.lens.is_some());
        count += usize::from(self.focal_length.is_some());
        count += usize::from(self.aperture.is_some());
        count += usize::from(self.shutter_speed.is_some());
        count += usize::from(self.iso.is_some());
        count += usize::from(self.date_taken.is_some());
        count += usize::from(self.exposure_compensation.is_some());
        count += usize::from(self.flash.is_some());
        count += usize::from(self.metering_mode.is_some());
        count += usize::from(self.white_balance.is_some());
        count += usize::from(self.gps.is_some());
        count += usize::from(self.gps_altitude_meters.is_some());
        count += usize::from(self.orientation.is_some());
        count += usize::from(self.software.is_some());
        count += usize::from(self.raw_format.is_some());
        if !self.raw_tags.is_empty() {
            count += 1;
        }
        count
    }
}

/// System information for diagnostics and requirements checking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemInfo {
    /// Application version.
    pub app_version: String,
    /// Operating system.
    pub os: String,
    /// OS version.
    pub os_version: String,
    /// CPU architecture.
    pub arch: String,
    /// Number of CPU cores.
    pub cpu_cores: usize,
    /// Total RAM in MB.
    pub total_ram_mb: u64,
    /// Available RAM in MB.
    pub available_ram_mb: u64,
    /// GPU information (if available).
    pub gpu_info: Option<String>,
    /// GPU memory in MB (if available).
    pub gpu_memory_mb: Option<u64>,
    /// Metal support available (macOS).
    pub has_metal: bool,
    /// Disk space available in MB.
    pub disk_space_mb: u64,
}

impl SystemInfo {
    /// Get current system information.
    pub fn current() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            os_version: "unknown".to_string(),
            arch: std::env::consts::ARCH.to_string(),
            cpu_cores: num_cpus::get(),
            total_ram_mb: 0,
            available_ram_mb: 0,
            gpu_info: None,
            gpu_memory_mb: None,
            has_metal: cfg!(target_os = "macos"),
            disk_space_mb: 0,
        }
    }
}

#[cfg(test)]
#[path = "metadata_scene_label_pinning_tests.rs"]
mod scene_label_pinning_tests;
