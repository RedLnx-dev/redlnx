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

//! Comprehensive masking types for selective adjustments.
//!
//! This module provides types for various mask types including AI-powered
//! subject/sky detection, geometric masks, brush masks, and range masks.

use serde::{Deserialize, Serialize};

use crate::{NativePointColorSample, PointColorPayload};

/// Deterministic self-attribution marker for masks RedLnx authors.
///
/// Every mask RedLnx generates (the semantic Sky/Subject/Background masks of
/// the replicate path, not user masks it preserves) gets a `crs:MaskID`
/// starting with this sentinel, so training can drop RedLnx's own masks
/// instead of learning them as the photographer's edits.
///
/// The sentinel stays in the UUID hex alphabet, so readers keep the id as an
/// opaque UUID and no foreign XMP attribute is needed. A random UUIDv4
/// collides ~1 in 16^6 per mask: a hygiene heuristic, not provenance proof.
pub const REDLNX_MASK_ID_PREFIX: &str = "ed17ed";

/// Generate a fresh, self-attributed `crs:MaskID` for a RedLnx-authored mask:
/// a v4 UUID whose leading hex chars are overwritten with [`REDLNX_MASK_ID_PREFIX`];
/// the remaining random bits keep it unique.
pub fn redlnx_mask_id() -> String {
    let mut id = uuid::Uuid::new_v4().to_string();
    // `to_string()` is lowercase hex with hyphens at fixed offsets; the first
    // group is 8 hex chars, so overwriting the leading 6 leaves the hyphens and
    // the rest of the random bits intact.
    id.replace_range(0..REDLNX_MASK_ID_PREFIX.len(), REDLNX_MASK_ID_PREFIX);
    id
}

/// True when `id` carries the [`redlnx_mask_id`] marker (case-insensitive:
/// hex casing is not normative).
pub fn is_redlnx_emitted_mask_id(id: &str) -> bool {
    id.get(..REDLNX_MASK_ID_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(REDLNX_MASK_ID_PREFIX))
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Per-mask summary of a develop's local corrections.
///
/// The model drops mask geometry to stay small, and what is not captured at
/// train time is lost once the catalog is gone. These few tens of bytes (what,
/// on which target, with which behavior and key values) let a mask-usage
/// policy be learned later without retraining. Aggregate, never per-pixel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MaskSummaryEntry {
    /// Mask family: sky / subject / background / radial / linear / brush /
    /// range / depth-range / combined.
    pub kind: String,
    /// Semantic target when the family carries one (sky / subject / background);
    /// `None` for geometric / range / brush masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Mask selection inverted (subtract-like behavior).
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverted: bool,
    /// Combination mode for combined-mask stacks (add / subtract / intersect /
    /// overlap); `None` for single masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combine: Option<String>,
    /// Non-zero key local adjustments `(slider, value)`, tonal / WB / presence
    /// core only, so the entry stays tens of bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adjustments: Vec<(String, f32)>,
}

/// Order-stable key sliders a [`MaskSummaryEntry`] records when non-zero:
/// tonal, WB and presence, the dominant intent of a local correction. The long
/// tail (hue, toning, grain, sharpness, NR, moire, defringe, curves) is left
/// out to stay compact.
fn key_mask_adjustments(adj: &MaskAdjustments) -> Vec<(String, f32)> {
    // (name, accessor-fn) lookup table; a type alias wouldn't improve clarity.
    #[allow(clippy::type_complexity)]
    const KEYS: [(&str, fn(&MaskAdjustments) -> f32); 13] = [
        ("exposure", |a| a.exposure),
        ("contrast", |a| a.contrast),
        ("highlights", |a| a.highlights),
        ("shadows", |a| a.shadows),
        ("whites", |a| a.whites),
        ("blacks", |a| a.blacks),
        ("temperature", |a| a.temperature),
        ("tint", |a| a.tint),
        ("saturation", |a| a.saturation),
        ("vibrance", |a| a.vibrance),
        ("clarity", |a| a.clarity),
        ("texture", |a| a.texture),
        ("dehaze", |a| a.dehaze),
    ];
    KEYS.iter()
        .filter_map(|(name, get)| {
            let value = get(adj);
            (value.is_finite() && value != 0.0).then(|| ((*name).to_string(), value))
        })
        .collect()
}

impl MaskSummaryEntry {
    fn new(kind: &str, target: Option<&str>, inverted: bool, adj: &MaskAdjustments) -> Self {
        Self {
            kind: kind.to_string(),
            target: target.map(str::to_string),
            inverted,
            combine: None,
            adjustments: key_mask_adjustments(adj),
        }
    }

