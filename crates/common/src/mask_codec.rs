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

//! The MaskAdjustments wire codec.
//!
//! One table maps every `MaskAdjustments` slider to its canonical XMP tag (the
//! `crs:Local*` scaled form), the wire/model scale, and the read aliases,
//! including raw tags older RedLnx sidecars carry. The XMP writer, both XMP
//! mask parsers (slot-based and group-based) and the lrcat blob parser derive
//! their field handling from it, so the four codecs cannot drift apart.
//!
//! The sidecar and catalog readers also share here how a `crs:` correction
//! becomes one mask: its AI mask items, the People parts of one person, and
//! the fold of its items by blend mode.

use crate::types::masking::{
    CombinedMask, LandscapeRegion, LuminanceRange, Mask, MaskAdjustments, MaskCombinationMode,
    PeopleMaskOptions, PersonReference, SubjectMask, SubjectSelection,
};

/// What an AI mask (`crs:What="Mask/Image"`) selects, from
/// `crs:MaskSubType` and `crs:MaskSubCategoryID`. Mapping read from real
/// sidecars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrsImageMask {
    Subject,
    /// Select Sky.
    Sky,
    Background,
    Landscape(LandscapeRegion),
    /// Entire person, or one People part (face skin, iris, lips...).
    People,
    /// Objects: the brush or box `crs:Gesture` that drew it rides along.
    Object,
}

pub const CRS_BACKGROUND_CATEGORY: i32 = 22;

pub fn classify_crs_image_mask(
    subtype: Option<i32>,
    category: Option<i32>,
    has_gesture: bool,
) -> Option<CrsImageMask> {
    match (subtype?, category) {
        (1, _) => Some(CrsImageMask::Subject),
        (2, _) => Some(CrsImageMask::Sky),
        (3, _) => Some(CrsImageMask::People),
        (0, Some(CRS_BACKGROUND_CATEGORY)) => Some(CrsImageMask::Background),
        (0, Some(category)) => LandscapeRegion::from_crs_category(category)
            .map(CrsImageMask::Landscape)
            .or_else(|| {
                (1..CRS_BACKGROUND_CATEGORY)
                    .contains(&category)
                    .then_some(CrsImageMask::People)
            }),
        (0, None) if has_gesture => Some(CrsImageMask::Object),
        // Background, as sidecars written before the category existed carry it.
        (0, None) => Some(CrsImageMask::Background),
        _ => None,
    }
}

/// `crs:MaskSubType` and `crs:MaskSubCategoryID` of the entire-person item.
pub const CRS_ENTIRE_PERSON: (i32, i32) = (3, 13);

/// Sets the part a `crs:` People item selects. `false` for a part RedLnx does
/// not know (category 10 has never been seen).
pub fn set_crs_people_part(
    options: &mut PeopleMaskOptions,
    subtype: i32,
    category: Option<i32>,
) -> bool {
    let Some(category) = category else {
        return false;
    };
    let part = match (subtype, category) {
        CRS_ENTIRE_PERSON => &mut options.body,
        (0, 2) => &mut options.skin,
        (0, 3) => &mut options.iris,
        (0, 4) => &mut options.body_skin,
        (0, 5) => &mut options.hair,
        (0, 6) => &mut options.lips,
        (0, 7) => &mut options.facial_hair,
        (0, 8) => &mut options.sclera,
        (0, 9) => &mut options.eyebrows,
        (0, 11) => &mut options.clothing,
        (0, 12) => &mut options.teeth,
        _ => return false,
    };
    *part = true;
    true
}

