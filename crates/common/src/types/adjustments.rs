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

//! Basic adjustment types and the main `DevelopSettings` struct.

use serde::{Deserialize, Serialize};

use crate::types::{
    calibration::CameraCalibration,
    colorist::ColoristSettings,
    colour_mode::ColourMode,
    effects::{GrainSettings, VignetteSettings},
    hdr::HDREditing,
    hsl_perceptual::HslPerceptual,
    lens::LensCorrections,
    masking::{BackgroundMask, BrushPoint, Mask, MaskSummaryEntry, SkyMask, SubjectMask},
    metadata::ExifMetadata,
    native_point_color::NativePointColorSample,
    profiles::{CameraProfile, DynamicRange, FilmSimulation, MonochromeSettings},
    sharpening::OutputSharpening,
    tonal_zones::TonalZoneSet,
    tone_curve::ToneCurveSettings,
    transform::TransformSettings,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct RetouchPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetouchMode {
    Clone,
    #[default]
    Heal,
    /// Corrects red pupils in place; the source point and source mode are unused.
    RedEye,
    /// Fills the spot from its surroundings (content-aware) and heals the
    /// seam; no source: the source point and source mode are unused.
    Remove,
}

impl RetouchMode {
    /// Corrects in place, without a source.
    pub fn in_place(self) -> bool {
        matches!(self, Self::RedEye | Self::Remove)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetouchSourceMode {
    #[default]
    Independent,
    Aligned,
    Perspective,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RetouchStroke {
    pub points: Vec<BrushPoint>,
    pub flow: f32,
}

impl Default for RetouchStroke {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            flow: 100.0,
        }
    }
}

/// Points are fractions of the oriented canvas before flips, perspective and
/// crop, as masks are, and `radius` a fraction of its short side: a crop never
/// moves a spot, and [`RetouchSpot::sanitized`] clamps to the image only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RetouchSpot {
    pub id: String,
    pub enabled: bool,
    pub center: RetouchPoint,
    pub source_point: RetouchPoint,
    pub radius: f32,
    pub feather: f32,
    pub opacity: f32,
    pub mode: RetouchMode,
    pub source_mode: RetouchSourceMode,
    pub source_quad: Option<[RetouchPoint; 4]>,
    pub stroke: Option<RetouchStroke>,
}

impl Default for RetouchSpot {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: true,
            center: RetouchPoint { x: 0.5, y: 0.5 },
            source_point: RetouchPoint { x: 0.6, y: 0.5 },
            radius: 0.03,
            feather: 0.5,
            opacity: 1.0,
            mode: RetouchMode::Heal,
            source_mode: RetouchSourceMode::Independent,
            source_quad: None,
            stroke: None,
        }
    }
}

impl RetouchSpot {
    pub fn sanitized(&self) -> Self {
        let finite = |value: f32, fallback: f32| {
            if value.is_finite() { value } else { fallback }
        };
        let center = RetouchPoint {
            x: finite(self.center.x, 0.5).clamp(0.0, 1.0),
            y: finite(self.center.y, 0.5).clamp(0.0, 1.0),
        };
        // Red eye and Remove correct in place: the source is the target itself.
        let in_place = self.mode.in_place();
        Self {
            id: self.id.clone(),
            enabled: self.enabled,
            center,
            source_point: if in_place {
                center
            } else {
                RetouchPoint {
                    x: finite(self.source_point.x, 0.6).clamp(0.0, 1.0),
                    y: finite(self.source_point.y, 0.5).clamp(0.0, 1.0),
                }
            },
            radius: finite(self.radius, 0.03).clamp(0.001, 0.5),
            feather: finite(self.feather, 0.5).clamp(0.0, 1.0),
            opacity: finite(self.opacity, 1.0).clamp(0.0, 1.0),
            mode: self.mode,
            source_mode: if in_place {
                RetouchSourceMode::Independent
            } else {
                self.source_mode
            },
            source_quad: self.source_quad.filter(|_| !in_place).and_then(|quad| {
                quad.into_iter()
                    .map(|point| {
                        (point.x.is_finite() && point.y.is_finite()).then_some(RetouchPoint {
                            x: point.x,
                            y: point.y,
                        })
                    })
                    .collect::<Option<Vec<_>>>()
                    .and_then(|points| points.try_into().ok())
            }),
            stroke: self.stroke.as_ref().and_then(|stroke| {
                let points = stroke
                    .points
                    .iter()
                    .filter(|point| {
                        point.x.is_finite() && point.y.is_finite() && point.pressure.is_finite()
                    })
                    .map(|point| BrushPoint {
                        x: point.x.clamp(0.0, 1.0),
                        y: point.y.clamp(0.0, 1.0),
                        pressure: point.pressure.clamp(0.0, 1.0),
                        timestamp: point.timestamp,
                    })
                    .collect::<Vec<_>>();
                (!points.is_empty()).then(|| RetouchStroke {
                    points,
                    flow: finite(stroke.flow, 100.0).clamp(0.0, 100.0),
                })
            }),
        }
    }
}