    /// Summarize a single typed sky mask.
    pub fn from_sky(m: &SkyMask) -> Self {
        Self::new("sky", Some("sky"), m.invert, &m.adjustments)
    }

    /// Summarize a single typed subject mask.
    pub fn from_subject(m: &SubjectMask) -> Self {
        Self::new("subject", Some("subject"), m.invert, &m.adjustments)
    }

    /// Summarize a single typed background mask.
    pub fn from_background(m: &BackgroundMask) -> Self {
        Self::new("background", Some("background"), m.invert, &m.adjustments)
    }

    /// Summarize any [`Mask`] variant (used for the generic `masks` overflow).
    pub fn from_mask(mask: &Mask) -> Self {
        match mask {
            Mask::Sky(m) => Self::from_sky(m),
            Mask::Subject(m) => Self::from_subject(m),
            Mask::Background(m) => Self::from_background(m),
            Mask::Radial(m) => Self::new("radial", None, m.invert, &m.adjustments),
            Mask::Linear(m) => Self::new("linear", None, m.invert, &m.adjustments),
            Mask::Brush(m) => Self::new("brush", None, false, &m.adjustments),
            Mask::Range(m) => Self::new(
                "range",
                None,
                m.color_range.invert || m.luminance_range.invert,
                &m.adjustments,
            ),
            Mask::DepthRange(m) => Self::new("depth-range", Some("depth"), false, &m.adjustments),
            Mask::Combined(m) => {
                let mut entry = Self::new("combined", None, false, &m.adjustments);
                entry.combine = Some(
                    match m.mode {
                        MaskCombinationMode::Intersect => "intersect",
                        MaskCombinationMode::Add => "add",
                        MaskCombinationMode::Subtract => "subtract",
                        MaskCombinationMode::Overlap => "overlap",
                    }
                    .to_string(),
                );
                entry
            }
        }
    }
}

/// Base trait for all mask types (represented as enum for serialization).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
// Boxing the largest variant would change this public enum's API/pattern-matching.
#[allow(clippy::large_enum_variant)]
pub enum Mask {
    /// AI-powered subject detection mask.
    Subject(SubjectMask),
    /// AI landscape-region mask: the sky, or another plane of the same pass.
    Sky(SkyMask),
    /// Background selection mask (inverse of subject).
    Background(BackgroundMask),
    /// Radial gradient mask.
    Radial(RadialMask),
    /// Linear gradient mask.
    Linear(LinearMask),
    /// Freehand brush mask.
    Brush(BrushMask),
    /// Color/luminance range mask.
    Range(RangeMask),
    /// Relative-depth range mask backed by a cached depth raster.
    DepthRange(DepthRangeMask),
    /// Combined/intersected masks.
    Combined(CombinedMask),
}

/// Short side, for a 3:2 frame, of the producer raster a legacy semantic
/// `feather` radius was measured on: BiRefNet (Subject, Background) is 1024 on
/// the long side, UperNet (Sky) 768.
pub const LEGACY_SUBJECT_RASTER_SHORT_SIDE: f32 = 1024.0 * 2.0 / 3.0;
pub const LEGACY_SKY_RASTER_SHORT_SIDE: f32 = 768.0 * 2.0 / 3.0;

/// AI-powered subject detection mask for people/objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "SubjectMaskRecord")]
pub struct SubjectMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Mask density/opacity (0-100).
    pub density: f32,
    /// Invert the mask selection.
    pub invert: bool,
    /// Specific subject options for people.
    pub people_options: PeopleMaskOptions,
    /// What the mask selects; absent in masks saved before people and object selections.
    #[serde(default, skip_serializing_if = "SubjectSelection::is_subject")]
    pub selection: SubjectSelection,
    /// Mask adjustments applied within this mask.
    pub adjustments: MaskAdjustments,
}

/// A stored [`SubjectMask`], which may still carry the legacy `feather`.
#[derive(Deserialize)]
struct SubjectMaskRecord {
    id: String,
    name: String,
    enabled: bool,
    #[serde(default)]
    feather: f32,
    density: f32,
    invert: bool,
    people_options: PeopleMaskOptions,
    #[serde(default)]
    selection: SubjectSelection,
    adjustments: MaskAdjustments,
}

impl From<SubjectMaskRecord> for SubjectMask {
    fn from(record: SubjectMaskRecord) -> Self {
        Self {
            id: record.id,
            name: record.name,
            enabled: record.enabled,
            density: record.density,
            invert: record.invert,
            people_options: record.people_options,
            selection: record.selection,
            adjustments: record
                .adjustments
                .with_legacy_feather(record.feather, LEGACY_SUBJECT_RASTER_SHORT_SIDE),
        }
    }
}