/// The `crs:` People items (`MaskSubType`, `MaskSubCategoryID`) that select
/// these parts, each once. The nose has no `crs:` part: it is face skin.
pub fn crs_people_parts(options: &PeopleMaskOptions) -> Vec<(i32, i32)> {
    let wanted: [(bool, &[i32]); 13] = [
        (options.skin, &[2]),
        (options.nose, &[2]),
        (options.eyes, &[3, 8]),
        (options.iris, &[3]),
        (options.sclera, &[8]),
        (options.eyebrows, &[9]),
        (options.mouth, &[6, 12]),
        (options.lips, &[6]),
        (options.teeth, &[12]),
        (options.hair, &[5]),
        (options.clothing, &[11]),
        (options.body_skin, &[4]),
        (options.facial_hair, &[7]),
    ];
    let face: (bool, &[i32]) = (options.face, &[2, 3, 6, 8, 9, 12]);
    let mut parts = Vec::new();
    for (_, categories) in wanted.into_iter().chain([face]).filter(|(on, _)| *on) {
        for &category in categories {
            if !parts.contains(&(0, category)) {
                parts.push((0, category));
            }
        }
    }
    if options.body {
        parts.push(CRS_ENTIRE_PERSON);
    }
    parts
}

/// The options of a `crs:` People part item: the part, and the person as the
/// item's `InstanceIDs` name one of `instance_bounds` (`[left, top, right,
/// bottom]`). `None` for a part RedLnx does not know, or an item naming more
/// than one person or a person without bounds.
pub fn crs_people_part(
    subtype: i32,
    category: Option<i32>,
    point: Option<[f32; 2]>,
    instance_ids: &[i32],
    instance_bounds: &[[f32; 4]],
) -> Option<PeopleMaskOptions> {
    let mut options = PeopleMaskOptions {
        all_people: false,
        face: false,
        ..PeopleMaskOptions::default()
    };
    if !set_crs_people_part(&mut options, subtype, category) || instance_ids.len() > 1 {
        return None;
    }
    let bounds = match instance_ids.first() {
        Some(&id) => Some(*instance_bounds.get(usize::try_from(id).ok()?)?),
        None => None,
    };
    options.reference = Some(PersonReference { point, bounds });
    Some(options)
}

/// The options of a `crs:` Objects item: no person, its `ReferencePoint`.
pub fn crs_object_options(point: Option<[f32; 2]>) -> PeopleMaskOptions {
    PeopleMaskOptions {
        all_people: false,
        face: false,
        reference: point.map(|point| PersonReference {
            point: Some(point),
            bounds: None,
        }),
        ..PeopleMaskOptions::default()
    }
}

/// The RedLnx part a pair of finer `crs:` parts makes up: iris and sclera are
/// the eyes, lips and teeth the mouth.
pub fn normalize_people_parts(options: &mut PeopleMaskOptions) {
    if options.iris && options.sclera {
        (options.eyes, options.iris, options.sclera) = (true, false, false);
    }
    if options.lips && options.teeth {
        (options.mouth, options.lips, options.teeth) = (true, false, false);
    }
}

fn union_people_parts(into: &mut PeopleMaskOptions, part: &PeopleMaskOptions) {
    for (to, from) in [
        (&mut into.skin, part.skin),
        (&mut into.nose, part.nose),
        (&mut into.eyes, part.eyes),
        (&mut into.iris, part.iris),
        (&mut into.sclera, part.sclera),
        (&mut into.eyebrows, part.eyebrows),
        (&mut into.mouth, part.mouth),
        (&mut into.lips, part.lips),
        (&mut into.teeth, part.teeth),
        (&mut into.hair, part.hair),
        (&mut into.clothing, part.clothing),
        (&mut into.body_skin, part.body_skin),
        (&mut into.facial_hair, part.facial_hair),
        (&mut into.body, part.body),
        (&mut into.face, part.face),
    ] {
        *to |= from;
    }
}

/// One `CorrectionMasks` item of a `crs:` correction, read into the model.
pub struct CorrectionItem {
    pub mask: Mask,
    /// `MaskBlendMode` 1: the item removes its area from the items before it.
    pub subtract: bool,
}

/// Two People parts of one person, both on and not inverted: the XMP names
/// the person by its bounds, and a photo of one person names none.
pub fn same_person_parts(a: &Mask, b: &Mask) -> bool {
    let (Mask::Subject(a), Mask::Subject(b)) = (a, b) else {
        return false;
    };
    let bounds = |mask: &SubjectMask| {
        mask.people_options
            .reference
            .as_ref()
            .map(|reference| reference.bounds)
    };
    [a, b]
        .iter()
        .all(|mask| mask.enabled && !mask.invert && mask.selection == SubjectSelection::People)
        && bounds(a) == bounds(b)
}