/// Which engine renders the **clarity** slider.
///
/// New edits start on `HybridGate` (`DevelopSettings::user_defaults`).
/// `UnsharpBands`, the type and serde default, is the coupled texture+clarity
/// operator (`redlnx-render` `local_contrast_bands`): an edit stored without
/// the field keeps that engine, byte-invariant. `LocalLaplacian` routes
/// clarity through the fast-local-laplacian port, bit-faithful to darktable,
/// leaving texture on the bands operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClarityMode {
    /// Coupled unsharp-bands texture + clarity (edits made before the hybrid).
    #[default]
    UnsharpBands,
    /// Texture via unsharp-bands, clarity via the local-laplacian port.
    LocalLaplacian,
    /// Texture and clarity on the contrast & texture port (log-EV EIGF
    /// pyramid). Reachable through the sidecar only.
    ContrastTexture,
    /// Contrast & texture with darktable's halo control raised and a per-level
    /// gate that withholds the boost where the level's window spans a strong
    /// edge: the clarity of new edits.
    HybridGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContrastEqualizerSettings {
    pub fine: i32,
    pub coarse: i32,
    pub edge: i32,
}

/// Pre-demosaic highlight-reconstruction algorithm (the render's
/// `operators::highlights` dispatch). A sidecar without the field
/// deserializes to `Opposed`, byte-invariant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HlReconMode {
    /// darktable-style pre-demosaic inpaint-opposed (shipping default).
    #[default]
    Opposed,
    /// Legacy sidecar alias; renders through Opposed.
    Clip,
    /// Legacy sidecar alias; renders through Opposed.
    Luminance,
    /// Legacy sidecar alias; renders through Opposed.
    ColorPropagation,
}