impl Default for SubjectMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Subject".to_string(),
            enabled: true,
            density: 100.0,
            invert: false,
            people_options: PeopleMaskOptions::default(),
            selection: SubjectSelection::Subject,
            adjustments: MaskAdjustments::default(),
        }
    }
}

impl SubjectMask {
    /// Drawn from its own raster (a click, a person's parts or an object)
    /// rather than the shared salient-subject layer.
    pub fn owns_raster(&self) -> bool {
        !self.selection.is_subject() || is_redlnx_emitted_mask_id(&self.id)
    }
}

/// The legacy edge of a Sky mask, and of an imported one without `Feather`.
pub const LEGACY_SKY_FEATHER_PX: f32 = 15.0;
/// The legacy edge of an imported Subject or Background mask without `Feather`.
pub const LEGACY_SUBJECT_FEATHER_PX: f32 = 10.0;

/// AI-powered sky detection mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "SkyMaskRecord")]
pub struct SkyMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Mask density (0-100).
    pub density: f32,
    /// Include sky gradation/horizon.
    pub include_horizon: bool,
    /// Horizon blend width in pixels.
    pub horizon_blend: f32,
    /// Invert mask (select ground instead of sky).
    pub invert: bool,
    /// The landscape plane selected; absent in masks saved before regions.
    #[serde(default, skip_serializing_if = "LandscapeRegion::is_sky")]
    pub region: LandscapeRegion,
    /// Mask adjustments applied within this mask.
    pub adjustments: MaskAdjustments,
}

/// A stored [`SkyMask`], which may still carry the legacy `feather`.
#[derive(Deserialize)]
struct SkyMaskRecord {
    id: String,
    name: String,
    enabled: bool,
    #[serde(default)]
    feather: f32,
    density: f32,
    include_horizon: bool,
    horizon_blend: f32,
    invert: bool,
    #[serde(default)]
    region: LandscapeRegion,
    adjustments: MaskAdjustments,
}

impl From<SkyMaskRecord> for SkyMask {
    fn from(record: SkyMaskRecord) -> Self {
        Self {
            id: record.id,
            name: record.name,
            enabled: record.enabled,
            density: record.density,
            include_horizon: record.include_horizon,
            horizon_blend: record.horizon_blend,
            invert: record.invert,
            region: record.region,
            adjustments: record
                .adjustments
                .with_legacy_feather(record.feather, LEGACY_SKY_RASTER_SHORT_SIDE),
        }
    }
}

impl Default for SkyMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Sky".to_string(),
            enabled: true,
            density: 100.0,
            include_horizon: true,
            horizon_blend: 50.0,
            invert: false,
            region: LandscapeRegion::Sky,
            adjustments: MaskAdjustments::default()
                .with_legacy_feather(LEGACY_SKY_FEATHER_PX, LEGACY_SKY_RASTER_SHORT_SIDE),
        }
    }
}

/// A plane of the UperNet landscape pass, one per `crs:` landscape category:
/// each groups ADE20K classes, and one run produces all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LandscapeRegion {
    #[default]
    Sky,
    /// Mountain, hill, rock.
    Mountains,
    /// Sea, water, river, lake, waterfall.
    Water,
    /// Tree, grass, plant, field, flower, palm.
    Vegetation,
    /// Earth, land, sand.
    NaturalGround,
    /// Road, path.
    ArtificialGround,
    /// Building, house, wall, fence, bridge, skyscraper, tower.
    Architecture,
}

impl LandscapeRegion {
    /// In the order of the model's `regions` planes.
    pub const ALL: [Self; 7] = [
        Self::Sky,
        Self::Mountains,
        Self::Water,
        Self::Vegetation,
        Self::NaturalGround,
        Self::ArtificialGround,
        Self::Architecture,
    ];

    pub fn is_sky(&self) -> bool {
        *self == Self::Sky
    }

    /// `crs:MaskSubCategoryID` of the landscape mask (`MaskSubType` 0).
    pub fn crs_category(self) -> i32 {
        match self {
            Self::Architecture => 50001,
            Self::Mountains => 50002,
            Self::ArtificialGround => 50003,
            Self::NaturalGround => 50004,
            Self::Vegetation => 50005,
            Self::Sky => 50006,
            Self::Water => 50007,
        }
    }

    pub fn from_crs_category(category: i32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|region| region.crs_category() == category)
    }
}