/// The fields of a `crs:` correction itself.
pub struct CorrectionHead {
    /// `CorrectionSyncID`, else the legacy `CorrectionID`.
    pub id: Option<String>,
    /// The id of a correction of several items that names none.
    pub fallback_id: String,
    pub name: Option<String>,
    /// `CorrectionActive`.
    pub enabled: bool,
    /// The correction's sliders, already scaled by `CorrectionAmount`.
    pub adjustments: MaskAdjustments,
}

/// A `crs:` correction as one RedLnx mask: its only item carrying the
/// correction, or the items folded left by their blend modes into a
/// [`CombinedMask`] (a run of one mode is one node). `None` when the first
/// item subtracts: there is nothing before it to subtract from.
pub fn fold_correction(head: CorrectionHead, items: Vec<CorrectionItem>) -> Option<Mask> {
    if items.first().is_some_and(|item| item.subtract) {
        return None;
    }
    let mut merged: Vec<CorrectionItem> = Vec::with_capacity(items.len());
    for item in items {
        let base = merged.len() == 1;
        if let Some(last) = merged.last_mut()
            && !item.subtract
            && (base || !last.subtract)
            && same_person_parts(&last.mask, &item.mask)
            && let (Mask::Subject(into), Mask::Subject(part)) = (&mut last.mask, &item.mask)
        {
            union_people_parts(&mut into.people_options, &part.people_options);
            continue;
        }
        merged.push(item);
    }
    for item in &mut merged {
        if let Mask::Subject(subject) = &mut item.mask
            && subject.selection == SubjectSelection::People
        {
            normalize_people_parts(&mut subject.people_options);
        }
    }

    let mut items = merged.into_iter();
    let first = items.next()?.mask;
    let rest: Vec<CorrectionItem> = items.collect();
    if rest.is_empty() {
        return Some(single_item_correction(head, first));
    }

    let mut root = first;
    let mut root_is_node = false;
    for item in rest {
        let mode = if item.subtract {
            MaskCombinationMode::Subtract
        } else {
            MaskCombinationMode::Add
        };
        match &mut root {
            Mask::Combined(node) if root_is_node && node.mode == mode => {
                node.components.push(item.mask)
            }
            _ => {
                root = Mask::Combined(CombinedMask {
                    id: String::new(),
                    name: "Combined".to_string(),
                    enabled: true,
                    components: vec![root, item.mask],
                    mode,
                    adjustments: MaskAdjustments::default(),
                });
                root_is_node = true;
            }
        }
    }
    let Mask::Combined(mut combined) = root else {
        return None;
    };
    let id = head.id.unwrap_or(head.fallback_id);
    name_fold_nodes(&mut combined, &id);
    combined.id = id;
    if let Some(name) = head.name.filter(|name| !name.trim().is_empty()) {
        combined.name = name;
    }
    combined.enabled = head.enabled;
    combined.adjustments = head.adjustments;
    Some(Mask::Combined(combined))
}

/// The inner fold nodes have no id on disk: each is named after the
/// correction and the count of items it holds, so a reread names it again,
/// apart from the `{correction}/{index}` ids of items that name none.
fn name_fold_nodes(node: &mut CombinedMask, correction_id: &str) -> usize {
    let rest = node.components.len() - 1;
    match node.components.first_mut() {
        Some(Mask::Combined(inner)) if inner.id.is_empty() => {
            let inner_items = name_fold_nodes(inner, correction_id);
            inner.id = format!("{correction_id}/fold/{inner_items}");
            inner_items + rest
        }
        _ => 1 + rest,
    }
}

fn single_item_correction(head: CorrectionHead, mut mask: Mask) -> Mask {
    let (id, name, enabled, adjustments) = mask_fields_mut(&mut mask);
    if let Some(correction_id) = head.id {
        *id = correction_id;
    }
    if let Some(correction_name) = head.name.filter(|name| !name.trim().is_empty()) {
        *name = correction_name;
    }
    *enabled &= head.enabled;
    *adjustments = MaskAdjustments {
        selection_refinement: adjustments.selection_refinement,
        ..head.adjustments
    };
    mask
}