/// Develop settings of one photo, organized by panel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct DevelopSettings {
    /// Authoritative decoded-source fact, rebound by render entry points.
    /// Never comes from a sidecar, style, catalog or frontend payload.
    #[serde(skip)]
    pub rendered_source: bool,
    // ═══════════════════════════════════════════════════════════
    // BASIC ADJUSTMENTS (Tonal)
    // ═══════════════════════════════════════════════════════════
    /// Exposure adjustment (-5.0 to +5.0 stops)
    pub exposure: f32,

    /// Contrast adjustment (-100 to +100)
    pub contrast: i32,

    /// Highlights recovery (-100 to +100)
    pub highlights: i32,

    /// Pre-demosaic highlight-reconstruction algorithm (RedLnx-native,
    /// persisted via `redlnx:HLReconMode`).
    #[serde(default)]
    pub hl_recon_mode: HlReconMode,

    /// Shadows lift (-100 to +100)
    pub shadows: i32,

    /// Whites adjustment (-100 to +100)
    pub whites: i32,

    /// Blacks adjustment (-100 to +100)
    pub blacks: i32,

    // ═══════════════════════════════════════════════════════════
    // WHITE BALANCE (Color Temperature)
    // ═══════════════════════════════════════════════════════════
    /// Color temperature in Kelvin (2000-50000)
    pub temperature: i32,

    /// Tint adjustment (-150 to +150)
    pub tint: i32,

    /// Relative WB temperature for non-raw photos (JPEG/TIFF/PNG), from
    /// `crs:IncrementalTemperature`: signed, roughly `-100..+100`, `0` =
    /// as-shot. Never converted to Kelvin; exclusive with
    /// [`temperature`](Self::temperature) per photo (raw: Kelvin, non-raw:
    /// incremental). `None` for raw or WB-untouched non-raw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incremental_temperature: Option<f32>,

    /// Relative WB tint for non-raw photos (`crs:IncrementalTint`), same
    /// terms as [`incremental_temperature`](Self::incremental_temperature).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incremental_tint: Option<f32>,

    // ═══════════════════════════════════════════════════════════
    // PRESENCE (Texture & Color)
    // ═══════════════════════════════════════════════════════════
    /// Texture adjustment (-100 to +100)
    pub texture: i32,

    /// Clarity adjustment (-100 to +100)
    pub clarity: i32,

    /// Which engine renders the clarity slider (default: coupled unsharp-bands).
    #[serde(default)]
    pub clarity_mode: ClarityMode,

    #[serde(default)]
    pub contrast_equalizer: ContrastEqualizerSettings,

    /// Imported negative `crs:Clarity`, translated to Bloom + Soften at XMP
    /// import. `None` for native or positive clarity. Recorded only, never
    /// re-exported as `crs:Clarity`: the two engines' negative clarities differ.
    #[serde(default)]
    pub clarity_lr_translated: Option<i32>,

    /// Dehaze adjustment (-100 to +100)
    pub dehaze: i32,

    /// Vibrance adjustment (-100 to +100)
    pub vibrance: i32,

    /// Saturation adjustment (-100 to +100)
    pub saturation: i32,

    /// Contrast on the chroma axis (-100 to +100): a pivot-slope on CAM M, so
    /// dull and saturated separate instead of scaling together.
    #[serde(default)]
    pub chroma_contrast: i32,

    /// User-defined tonal zones: custom EV boundaries/transitions plus a
    /// per-zone chroma amount on the EV plane the chroma map reads. Empty
    /// adds no zone term.
    #[serde(default)]
    pub tonal_zones: TonalZoneSet,

    /// Photo-specific film look, resolved from the bundled/user pack registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_pack: Option<String>,
    /// How much of `look_pack` the photo takes, `0..=1`; absent = all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_pack_amount: Option<f32>,

    // ═══════════════════════════════════════════════════════════
    // TONE CURVE (Point curves included)
    // ═══════════════════════════════════════════════════════════
    /// RGB point curve [(input, output), ...]
    pub tone_curve: Vec<(f32, f32)>,

    /// Full tone curve settings (parametric + RGB channels)
    pub tone_curve_settings: ToneCurveSettings,

    // ═══════════════════════════════════════════════════════════
    // HSL (Per-Color Adjustments)
    // ═══════════════════════════════════════════════════════════
    /// HSL adjustments for 8 color ranges
    pub hsl: HSLAdjustments,

    /// The Perceptual mode's equalizer, rendered after `hsl` whatever the
    /// colour mode. Absent from a stored develop at identity.
    #[serde(default, skip_serializing_if = "HslPerceptual::is_identity")]
    pub hsl_perceptual: HslPerceptual,

    /// The Colorist mode's six colours, rendered after `calibration` whatever
    /// the colour mode. Absent from a stored develop at its default.
    #[serde(default, skip_serializing_if = "ColoristSettings::is_default")]
    pub colorist: ColoristSettings,

    /// Which colour panels the editor shows. The render never reads it: every
    /// pixel hash and cache key leaves it out (`render_view`).
    #[serde(default, skip_serializing_if = "ColourMode::is_classic")]
    pub colour_mode: ColourMode,

    // ═══════════════════════════════════════════════════════════
    // SPLIT TONING / COLOR GRADING
    // ═══════════════════════════════════════════════════════════
    /// Color grading for shadows
    pub shadows_tint: ColorGrading,

    /// Color grading for highlights
    pub highlights_tint: ColorGrading,

    /// Color grading for midtones
    #[serde(default)]
    pub midtones_tint: ColorGrading,

    /// Global color grading
    #[serde(default)]
    pub global_tint: ColorGrading,

    /// crs: Point Color payload preserved as raw entries.
    #[serde(default)]
    pub point_colors: Option<PointColorPayload>,

    /// RedLnx-native Point Color over the whole frame, applied right after
    /// Color Grading. The crs: payload above stays separate and untouched.
    #[serde(default)]
    pub native_point_colors: Vec<NativePointColorSample>,

    /// Blending between grading regions (0-100)
    #[serde(default)]
    pub color_grading_blending: i32,

    /// Balance between shadows and highlights (-100 to +100)
    pub split_toning_balance: i32,

    // ═══════════════════════════════════════════════════════════
    // DETAIL (Capture Sharpening & Noise)
    // ═══════════════════════════════════════════════════════════
    /// Capture sharpening settings
    pub sharpening: SharpeningSettings,

    /// Richardson-Lucy capture sharpening, persisted via the
    /// `redlnx:CaptureSharpen*` XMP attrs.
    #[serde(default)]
    pub capture_sharpen: CaptureSharpenSettings,

    /// Luminance noise reduction
    pub noise_reduction: NoiseReduction,

    /// Color noise reduction
    pub color_noise_reduction: ColorNoiseReduction,

    /// AI raw denoise (RawNIND UNet at the camera-linear seam), persisted via
    /// `redlnx:AiDenoise*`.
    #[serde(default)]
    pub ai_denoise: AiDenoise,

    // ═══════════════════════════════════════════════════════════
    // LENS CORRECTIONS
    // ═══════════════════════════════════════════════════════════
    /// Full lens correction settings
    pub lens_corrections: LensCorrections,

    // ═══════════════════════════════════════════════════════════
    // TRANSFORM (Perspective & Crop)
    // ═══════════════════════════════════════════════════════════
    /// Transform settings (crop, rotation, perspective)
    pub transform: TransformSettings,

    // ═══════════════════════════════════════════════════════════
    // EFFECTS
    // ═══════════════════════════════════════════════════════════
    /// Post-crop vignette
    pub post_crop_vignette: VignetteSettings,

    /// Film grain simulation
    pub grain: GrainSettings,

    /// Lens Blur panel settings.
    #[serde(default)]
    pub lens_blur: Option<crate::LensBlurSettings>,

    /// Soften (Orton effect) glow, persisted via `redlnx:Soften*`. Always
    /// present so the Manual Edit sliders drive it; `enabled: false` (default)
    /// is a no-op.
    #[serde(default)]
    pub soften: crate::SoftenSettings,

    /// Bloom (highlight glow), persisted via `redlnx:Bloom*`. `enabled: false`
    /// (default) is a no-op.
    #[serde(default)]
    pub bloom: crate::BloomSettings,

    /// Halation (warm film highlight glow), persisted via `redlnx:Halation*`.
    /// `enabled: false` (default) is a no-op.
    #[serde(default)]
    pub halation: crate::HalationSettings,

    #[serde(default)]
    pub anamorphic: crate::AnamorphicSettings,
    #[serde(default)]
    pub pro_mist: crate::ProMistSettings,
    #[serde(default)]
    pub dark_orton: crate::DarkOrtonSettings,
    #[serde(default)]
    pub crisp: crate::CrispSettings,
    #[serde(default)]
    pub light_wrap: crate::LightWrapSettings,
    #[serde(default)]
    pub bleach_bypass: crate::BleachBypassSettings,
    #[serde(default)]
    pub split_toning: crate::SplitToning,
    #[serde(default)]
    pub colorize: crate::ColorizeSettings,

    // ═══════════════════════════════════════════════════════════
    // CAMERA PROFILE & FILM SIMULATIONS
    // ═══════════════════════════════════════════════════════════
    /// Selected camera profile
    pub camera_profile: CameraProfile,

    /// Source XMP spelling and the parsed selection it belongs to. Preserved
    /// across non-profile edits; a different selection invalidates the spelling.
    #[serde(default)]
    pub camera_profile_source: Option<(CameraProfile, String)>,

    /// Resolved local profile data for a render. Persist only the profile's
    /// selection; never embed user-supplied profile tables in saved adjustments.
    #[serde(skip)]
    pub dcp_look: Option<std::sync::Arc<super::dcp::DcpLook>>,

    /// Camera manufacturer
    pub camera_make: Option<String>,

    /// Camera model
    pub camera_model: Option<String>,

    /// Fujifilm film simulation (if applicable)
    pub film_simulation: Option<FilmSimulation>,

    /// Film simulation strength (-100 to +100)
    pub film_simulation_strength: i32,

    /// Dynamic Range setting
    pub dynamic_range: DynamicRange,

    /// Highlight Tone (Fujifilm -2 to +4)
    pub highlight_tone: i32,

    /// Shadow Tone (Fujifilm -2 to +4)
    pub shadow_tone: i32,

    /// Color setting (Fujifilm -4 to +4)
    pub film_color: i32,

    /// Sharpness setting (Fujifilm -4 to +4)
    pub film_sharpness: i32,

    /// Noise Reduction (Fujifilm -4 to +4)
    pub film_noise_reduction: i32,

    /// Monochrome filter settings
    pub monochrome_settings: Option<MonochromeSettings>,

    /// Explicit `crs:ConvertToGrayscale` flag.
    #[serde(default)]
    pub convert_to_grayscale: bool,
    /// Desaturate before grading, retaining subsequent colour edits for a toned B&W.
    #[serde(default)]
    pub colorize_grayscale: bool,

    // ═══════════════════════════════════════════════════════════
    // CAMERA CALIBRATION
    // ═══════════════════════════════════════════════════════════
    /// Camera calibration panel settings
    pub calibration: CameraCalibration,

    // ═══════════════════════════════════════════════════════════
    // OUTPUT SHARPENING
    // ═══════════════════════════════════════════════════════════
    /// Output sharpening for export
    pub output_sharpening: OutputSharpening,

    // ═══════════════════════════════════════════════════════════
    // HDR EDITING
    // ═══════════════════════════════════════════════════════════
    /// HDR editing settings
    pub hdr: HDREditing,

    // ═══════════════════════════════════════════════════════════
    // MASKING SYSTEM
    // ═══════════════════════════════════════════════════════════
    /// Photo-specific Heal/Clone operations. Empty is the exact identity.
    #[serde(default)]
    pub spots: Vec<RetouchSpot>,

    /// All applied masks
    pub masks: Vec<Mask>,

    /// Subject/people masks
    pub subject_masks: Vec<SubjectMask>,

    /// Sky mask (auto-detected)
    pub sky_mask: Option<SkyMask>,

    /// Background mask
    pub background_mask: Option<BackgroundMask>,

    // ═══════════════════════════════════════════════════════════
    // EXIF / METADATA
    // ═══════════════════════════════════════════════════════════
    /// ISO from EXIF
    pub iso: Option<u32>,

    /// Focal length in mm
    pub focal_length: Option<f32>,

    /// Aperture (f-stop)
    pub aperture: Option<f32>,

    /// Exposure time in seconds
    pub exposure_time: Option<f32>,

    /// Flash used
    pub flash_used: Option<bool>,

    /// Star rating from XMP or lrcat when available.
    #[serde(default)]
    pub rating: Option<i8>,

    /// Color label from XMP or lrcat when available.
    #[serde(default)]
    pub label: Option<String>,

    /// Pick flag from XMP or lrcat when available: -1 rejected, 0 unflagged, 1 picked.
    #[serde(default)]
    pub pick_status: Option<i8>,

    // ═══════════════════════════════════════════════════════════
    // MACHINE WRITES
    // ═══════════════════════════════════════════════════════════
    /// What the Auto, a style, a paste or a set match left on the levers
    /// above (`redlnx:Record`): a lever still on its writer's value is not
    /// the photographer's. The render never reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<crate::DevelopRecord>,

    /// The Mood controls this photo stands at and what they added to the
    /// levers above (`redlnx:Mood`). The render never reads it: the levers
    /// already carry the Mood.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mood: Option<crate::MoodState>,
}