/// Background selection mask (inverse of subject).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "BackgroundMaskRecord")]
pub struct BackgroundMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Mask density (0-100).
    pub density: f32,
    /// Reference subject mask ID (if linked).
    pub linked_subject_id: Option<String>,
    /// Select the subject instead (crs: inverted Background).
    pub invert: bool,
    /// Mask adjustments applied within this mask.
    pub adjustments: MaskAdjustments,
}

/// A stored [`BackgroundMask`], which may still carry the legacy `feather`.
#[derive(Deserialize)]
struct BackgroundMaskRecord {
    id: String,
    name: String,
    enabled: bool,
    #[serde(default)]
    feather: f32,
    density: f32,
    linked_subject_id: Option<String>,
    #[serde(default)]
    invert: bool,
    adjustments: MaskAdjustments,
}

impl From<BackgroundMaskRecord> for BackgroundMask {
    fn from(record: BackgroundMaskRecord) -> Self {
        Self {
            id: record.id,
            name: record.name,
            enabled: record.enabled,
            density: record.density,
            linked_subject_id: record.linked_subject_id,
            invert: record.invert,
            adjustments: record
                .adjustments
                .with_legacy_feather(record.feather, LEGACY_SUBJECT_RASTER_SHORT_SIDE),
        }
    }
}

impl Default for BackgroundMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Background".to_string(),
            enabled: true,
            density: 100.0,
            linked_subject_id: None,
            invert: false,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Radial gradient mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RadialMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Center X position (0-1 normalized).
    pub center_x: f32,
    /// Center Y position (0-1 normalized).
    pub center_y: f32,
    /// Radius of the gradient circle (0-1 normalized).
    pub radius: f32,
    /// Feather amount (0-1 normalized, 0 = hard edge).
    pub feather: f32,
    /// Rotation angle in degrees.
    pub angle: f32,
    /// Aspect ratio (1.0 = circle, >1 = ellipse).
    pub aspect_ratio: f32,
    /// Invert the mask (inside vs outside).
    pub invert: bool,
    /// Mask adjustments.
    pub adjustments: MaskAdjustments,
}

impl Default for RadialMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Radial Gradient".to_string(),
            enabled: true,
            center_x: 0.5,
            center_y: 0.5,
            radius: 0.3,
            feather: 0.5,
            angle: 0.0,
            aspect_ratio: 1.0,
            invert: false,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Linear gradient mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Start X position (0-1 normalized).
    pub start_x: f32,
    /// Start Y position (0-1 normalized).
    pub start_y: f32,
    /// End X position (0-1 normalized).
    pub end_x: f32,
    /// End Y position (0-1 normalized).
    pub end_y: f32,
    /// Width of the gradient transition (0-1 normalized).
    pub width: f32,
    /// Angle of the gradient in degrees.
    pub angle: f32,
    /// Invert the mask direction.
    pub invert: bool,
    /// Mask adjustments.
    pub adjustments: MaskAdjustments,
}

impl Default for LinearMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Linear Gradient".to_string(),
            enabled: true,
            start_x: 0.0,
            start_y: 0.0,
            end_x: 0.0,
            end_y: 1.0,
            width: 0.5,
            angle: 90.0,
            invert: false,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Freehand brush mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Brush strokes defining the mask.
    pub strokes: Vec<BrushStroke>,
    /// Overall mask density (0-100).
    pub density: f32,
    /// Auto-mask edges (snap to edges).
    pub auto_mask: bool,
    /// Show overlay while painting.
    pub show_overlay: bool,
    /// Mask adjustments.
    pub adjustments: MaskAdjustments,
}

impl Default for BrushMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Brush".to_string(),
            enabled: true,
            strokes: Vec::new(),
            density: 100.0,
            auto_mask: false,
            show_overlay: true,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Single brush stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushStroke {
    /// Points defining the stroke path.
    pub points: Vec<BrushPoint>,
    /// Brush size in pixels.
    pub size: f32,
    /// Brush feather/softness (0-100).
    pub feather: f32,
    /// Brush flow/opacity (0-100).
    pub flow: f32,
    /// Eraser mode.
    pub eraser: bool,
}

/// Single point in a brush stroke.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushPoint {
    /// X position (0-1 normalized).
    pub x: f32,
    /// Y position (0-1 normalized).
    pub y: f32,
    /// Pressure value (0-1, for pressure-sensitive tablets).
    pub pressure: f32,
    /// Timestamp of the point.
    pub timestamp: u64,
}

