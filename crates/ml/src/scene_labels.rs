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

//! The legacy 20-class `SceneType` vocabulary and its labels.
//!
//! # Legacy boundary: the only producer of `SceneType`
//!
//! The runtime is multi-axis only; this module is the one projection from
//! the native axes to the legacy `SceneType`/name vocabulary (and the
//! `ImageFeatures` compatibility surface). New consumers and new routing
//! decide on the native axes (`scene_multiaxis`), not on this vocabulary.

use redlnx_common::SceneType;

/// Human-readable labels, index-aligned with [`ML_SCENE_TYPES`].
pub const ML_SCENE_LABELS: [&str; 20] = [
    "Landscape",
    "Desert",
    "Snow",
    "Forest",
    "Water",
    "Architecture",
    "Urban",
    "Street",
    "Indoor",
    "Studio",
    "Portrait",
    "Wedding",
    "Ceremony",
    "Wildlife",
    "Underwater",
    "Astro",
    "Food",
    "Concert",
    "Sports",
    "Document",
];

/// Scene types, index-aligned with [`ML_SCENE_LABELS`].
pub const ML_SCENE_TYPES: [SceneType; 20] = [
    SceneType::Landscape,
    SceneType::Desert,
    SceneType::Snow,
    SceneType::Forest,
    SceneType::Water,
    SceneType::Architecture,
    SceneType::Urban,
    SceneType::Street,
    SceneType::Indoor,
    SceneType::Studio,
    SceneType::Portrait,
    SceneType::Wedding,
    SceneType::Ceremony,
    SceneType::Wildlife,
    SceneType::Underwater,
    SceneType::Astro,
    SceneType::Food,
    SceneType::Concert,
    SceneType::Sports,
    SceneType::Document,
];

pub fn scene_label_for_type(scene: SceneType) -> &'static str {
    match scene {
        SceneType::Landscape => "Landscape",
        SceneType::Desert => "Desert",
        SceneType::Snow => "Snow",
        SceneType::Forest => "Forest",
        SceneType::Water => "Water",
        SceneType::Architecture => "Architecture",
        SceneType::Urban => "Urban",
        SceneType::Street => "Street",
        SceneType::Indoor => "Indoor",
        SceneType::Studio => "Studio",
        SceneType::Portrait => "Portrait",
        SceneType::Wedding => "Wedding",
        SceneType::Ceremony => "Ceremony",
        SceneType::Wildlife => "Wildlife",
        SceneType::Underwater => "Underwater",
        SceneType::Astro => "Astro",
        SceneType::Food => "Food",
        SceneType::Concert => "Concert",
        SceneType::Sports => "Sports",
        SceneType::Document => "Document",
        SceneType::Night => "Night",
        SceneType::Macro => "Macro",
        SceneType::Product => "Product",
        SceneType::Monochrome => "Monochrome",
        SceneType::Panorama => "Panorama",
        SceneType::HDR => "HDR",
        SceneType::Generic => "Generic",
        SceneType::Unknown => "Unknown",
    }
}

/// Top-1 (and, for the multi-label `subject` axis, the present-set) decoded
/// values from the multi-axis scene model, projected onto the legacy
/// [`SceneType`] by [`scene_type_from_axes`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MultiAxisPrediction {
    /// Top-1 `environment` value (softmax argmax), e.g. `"landscape"`.
    pub environment: Option<String>,
    /// `subject` values whose sigmoid score cleared the presence threshold,
    /// most-confident first (multi-label axis).
    pub subject: Vec<String>,
    /// Top-1 `animal_type` value — only meaningful when `subject` contains
    /// `"animal"` (the axis is conditional); `None` otherwise.
    pub animal_type: Option<String>,
    /// Top-1 `event` value (softmax argmax); `"none"` when no event is present.
    pub event: Option<String>,
    /// Activated conditional event sub-heads (`sport_subtype` / `perf_subtype` /
    /// `concert_subtype`), present only when their parent event fired. The
    /// projection ignores them; the Scene Inspector shows them under the
    /// parent event. Empty for the 4-axis model.
    pub subtypes: Vec<MultiAxisSubtype>,
}