impl DevelopSettings {
    pub fn is_toned(&self) -> bool {
        self.convert_to_grayscale && self.colorize_grayscale
    }

    pub fn is_strict_blackwhite(&self) -> bool {
        self.convert_to_grayscale && !self.colorize_grayscale
    }

    /// The develop as the render reads it: `colour_mode` only picks panels and
    /// `record` only names who wrote each lever, so a key over the develop
    /// folds this view and neither a mode switch nor a write moves it.
    pub fn render_view(&self) -> std::borrow::Cow<'_, Self> {
        if self.colour_mode.is_classic() && self.record.is_none() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut view = self.clone();
        view.colour_mode = ColourMode::default();
        view.record = None;
        std::borrow::Cow::Owned(view)
    }

    /// Create new adjustments with defaults
    pub fn new() -> Self {
        Self::default()
    }

    /// True when this edit is black-&-white: a mono camera profile, a mono film
    /// simulation, or `convert_to_grayscale`. The decision-plan B&W signal,
    /// broader than the writer's Fuji-workflow `is_monochrome_adjustments`.
    pub fn is_blackwhite(&self) -> bool {
        self.convert_to_grayscale
            || crate::types::profiles::is_monochrome_profile(&self.camera_profile)
            || self
                .film_simulation
                .as_ref()
                .is_some_and(crate::types::profiles::is_monochrome_film_simulation)
    }

    /// Compact per-mask summary of every mask on this photo, in document order
    /// (typed slots first, then `masks`). Each mask counts once: the parser
    /// routes a mask to a typed slot or to `masks`, never both. Stored in the
    /// training sample (see [`MaskSummaryEntry`]).
    pub fn mask_summary(&self) -> Vec<MaskSummaryEntry> {
        let mut summary = Vec::new();
        if let Some(sky) = &self.sky_mask {
            summary.push(MaskSummaryEntry::from_sky(sky));
        }
        for subject in &self.subject_masks {
            summary.push(MaskSummaryEntry::from_subject(subject));
        }
        if let Some(background) = &self.background_mask {
            summary.push(MaskSummaryEntry::from_background(background));
        }
        for mask in &self.masks {
            summary.push(MaskSummaryEntry::from_mask(mask));
        }
        summary
    }

    /// Convert to ML vector (normalized values)
    pub fn to_vec(&self) -> Vec<f32> {
        vec![
            // Basic (6) — all normalized to approximately [-1, 1]
            self.exposure / 5.0,
            self.contrast as f32 / 100.0,
            self.highlights as f32 / 100.0,
            self.shadows as f32 / 100.0,
            self.whites as f32 / 100.0,
            self.blacks as f32 / 100.0,
            // WB (2): temperature over [2000K, 50000K] maps to [0, 1]; unset (0)
            // maps to 0.0.
            (self.temperature.max(0) as f32 - 2000.0).max(0.0) / 48000.0,
            self.tint as f32 / 150.0,
            // Presence (5)
            self.texture as f32 / 100.0,
            self.clarity as f32 / 100.0,
            self.dehaze as f32 / 100.0,
            self.vibrance as f32 / 100.0,
            self.saturation as f32 / 100.0,
            // Split toning balance (1)
            self.split_toning_balance as f32 / 100.0,
        ]
    }

    /// The baseline of a photo with no sidecar (develop-open, batch, export).
    /// Distinct from [`Default`], which must stay the serde neutral so a
    /// sidecar missing a field deserializes as written. `Default`'s
    /// `camera_profile` (`AdobeStandard`) is shaped, not flat: a render that
    /// needs the flat identity (style-extraction LUT fit, local-mask chroma
    /// identity) names `AdobeNeutral` explicitly.
    ///
    /// Cold start: Standard profile, Color NR 25/50/50, ISO-aware Luminance
    /// NR seed (`auto_iso`, amount from the bundled darktable noiseprofiles)
    /// and early-pipeline Richardson-Lucy (`early_pipeline`, inert until
    /// Capture Sharpen Amount > 0). Any sidecar value wins.
    ///
    /// Color NR is on at every cold start, independent of Auto ISO; Color
    /// Amount 0 falls back to the ISO-aware chroma seed.
    pub fn user_defaults() -> Self {
        let mut adj = Self {
            camera_profile: CameraProfile::CanonStandard,
            color_noise_reduction: ColorNoiseReduction {
                amount: 25,
                detail: 50,
                smoothness: 50,
            },
            // The type default stays `UnsharpBands` so a stored edit without
            // the field keeps its engine; the XMP writer records any other mode.
            clarity_mode: ClarityMode::HybridGate,
            ..Self::default()
        };
        adj.noise_reduction.auto_iso = true;
        adj.capture_sharpen.early_pipeline = true;
        adj
    }

    /// Fill missing shooting metadata from the file's EXIF; a present value
    /// wins. These five fields are capture identity, not develop state (no paste
    /// group carries them; the XMP writer skips them), so a sidecar carries
    /// them only when a third-party editor wrote it.
    pub fn fill_capture_metadata_from(&mut self, exif: &ExifMetadata) {
        if self.iso.is_none() {
            self.iso = exif.iso;
        }
        if self.focal_length.is_none() {
            self.focal_length = exif.focal_length;
        }
        if self.aperture.is_none() {
            self.aperture = exif.aperture;
        }
        if self.exposure_time.is_none() {
            self.exposure_time = exif.shutter_speed;
        }
        if self.flash_used.is_none() {
            self.flash_used = exif.flash;
        }
    }
}