/// Color and luminance range mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RangeMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Color range selection.
    pub color_range: ColorRange,
    /// Luminance range selection.
    pub luminance_range: LuminanceRange,
    /// Amount of color/luminance smoothing (0-100).
    pub smoothness: f32,
    /// Amount of refinement (0-100).
    pub refinement: f32,
    /// Show color overlay in preview.
    pub show_overlay: bool,
    /// Raw crs: payload for advanced range-mask data.
    #[serde(default)]
    pub raw: RangeMaskPayload,
    /// Mask adjustments.
    pub adjustments: MaskAdjustments,
}

impl Default for RangeMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Range".to_string(),
            enabled: true,
            color_range: ColorRange::default(),
            luminance_range: LuminanceRange::default(),
            smoothness: 50.0,
            refinement: 50.0,
            show_overlay: true,
            raw: RangeMaskPayload::default(),
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Relative-depth band on a cached per-photo depth map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DepthRangeMask {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Stable content key of the corrected preview base that produced the map.
    pub depth_ref: String,
    /// Near and far limits on the normalized axis (0 = nearest, 1 = farthest).
    pub near: f32,
    pub far: f32,
    /// Soft rolloff outside each limit, in normalized depth units.
    pub feather: f32,
    pub adjustments: MaskAdjustments,
}

impl Default for DepthRangeMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Depth Range".to_string(),
            enabled: true,
            depth_ref: String::new(),
            near: 0.0,
            far: 1.0,
            feather: 0.05,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Color range selection parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorRange {
    /// Enable color range selection.
    pub enabled: bool,
    /// Sampled color (RGB).
    pub sampled_color: [u8; 3],
    /// Hue range center (0-360 degrees).
    pub hue_center: f32,
    /// Hue range width (0-180 degrees).
    pub hue_width: f32,
    /// Hue fade/feather (0-180 degrees).
    pub hue_feather: f32,
    /// Saturation range minimum (0-100).
    pub sat_min: f32,
    /// Saturation range maximum (0-100).
    pub sat_max: f32,
    /// Saturation fade (0-100).
    pub sat_feather: f32,
    /// crs: color amount (0-1) when present.
    #[serde(default)]
    pub color_amount: f32,
    /// crs: sample type when present.
    #[serde(default)]
    pub sample_type: Option<i32>,
    /// Raw sampled point models from the crs: mask.
    #[serde(default)]
    pub point_models: Vec<String>,
    /// Invert color selection.
    #[serde(default)]
    pub invert: bool,
}

impl Default for ColorRange {
    fn default() -> Self {
        Self {
            enabled: true,
            sampled_color: [128, 128, 128],
            hue_center: 0.0,
            hue_width: 30.0,
            hue_feather: 10.0,
            sat_min: 0.0,
            sat_max: 100.0,
            sat_feather: 10.0,
            color_amount: 0.0,
            sample_type: None,
            point_models: Vec::new(),
            invert: false,
        }
    }
}

/// Luminance range selection parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LuminanceRange {
    /// Enable luminance range selection.
    pub enabled: bool,
    /// Luminance range minimum (0-100).
    pub min: f32,
    /// Luminance range maximum (0-100).
    pub max: f32,
    /// Luminance fade/feather (0-100).
    pub feather: f32,
    /// Invert luminance selection (select darks vs lights).
    pub invert: bool,
    /// Raw luminance range string from the crs: mask.
    #[serde(default)]
    pub raw_range: Option<String>,
    /// crs: sample type when present.
    #[serde(default)]
    pub sample_type: Option<i32>,
    /// Raw depth sample info from the crs: mask.
    #[serde(default)]
    pub depth_sample_info: Option<String>,
}

impl Default for LuminanceRange {
    fn default() -> Self {
        Self {
            enabled: true,
            min: 0.0,
            max: 100.0,
            feather: 10.0,
            invert: false,
            raw_range: None,
            sample_type: None,
            depth_sample_info: None,
        }
    }
}

/// Raw crs: range mask payload preserved for training/preservation workflows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RangeMaskPayload {
    /// crs: type id (1=color, 2=luminance).
    #[serde(default)]
    pub type_id: Option<i32>,
    /// crs: version field.
    #[serde(default)]
    pub version: Option<i32>,
    /// Optional global map info block.
    #[serde(default)]
    pub map_info: Option<RangeMaskMapInfo>,
}

/// Raw crs: `RangeMaskMapInfo` payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RangeMaskMapInfo {
    #[serde(default)]
    pub rgb_min: Option<String>,
    #[serde(default)]
    pub rgb_max: Option<String>,
    #[serde(default)]
    pub lab_min: Option<String>,
    #[serde(default)]
    pub lab_max: Option<String>,
    #[serde(default)]
    pub lum_eq: Vec<String>,
}