pub fn mask_id(mask: &Mask) -> &str {
    match mask {
        Mask::Subject(m) => &m.id,
        Mask::Sky(m) => &m.id,
        Mask::Background(m) => &m.id,
        Mask::Radial(m) => &m.id,
        Mask::Linear(m) => &m.id,
        Mask::Brush(m) => &m.id,
        Mask::Range(m) => &m.id,
        Mask::DepthRange(m) => &m.id,
        Mask::Combined(m) => &m.id,
    }
}

pub fn mask_adjustments(mask: &Mask) -> &MaskAdjustments {
    match mask {
        Mask::Subject(m) => &m.adjustments,
        Mask::Sky(m) => &m.adjustments,
        Mask::Background(m) => &m.adjustments,
        Mask::Radial(m) => &m.adjustments,
        Mask::Linear(m) => &m.adjustments,
        Mask::Brush(m) => &m.adjustments,
        Mask::Range(m) => &m.adjustments,
        Mask::DepthRange(m) => &m.adjustments,
        Mask::Combined(m) => &m.adjustments,
    }
}

/// The id, name, switch and adjustments every mask kind carries.
pub fn mask_fields_mut(
    mask: &mut Mask,
) -> (&mut String, &mut String, &mut bool, &mut MaskAdjustments) {
    match mask {
        Mask::Subject(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Sky(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Background(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Radial(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Linear(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Brush(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Range(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::DepthRange(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
        Mask::Combined(m) => (&mut m.id, &mut m.name, &mut m.enabled, &mut m.adjustments),
    }
}

/// How a slider is scaled on the wire relative to the model value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskSliderScale {
    /// Wire value == model value.
    Raw,
    /// Wire value == model value / 100 (`crs:Local*`: model ±100 is stored as
    /// ±1.0).
    Hundredths,
}

impl MaskSliderScale {
    fn decode(self, wire: f32) -> f32 {
        match self {
            MaskSliderScale::Raw => wire,
            MaskSliderScale::Hundredths => wire * 100.0,
        }
    }

    fn encode(self, model: f32) -> f32 {
        match self {
            MaskSliderScale::Raw => model,
            MaskSliderScale::Hundredths => model / 100.0,
        }
    }
}

/// Which decoder is asking for a tag lookup. The lrcat blob extractor matches
/// keys by substring (`Temperature` would hit `LocalTemperature`), so raw
/// aliases are offered to the XMP decoders only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskTagSource {
    Xmp,
    Lrcat,
}

/// A read alias for one slider: the tag (with `crs:` prefix), the scale the
/// value carries under that tag, and whether the lrcat decoder may use it.
pub struct MaskFieldAlias {
    pub tag: &'static str,
    pub scale: MaskSliderScale,
    pub lrcat_safe: bool,
}

/// Codec spec for one `MaskAdjustments` slider.
pub struct MaskFieldSpec {
    /// Model field name, for diagnostics and tests.
    pub field: &'static str,
    /// Canonical write tag (`crs:` prefixed) — the tag third-party sidecars carry.
    pub canonical_tag: &'static str,
    /// Scale of the canonical tag.
    pub canonical_scale: MaskSliderScale,
    /// Decimal places used when writing the wire value.
    pub write_precision: usize,
    /// Whether the group-correction `CorrectionAmount` scales this slider.
    pub scales_with_amount: bool,
    /// Read aliases tried after the canonical tag, in order.
    pub aliases: &'static [MaskFieldAlias],
    pub get: fn(&MaskAdjustments) -> f32,
    pub set: fn(&mut MaskAdjustments, f32),
}

fn bare(tag: &'static str) -> &'static str {
    tag.strip_prefix("crs:").unwrap_or(tag)
}

const fn alias(tag: &'static str, scale: MaskSliderScale, lrcat_safe: bool) -> MaskFieldAlias {
    MaskFieldAlias {
        tag,
        scale,
        lrcat_safe,
    }
}

use MaskSliderScale::{Hundredths, Raw};

macro_rules! spec {
    ($field:ident, $tag:literal, $scale:expr, $prec:literal, $amount:literal, $aliases:expr) => {
        MaskFieldSpec {
            field: stringify!($field),
            canonical_tag: $tag,
            canonical_scale: $scale,
            write_precision: $prec,
            scales_with_amount: $amount,
            aliases: $aliases,
            get: |adj| adj.$field,
            set: |adj, value| adj.$field = value,
        }
    };
}

/// The table: every scalar slider of `MaskAdjustments`.
///
/// Canonical tags are the `crs:Local*` scaled forms of
/// `MaskGroupBasedCorrections`; raw aliases (`lrcat_safe: false`) are the tags
/// older RedLnx sidecars carry on slot-based `<crs:Mask>` items, kept readable.
pub const MASK_ADJUSTMENT_FIELDS: &[MaskFieldSpec] = &[
    spec!(
        temperature,
        "crs:LocalTemperature",
        Hundredths,
        5,
        true,
        &[alias("crs:Temperature", Raw, false)]
    ),
    spec!(
        tint,
        "crs:LocalTint",
        Hundredths,
        5,
        true,
        &[alias("crs:Tint", Raw, false)]
    ),
    spec!(
        exposure,
        "crs:LocalExposure2012",
        Raw,
        4,
        true,
        &[
            alias("crs:LocalExposure", Raw, true),
            alias("crs:Exposure", Raw, false),
        ]
    ),
    spec!(
        contrast,
        "crs:LocalContrast2012",
        Hundredths,
        5,
        true,
        &[
            alias("crs:LocalContrast", Hundredths, true),
            alias("crs:Contrast", Raw, false),
        ]
    ),
    spec!(
        highlights,
        "crs:LocalHighlights2012",
        Hundredths,
        5,
        true,
        &[alias("crs:Highlights", Raw, false)]
    ),
    spec!(
        shadows,
        "crs:LocalShadows2012",
        Hundredths,
        5,
        true,
        &[alias("crs:Shadows", Raw, false)]
    ),
    spec!(
        whites,
        "crs:LocalWhites2012",
        Hundredths,
        5,
        true,
        &[alias("crs:Whites", Raw, false)]
    ),
    spec!(
        blacks,
        "crs:LocalBlacks2012",
        Hundredths,
        5,
        true,
        &[alias("crs:Blacks", Raw, false)]
    ),
    spec!(
        clarity,
        "crs:LocalClarity2012",
        Hundredths,
        5,
        true,
        &[
            alias("crs:LocalClarity", Hundredths, true),
            alias("crs:Clarity2012", Raw, false),
        ]
    ),
    spec!(texture, "crs:LocalTexture", Hundredths, 5, true, &[]),
    spec!(
        dehaze,
        "crs:LocalDehaze",
        Hundredths,
        5,
        true,
        &[alias("crs:Dehaze", Raw, false)]
    ),
    spec!(
        vibrance,
        "crs:LocalVibrance",
        Hundredths,
        5,
        true,
        &[alias("crs:Vibrance", Raw, false)]
    ),
    spec!(
        saturation,
        "crs:LocalSaturation",
        Hundredths,
        5,
        true,
        &[alias("crs:Saturation", Raw, false)]
    ),
    spec!(
        sharpness,
        "crs:LocalSharpness",
        Hundredths,
        5,
        true,
        &[alias("crs:Sharpness", Raw, false)]
    ),
    spec!(
        noise_reduction,
        "crs:LocalLuminanceNoise",
        Hundredths,
        5,
        true,
        &[alias("crs:LuminanceSmoothing", Raw, false)]
    ),
    spec!(
        moire,
        "crs:LocalMoire",
        Hundredths,
        5,
        true,
        &[alias("crs:Moire", Raw, false)]
    ),
    spec!(
        defringe,
        "crs:LocalDefringe",
        Hundredths,
        5,
        true,
        &[alias("crs:Defringe", Raw, false)]
    ),
    spec!(hue_shift, "crs:LocalHue", Hundredths, 6, true, &[]),
    spec!(toning_hue, "crs:LocalToningHue", Raw, 2, false, &[]),
    spec!(
        toning_saturation,
        "crs:LocalToningSaturation",
        Hundredths,
        5,
        true,
        &[]
    ),
    spec!(grain, "crs:LocalGrain", Hundredths, 5, true, &[]),
    spec!(
        curve_refine_saturation,
        "crs:LocalCurveRefineSaturation",
        Raw,
        2,
        false,
        &[]
    ),
];

/// Decode the scalar sliders of a mask correction through the table.
///
/// `lookup` receives the tag in the form the source expects: `crs:`-prefixed
/// for [`MaskTagSource::Xmp`], bare for [`MaskTagSource::Lrcat`]. The
/// canonical tag is tried first, then the aliases in table order (skipping
/// non-lrcat-safe aliases for lrcat). `point_colors` and `curves` are not
/// covered here; callers fill them from their own payload extractors.
pub fn decode_mask_adjustments(
    source: MaskTagSource,
    lookup: &dyn Fn(&str) -> Option<f32>,
) -> MaskAdjustments {
    let key = |tag: &'static str| match source {
        MaskTagSource::Xmp => tag,
        MaskTagSource::Lrcat => bare(tag),
    };

    let mut adjustments = MaskAdjustments::default();
    for spec in MASK_ADJUSTMENT_FIELDS {
        let mut value = lookup(key(spec.canonical_tag)).map(|v| spec.canonical_scale.decode(v));
        if value.is_none() {
            for alias in spec.aliases {
                if source == MaskTagSource::Lrcat && !alias.lrcat_safe {
                    continue;
                }
                if let Some(wire) = lookup(key(alias.tag)) {
                    value = Some(alias.scale.decode(wire));
                    break;
                }
            }
        }
        (spec.set)(&mut adjustments, value.unwrap_or(0.0));
    }
    adjustments
}

/// Encode the scalar sliders as `(canonical crs: tag, formatted wire value)`
/// pairs, in table order — the writer's attribute list.
pub fn encode_mask_adjustment_values(adjustments: &MaskAdjustments) -> Vec<(&'static str, String)> {
    MASK_ADJUSTMENT_FIELDS
        .iter()
        .map(|spec| {
            let wire = spec.canonical_scale.encode((spec.get)(adjustments));
            (
                spec.canonical_tag,
                format!("{:.*}", spec.write_precision, wire),
            )
        })
        .collect()
}

/// Scale a correction's sliders by its `CorrectionAmount` (clamped to 0..=1).
/// Angular/identity fields (`toning_hue`, `curve_refine_saturation`) and the
/// non-scalar payloads pass through untouched. Returns a new value.
pub fn scale_mask_adjustments_by_amount(
    adjustments: MaskAdjustments,
    amount: f32,
) -> MaskAdjustments {
    let scale = amount.clamp(0.0, 1.0);
    let mut out = adjustments;
    for spec in MASK_ADJUSTMENT_FIELDS {
        if spec.scales_with_amount {
            let value = (spec.get)(&out);
            (spec.set)(&mut out, value * scale);
        }
    }
    out
}

/// Decode a `LumRange` quad ("min lowFeather highFeather max", unit interval)
/// into an enabled `LuminanceRange`, for the XMP and lrcat range-mask parsers.
/// A quad with a wrong value count still marks the range enabled, raw string
/// preserved.
pub fn decode_luminance_range_quad(
    raw: String,
    sample_type: Option<i32>,
    depth_sample_info: Option<String>,
    invert: bool,
) -> LuminanceRange {
    let values = raw
        .split_whitespace()
        .filter_map(|value| value.parse::<f32>().ok())
        .collect::<Vec<_>>();

    let mut range = LuminanceRange {
        enabled: true,
        raw_range: Some(raw),
        sample_type,
        depth_sample_info,
        invert,
        ..LuminanceRange::default()
    };
    if values.len() == 4 {
        range.min = (values[0] * 100.0).clamp(0.0, 100.0);
        range.max = (values[3] * 100.0).clamp(0.0, 100.0);
        let left_feather = (values[1] - values[0]).abs() * 100.0;
        let right_feather = (values[3] - values[2]).abs() * 100.0;
        range.feather = ((left_feather + right_feather) * 0.5).clamp(0.0, 100.0);
    }
    range
}