/// HSL adjustments for 8 color ranges
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct HSLAdjustments {
    pub red: HSLChannel,
    pub orange: HSLChannel,
    pub yellow: HSLChannel,
    pub green: HSLChannel,
    pub aqua: HSLChannel,
    pub blue: HSLChannel,
    pub purple: HSLChannel,
    pub magenta: HSLChannel,
}

/// Individual HSL channel
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct HSLChannel {
    /// Hue shift (-100 to +100)
    pub hue: i32,
    /// Saturation (-100 to +100)
    pub saturation: i32,
    /// Luminance (-100 to +100)
    pub luminance: i32,
}

/// Color grading for shadows/highlights
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ColorGrading {
    /// Hue (0-360)
    pub hue: i32,
    /// Saturation (0-100)
    pub saturation: i32,
    /// Luminance (-100 to +100)
    pub luminance: i32,
}

/// crs: Point Color payload preserved without lossy interpretation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PointColorPayload {
    /// Raw `crs:PointColors` entries.
    #[serde(default)]
    pub entries: Vec<String>,
    /// Per-entry color variance values when present.
    #[serde(default)]
    pub variances: Vec<f32>,
    /// The entries were converted to native samples: they stay untouched for
    /// the sidecar round-trip and RedLnx does not render them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub translated: bool,
}