/// Ordered mask tree combined by one composition mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombinedMask {
    /// Unique identifier for this mask.
    pub id: String,
    /// Mask name/label.
    pub name: String,
    /// Enable the mask.
    pub enabled: bool,
    /// Component masks in document order.
    pub components: Vec<Mask>,
    /// Combination mode (intersect, add, subtract).
    pub mode: MaskCombinationMode,
    /// Mask adjustments.
    pub adjustments: MaskAdjustments,
}

impl Default for CombinedMask {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: "Combined".to_string(),
            enabled: true,
            components: Vec::new(),
            mode: MaskCombinationMode::Intersect,
            adjustments: MaskAdjustments::default(),
        }
    }
}

/// Mask combination modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskCombinationMode {
    /// Intersect all masks (AND operation).
    Intersect,
    /// Add/union all masks (OR operation).
    Add,
    /// Subtract masks from first.
    Subtract,
    /// Use only overlapping areas.
    Overlap,
}

/// Mask adjustments applied within a mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskAdjustments {
    /// RedLnx-native selection geometry applied to the resolved weight map.
    #[serde(default)]
    pub selection_refinement: MaskSelectionRefinement,
    /// Temperature adjustment (-100 to +100).
    pub temperature: f32,
    /// Tint adjustment (-100 to +100).
    pub tint: f32,
    /// Exposure adjustment (-5 to +5 EV).
    pub exposure: f32,
    /// Contrast adjustment (-100 to +100).
    pub contrast: f32,
    /// Highlights adjustment (-100 to +100).
    pub highlights: f32,
    /// Shadows adjustment (-100 to +100).
    pub shadows: f32,
    /// Whites adjustment (-100 to +100).
    pub whites: f32,
    /// Blacks adjustment (-100 to +100).
    pub blacks: f32,
    /// Clarity/texture adjustment (-100 to +100).
    pub clarity: f32,
    /// Texture adjustment (-100 to +100).
    pub texture: f32,
    /// Dehaze adjustment (-100 to +100).
    pub dehaze: f32,
    /// Vibrance adjustment (-100 to +100).
    pub vibrance: f32,
    /// Saturation adjustment (-100 to +100).
    pub saturation: f32,
    /// Sharpness adjustment (0-100).
    pub sharpness: f32,
    /// Noise reduction (0-100).
    pub noise_reduction: f32,
    /// Moire reduction (0-100).
    pub moire: f32,
    /// Defringe amount (0-100).
    pub defringe: f32,
    /// Local hue shift (-100 to +100).
    pub hue_shift: f32,
    /// Skin-tone correction amount (0-100): how much of the measured deviation
    /// from the house skin line the render rotates away. Stored in the
    /// per-photo `.redlnx` collateral next to its click selection, not in XMP.
    #[serde(default)]
    pub skin_tone: f32,
    /// Skin match: the selection's skin moves toward the skin of
    /// another mask. Rides in the XMP as the `redlnx:SkinMatch` block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_match: Option<SkinMatch>,
    /// The mask is one of Retouch's skin fixes. It runs after
    /// every other mask, on the frame they composed, so it covers none of
    /// them; the Masks panel does not list it. Rides in the XMP as the
    /// `redlnx:Retouch` block.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retouch: bool,
    /// Local toning hue (0-360 degrees).
    pub toning_hue: f32,
    /// Local toning saturation (0-100).
    pub toning_saturation: f32,
    /// Local grain amount (-100 to +100).
    pub grain: f32,
    /// Local curve refine saturation, typically 0-100.
    pub curve_refine_saturation: f32,
    /// crs: local Point Color payload, preserved when present.
    #[serde(default)]
    pub point_colors: Option<PointColorPayload>,
    /// RedLnx-native Point Color samples. Kept separate from the opaque
    /// crs: payload above so neither format reinterprets the other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub native_point_colors: Vec<NativePointColorSample>,
    /// crs: local RGB curve payload preserved when present.
    #[serde(default)]
    pub curves: Option<LocalCurvePayload>,
}

/// How far a mask's skin moves toward the skin of another mask, each Oklab
/// axis by its own share: 0 leaves that axis as it is, 100 brings the skin's
/// median onto the target's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkinMatch {
    /// Id of the top-level mask whose skin is the target, enabled or not.
    pub target_mask: String,
    /// Hue share (0-100).
    #[serde(default)]
    pub hue: f32,
    /// Chroma share (0-100).
    #[serde(default)]
    pub chroma: f32,
    /// Lightness share (0-100).
    #[serde(default)]
    pub luminance: f32,
}