/// One activated conditional sub-head: its axis name, the decoded top-1 value,
/// and that value's softmax score. See [`MultiAxisPrediction::subtypes`].
#[derive(Debug, Clone, PartialEq)]
pub struct MultiAxisSubtype {
    /// Sub-head axis name, e.g. `"sport_subtype"`.
    pub axis: String,
    /// Top-1 value of the sub-head, e.g. `"soccer"`.
    pub value: String,
    /// Softmax confidence of `value`.
    pub score: f32,
}

impl MultiAxisPrediction {
    fn has_subject(&self, value: &str) -> bool {
        self.subject.iter().any(|candidate| candidate == value)
    }
}

/// Project a multi-axis prediction onto a single legacy [`SceneType`],
/// event first; with no event, the dominant subject, then the environment.
pub fn scene_type_from_axes(pred: &MultiAxisPrediction) -> SceneType {
    // 1. Event-first: a present event dictates the scene.
    if let Some(event) = pred.event.as_deref() {
        match event {
            "wedding" => return SceneType::Wedding,
            "ritual-ceremony" => return SceneType::Ceremony,
            "concert" => return SceneType::Concert,
            "sport" => return SceneType::Sports,
            // No dedicated SceneType: a staged performance is closest to Concert.
            "performing-arts" => return SceneType::Concert,
            // No 20-class equivalent; stage lighting on spot-lit subjects
            // develops closest to Concert. The `event` axis keeps the label.
            "fashion-show" => return SceneType::Concert,
            // Social events carry no visual scene of their own -> Indoor.
            "family-celebration" | "party" => return SceneType::Indoor,
            // Business -> document/office context.
            "business" => return SceneType::Document,
            // Reportage in public space -> Street.
            "photojournalism" => return SceneType::Street,
            // "none" or an unknown future value: fall through.
            _ => {}
        }
    }

    // 2. No event: an animal subject means Wildlife only when it is wild.
    if pred.has_subject("animal") {
        if pred.animal_type.as_deref() == Some("wild") {
            return SceneType::Wildlife;
        }
        // pet / farm / captive are not Wildlife: the scene is the animal's
        // environment.
        return scene_from_environment(pred.environment.as_deref());
    }

    // 3. No event, no animal: the dominant concrete subject, in confidence order.
    for subject in &pred.subject {
        match subject.as_str() {
            "food" => return SceneType::Food,
            "document" => return SceneType::Document,
            "architecture" => return SceneType::Architecture,
            "person" => return SceneType::Portrait,
            // nature-scape / object have no scene of their own: use environment.
            "nature-scape" | "object" => {
                return scene_from_environment(pred.environment.as_deref());
            }
            _ => {}
        }
    }

    // 4. Fallback: the environment alone.
    scene_from_environment(pred.environment.as_deref())
}

/// Map a single `environment` axis value to its closest legacy [`SceneType`].
///
/// `outdoor`, the open-air catch-all, has no 20-class equivalent and stays
/// `Generic` rather than `Landscape`.
fn scene_from_environment(environment: Option<&str>) -> SceneType {
    match environment {
        Some("indoor") => SceneType::Indoor,
        Some("urban") => SceneType::Urban,
        Some("landscape") => SceneType::Landscape,
        Some("forest") => SceneType::Forest,
        Some("water") => SceneType::Water,
        Some("underwater") => SceneType::Underwater,
        // An aerial view reads as a landscape (the Aerial *attribute* is set
        // separately from pixels/EXIF, see scene_classifier::detect_meta_attributes).
        Some("sky-aerial") => SceneType::Landscape,
        // "outdoor", unknown, or missing -> neutral.
        _ => SceneType::Generic,
    }
}