/// Sharpening settings (capture)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SharpeningSettings {
    pub amount: i32,  // 0-150
    pub radius: f32,  // 0.5-3.0
    pub detail: i32,  // 0-100
    pub masking: i32, // 0-100
}

impl Default for SharpeningSettings {
    fn default() -> Self {
        Self {
            amount: 60,
            radius: 0.5,
            detail: 25,
            masking: 0,
        }
    }
}

/// Richardson-Lucy capture sharpening (deconvolution), the native sibling of
/// `SharpeningSettings`. Persisted as `redlnx:CaptureSharpen*`, never as crs:
/// fields, so third-party readers ignore it. Drives
/// `render::operators::detail::capture_sharpen`; `amount == 0` is a no-op.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CaptureSharpenSettings {
    /// Run the Richardson-Lucy pass in the early linear segment instead of the
    /// late detail tail. Off in `Default`, on in `user_defaults`.
    #[serde(default)]
    pub early_pipeline: bool,
    /// Blend strength 0-100 (mapped to the `[0,1]` lerp weight); 0 = OFF.
    pub amount: i32,
    /// PSF gaussian sigma in px (lens+AA blur; clamped to `[0.5, 2.4]`).
    pub sigma: f32,
    /// Richardson-Lucy iterations (few; clamped to `[0, 20]`).
    pub iterations: i32,
}