/// Resolution-independent refinement of a resolved mask selection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct MaskSelectionRefinement {
    /// Signed expansion as a percentage of the weight map's shorter side.
    pub expand_pct: f32,
    /// Border radius as a percentage of the weight map's shorter side.
    pub border_pct: f32,
    /// Feather radius as a percentage of the weight map's shorter side.
    pub feather_pct: f32,
}

impl MaskSelectionRefinement {
    /// Fold a legacy semantic-mask `feather` — a radius in the producer
    /// raster's pixels, blurred before resampling — into `feather_pct`. As a
    /// share of that raster's short side it is the same edge on any render; two
    /// Gaussians compose as the root of their summed squares. 5% is the
    /// render's ceiling.
    pub fn with_legacy_feather(self, radius_px: f32, raster_short_side: f32) -> Self {
        if !(radius_px.is_finite() && radius_px > 0.0) {
            return self;
        }
        let current = if self.feather_pct.is_finite() {
            self.feather_pct.max(0.0)
        } else {
            0.0
        };
        let legacy = radius_px.min(100.0) * 100.0 / raster_short_side;
        Self {
            feather_pct: current.hypot(legacy).min(5.0),
            ..self
        }
    }

    /// The legacy semantic radius that [`Self::with_legacy_feather`] reads
    /// back as this feather.
    pub fn legacy_feather_px(&self, raster_short_side: f32) -> f32 {
        self.feather_pct.max(0.0) * raster_short_side / 100.0
    }
}

impl MaskAdjustments {
    /// [`MaskSelectionRefinement::with_legacy_feather`] on this mask's selection.
    pub fn with_legacy_feather(self, radius_px: f32, raster_short_side: f32) -> Self {
        Self {
            selection_refinement: self
                .selection_refinement
                .with_legacy_feather(radius_px, raster_short_side),
            ..self
        }
    }
}

/// Raw local curve payload stored inside a crs: mask correction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LocalCurvePayload {
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub red: Vec<String>,
    #[serde(default)]
    pub green: Vec<String>,
    #[serde(default)]
    pub blue: Vec<String>,
}

impl Default for MaskAdjustments {
    fn default() -> Self {
        Self {
            selection_refinement: MaskSelectionRefinement::default(),
            temperature: 0.0,
            tint: 0.0,
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            clarity: 0.0,
            texture: 0.0,
            dehaze: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            sharpness: 0.0,
            noise_reduction: 0.0,
            moire: 0.0,
            defringe: 0.0,
            hue_shift: 0.0,
            skin_tone: 0.0,
            skin_match: None,
            retouch: false,
            toning_hue: 0.0,
            toning_saturation: 0.0,
            grain: 0.0,
            curve_refine_saturation: 0.0,
            point_colors: None,
            native_point_colors: Vec::new(),
            curves: None,
        }
    }
}

/// One scalar field of [`MaskAdjustments`]: name, intrinsic range, and an
/// accessor pair, so per-field scale/blend loops can iterate the struct
/// instead of enumerating fields by hand.
pub struct MaskScalarField {
    /// Field name, identical to the struct member.
    pub name: &'static str,
    /// Lower bound of the field's intrinsic range.
    pub min: f32,
    /// Upper bound of the field's intrinsic range.
    pub max: f32,
    /// False for fields a strength-scale must pass through unchanged
    /// (`curve_refine_saturation` rides with the cloned curve payload).
    pub scales: bool,
    /// Read the field.
    pub get: fn(&MaskAdjustments) -> f32,
    /// Write the field.
    pub set: fn(&mut MaskAdjustments, f32),
}

macro_rules! mask_scalar_fields {
    ($(($field:ident, $min:expr, $max:expr, $scales:expr)),* $(,)?) => {
        [$(MaskScalarField {
            name: stringify!($field),
            min: $min,
            max: $max,
            scales: $scales,
            get: |a| a.$field,
            set: |a, v| a.$field = v,
        }),*]
    };
}

impl MaskAdjustments {
    /// The plain scalar fields, shared by every scale/blend loop so the loops
    /// cannot drift when a field is added. `toning_hue` is absent: it is
    /// angular (0-360, blended circularly), so call sites handle it, like the
    /// non-scalar `point_colors` / `curves` payloads.
    pub const SCALAR_FIELDS: [MaskScalarField; 22] = mask_scalar_fields![
        (temperature, -100.0, 100.0, true),
        (tint, -100.0, 100.0, true),
        (exposure, -5.0, 5.0, true),
        (contrast, -100.0, 100.0, true),
        (highlights, -100.0, 100.0, true),
        (shadows, -100.0, 100.0, true),
        (whites, -100.0, 100.0, true),
        (blacks, -100.0, 100.0, true),
        (clarity, -100.0, 100.0, true),
        (texture, -100.0, 100.0, true),
        (dehaze, -100.0, 100.0, true),
        (vibrance, -100.0, 100.0, true),
        (saturation, -100.0, 100.0, true),
        (sharpness, 0.0, 100.0, true),
        (noise_reduction, 0.0, 100.0, true),
        (moire, 0.0, 100.0, true),
        (defringe, 0.0, 100.0, true),
        (hue_shift, -100.0, 100.0, true),
        (skin_tone, 0.0, 100.0, true),
        (toning_saturation, 0.0, 100.0, true),
        (grain, -100.0, 100.0, true),
        (curve_refine_saturation, 0.0, 100.0, false),
    ];
}

/// Options for people/subject detection masks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeopleMaskOptions {
    /// Detect and select all people.
    pub all_people: bool,
    /// Select face regions.
    pub face: bool,
    /// Select eye regions.
    pub eyes: bool,
    /// Select eyebrow regions.
    pub eyebrows: bool,
    /// Select nose region.
    pub nose: bool,
    /// Select mouth/lips region.
    pub mouth: bool,
    /// Select hair region.
    pub hair: bool,
    /// Select body/skin regions.
    pub skin: bool,
    /// Select clothing.
    pub clothing: bool,
    /// The `crs:` People parts finer than the options above: the iris and the
    /// sclera of the eyes, the lips and the teeth of the mouth.
    #[serde(default)]
    pub iris: bool,
    #[serde(default)]
    pub sclera: bool,
    #[serde(default)]
    pub lips: bool,
    #[serde(default)]
    pub teeth: bool,
    /// Skin below the face.
    #[serde(default)]
    pub body_skin: bool,
    /// Beard and moustache.
    #[serde(default)]
    pub facial_hair: bool,
    /// The whole person.
    #[serde(default)]
    pub body: bool,
    /// Specific person index (0 = first detected person).
    pub person_index: Option<usize>,
    /// The person as the sidecar locates them; chooses among the detected people
    /// when there is no `person_index`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<PersonReference>,
    /// Confidence threshold for detection (0-1).
    pub confidence_threshold: f32,
}

impl Default for PeopleMaskOptions {
    fn default() -> Self {
        Self {
            all_people: true,
            face: true,
            eyes: false,
            eyebrows: false,
            nose: false,
            mouth: false,
            hair: false,
            skin: false,
            clothing: false,
            iris: false,
            sclera: false,
            lips: false,
            teeth: false,
            body_skin: false,
            facial_hair: false,
            body: false,
            person_index: None,
            reference: None,
            confidence_threshold: 0.7,
        }
    }
}

/// Where a person is, normalized on the oriented canvas: the `crs:`
/// `ReferencePoint` (a point on the selected part) and the person's box from
/// `InstanceBounds` as `[left, top, right, bottom]`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PersonReference {
    #[serde(default)]
    pub point: Option<[f32; 2]>,
    #[serde(default)]
    pub bounds: Option<[f32; 4]>,
}

/// What a [`SubjectMask`] selects. A mask saved before this field is the
/// salient subject or, with a RedLnx id, an in-app selection whose raster was
/// saved with the edit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum SubjectSelection {
    /// The salient subject.
    #[default]
    Subject,
    /// Parts of one person, named by `people_options`.
    People,
    /// An object found from a brushed prompt.
    Object(ObjectPrompt),
}

impl SubjectSelection {
    pub fn is_subject(&self) -> bool {
        *self == Self::Subject
    }
}

/// The gesture an object selection was found from, normalized on the
/// oriented canvas: the `crs:` dab centres and their brush radius.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ObjectPrompt {
    pub points: Vec<[f32; 2]>,
    pub radius: f32,
}

/// Mask collection for an image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskCollection {
    /// List of all masks.
    pub masks: Vec<Mask>,
    /// Active mask ID.
    pub active_mask_id: Option<String>,
    /// Show all mask overlays.
    pub show_overlays: bool,
    /// Mask overlay color.
    pub overlay_color: [u8; 3],
    /// Mask overlay opacity (0-100).
    pub overlay_opacity: f32,
}

impl Default for MaskCollection {
    fn default() -> Self {
        Self {
            masks: Vec::new(),
            active_mask_id: None,
            show_overlays: true,
            overlay_color: [255, 255, 0], // Yellow
            overlay_opacity: 50.0,
        }
    }
}