impl Default for CaptureSharpenSettings {
    fn default() -> Self {
        // Off (amount 0); sigma/iterations are preset so raising Amount alone
        // gives a sane deconvolution.
        Self {
            early_pipeline: false,
            amount: 0,
            sigma: 0.7,
            iterations: 10,
        }
    }
}

/// Luminance noise reduction
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NoiseReduction {
    pub luminance: i32,          // 0-100
    pub luminance_detail: i32,   // 0-100
    pub luminance_contrast: i32, // 0-100
    /// RedLnx luma filter support: 0 preserves the base radius, 100 doubles it.
    pub smoothness: i32, // 0-100; preserved in JSON/XMP, not a `crs:` slider
    /// ISO-aware auto-seed: when `true`, the NR operator seeds a zero Luminance
    /// and Color amount from the EXIF ISO via the Poisson-Gauss noise model
    /// (`redlnx-render::noise_model`); a non-zero slider overrides the seed.
    #[serde(default)]
    pub auto_iso: bool,
}

impl Default for NoiseReduction {
    fn default() -> Self {
        // Detail 50 keeps half the detail, so raising Smoothing blurs noise
        // without erasing texture; Detail 0 would make `eff_detail = 0`, a pure
        // gaussian blur. Inert while `luminance <= 0` (`apply_luma` returns).
        Self {
            luminance: 0,
            luminance_detail: 50,
            luminance_contrast: 0,
            smoothness: 0,
            auto_iso: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiDenoiseModel {
    #[default]
    TreeNet,
    Ansel,
    RawNind,
}

impl AiDenoiseModel {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::TreeNet => "tree_net",
            Self::Ansel => "ansel",
            Self::RawNind => "raw_nind",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "tree_net" => Some(Self::TreeNet),
            "ansel" => Some(Self::Ansel),
            "raw_nind" => Some(Self::RawNind),
            _ => None,
        }
    }
}

/// The selected model is part of the photo's edit, so a new application default
/// never changes the meaning of a previously saved denoising adjustment.
///
/// `enabled` decides whether the network runs; `strength` only blends its
/// full-strength output against the original after inference. That split
/// makes the result cacheable (`redlnx-render::denoise_plane`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub struct AiDenoise {
    pub enabled: bool,
    /// 0-100 blend of the denoised buffer against the original.
    pub strength: f32,
    #[serde(default)]
    pub model: AiDenoiseModel,
}

impl AiDenoise {
    /// The 0..1 blend the render operator takes. Off ⇒ exactly `0.0`, the
    /// value the operator's bit-identical no-op contract keys on.
    pub fn render_strength(self) -> f32 {
        if self.enabled {
            (self.strength / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Color noise reduction
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ColorNoiseReduction {
    pub amount: i32,     // 0-100
    pub detail: i32,     // 0-100
    pub smoothness: i32, // 0-100
}

/// Compact preview of the most common adjustment sliders for UI display.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct StyleAdjustmentPreview {
    pub exposure: f32,
    pub contrast: i32,
    pub highlights: i32,
    pub shadows: i32,
    pub whites: i32,
    pub blacks: i32,
    pub texture: i32,
    pub clarity: i32,
    pub dehaze: i32,
    pub vibrance: i32,
    pub saturation: i32,
    pub temperature: i32,
    pub tint: i32,
    pub sharpness: i32,
    pub luminance_noise_reduction: i32,
    pub color_noise_reduction: i32,
}

#[cfg(test)]
#[path = "adjustments_user_defaults_tests.rs"]
mod user_defaults_tests;
