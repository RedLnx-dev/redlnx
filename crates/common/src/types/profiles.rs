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

//! Camera profile and film simulation types.
//!
//! This module provides types for camera-specific color profiles,
//! film simulations, and monochrome settings.

use serde::{Deserialize, Serialize};

/// Camera profile selection for different camera brands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CameraProfile {
    // Generic profiles, for every camera
    /// Standard profile.
    /// A stored `RedLnxPairing`, a removed profile, reads as this one.
    #[default]
    #[serde(alias = "RedLnxPairing")]
    AdobeStandard,
    /// Color profile.
    AdobeColor,
    /// Landscape profile (RedLnx Landscape).
    AdobeLandscape,
    /// Portrait profile (RedLnx Portrait).
    AdobePortrait,
    /// Vivid profile.
    AdobeVivid,
    /// Monochrome profile.
    AdobeMonochrome,
    /// Neutral profile (RedLnx Neutral).
    AdobeNeutral,
    /// Clear profile.
    AdobeClear,
    /// Deep profile.
    AdobeDeep,

    // Canon profiles
    /// Canon Standard.
    CanonStandard,
    /// Canon Portrait.
    CanonPortrait,
    /// Canon Landscape.
    CanonLandscape,
    /// Canon Neutral.
    CanonNeutral,
    /// Canon Faithful.
    CanonFaithful,
    /// Canon Monochrome.
    CanonMonochrome,
    /// Canon User Defined.
    CanonUserDefined,

    // Nikon profiles
    /// Nikon Standard.
    NikonStandard,
    /// Nikon Neutral.
    NikonNeutral,
    /// Nikon Vivid.
    NikonVivid,
    /// Nikon Monochrome.
    NikonMonochrome,
    /// Nikon Portrait.
    NikonPortrait,
    /// Nikon Landscape.
    NikonLandscape,
    /// Nikon Flat.
    NikonFlat,
    /// Nikon Deep Tone.
    NikonDeepTone,

    // Sony profiles
    /// Sony Standard.
    SonyStandard,
    /// Sony Vivid.
    SonyVivid,
    /// Sony Neutral.
    SonyNeutral,
    /// Sony Clear.
    SonyClear,
    /// Sony Deep.
    SonyDeep,
    /// Sony Light.
    SonyLight,
    /// Sony Portrait.
    SonyPortrait,
    /// Sony Landscape.
    SonyLandscape,
    /// Sony Night Scene.
    SonyNightScene,
    /// Sony Autumn Leaves.
    SonyAutumnLeaves,
    /// Sony B&W.
    SonyBlackWhite,
    /// Sony Monochrome.
    SonyMonochrome,
    /// Sony Sepia.
    SonySepia,

    // Fujifilm profiles
    /// Fujifilm Provia/Standard.
    FujifilmProvia,
    /// Fujifilm Velvia/Vivid.
    FujifilmVelvia,
    /// Fujifilm Astia/Soft.
    FujifilmAstia,
    /// Fujifilm Classic Chrome.
    FujifilmClassicChrome,
    /// Fujifilm Pro Neg Hi.
    FujifilmProNegHi,
    /// Fujifilm Pro Neg Std.
    FujifilmProNegStd,
    /// Fujifilm Classic Neg.
    FujifilmClassicNeg,
    /// Fujifilm Eterna/Cinema.
    FujifilmEterna,
    /// Fujifilm Eterna Bleach Bypass.
    FujifilmEternaBleachBypass,
    /// Fujifilm Acros (B&W).
    FujifilmAcros,
    /// Fujifilm Acros + Ye Filter.
    FujifilmAcrosYe,
    /// Fujifilm Acros + R Filter.
    FujifilmAcrosR,
    /// Fujifilm Acros + G Filter.
    FujifilmAcrosG,
    /// Fujifilm Monochrome.
    FujifilmMonochrome,
    /// Fujifilm Monochrome + Ye Filter.
    FujifilmMonochromeYe,
    /// Fujifilm Monochrome + R Filter.
    FujifilmMonochromeR,
    /// Fujifilm Monochrome + G Filter.
    FujifilmMonochromeG,
    /// Fujifilm Sepia.
    FujifilmSepia,
    /// Fujifilm Nostalgic Neg.
    FujifilmNostalgicNeg,
    /// Fujifilm Reala Ace.
    FujifilmRealaAce,

    // Leica profiles
    /// Leica Standard.
    LeicaStandard,
    /// Leica Vivid.
    LeicaVivid,
    /// Leica Natural.
    LeicaNatural,
    /// Leica Monochrome.
    LeicaMonochrome,
    /// Leica Monochrome HC.
    LeicaMonochromeHC,

    // Panasonic profiles
    /// Panasonic Standard.
    PanasonicStandard,
    /// Panasonic Vivid.
    PanasonicVivid,
    /// Panasonic Natural.
    PanasonicNatural,
    /// Panasonic Monochrome.
    PanasonicMonochrome,
    /// Panasonic L.Monochrome.
    PanasonicLMonochrome,
    /// Panasonic L.Monochrome D.
    PanasonicLMonochromeD,
    /// Panasonic Cinelike D.
    PanasonicCinelikeD,
    /// Panasonic Cinelike V.
    PanasonicCinelikeV,

    // Olympus profiles
    /// Olympus Standard.
    OlympusStandard,
    /// Olympus Vivid.
    OlympusVivid,
    /// Olympus Natural.
    OlympusNatural,
    /// Olympus Portrait.
    OlympusPortrait,
    /// Olympus Monotone.
    OlympusMonotone,
    /// Olympus Color Creator.
    OlympusColorCreator,
    /// Olympus e-Portrait.
    OlympusEPortrait,
    /// Olympus Movie.
    OlympusMovie,

    // RedLnx-native signature profiles (not maker-branded)
    /// ColorlessLnx: B&W signature whose character is the channel mixer
    /// (render `MONOCHROME_ACROS_STANDARD`); tonality comes from the CAM stage.
    /// Make-agnostic, so it is outside `generic_profile_family` and
    /// `normalize_camera_profile_with_make` passes it through.
    ColorlessLnx,

    // Custom profile
    /// Custom user profile.
    Custom(String),
    /// Embedded camera profile from raw file.
    Embedded,
}

/// Fujifilm film simulation modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FilmSimulation {
    /// Provia/Standard - balanced, natural colors.
    #[default]
    Provia,
    /// Velvia/Vivid - high contrast, saturated colors.
    Velvia,
    /// Astia/Soft - soft, muted colors for portraits.
    Astia,
    /// Classic Chrome - muted tones, film-like.
    ClassicChrome,
    /// Pro Neg Hi - high contrast, professional portrait.
    ProNegHi,
    /// Pro Neg Std - standard contrast, professional portrait.
    ProNegStd,
    /// Classic Neg - new negative film look.
    ClassicNeg,
    /// Eterna/Cinema - cinematic, desaturated.
    Eterna,
    /// Eterna Bleach Bypass - high contrast, low saturation.
    EternaBleachBypass,
    /// Acros - black and white.
    Acros,
    /// Acros + Yellow Filter.
    AcrosYellow,
    /// Acros + Yellow Filter (alternative name).
    AcrosYe,
    /// Acros + Red Filter.
    AcrosRed,
    /// Acros + Red Filter (alternative name).
    AcrosR,
    /// Acros + Green Filter.
    AcrosGreen,
    /// Acros + Green Filter (alternative name).
    AcrosG,
    /// Monochrome.
    Monochrome,
    /// Monochrome + Yellow Filter.
    MonochromeYellow,
    /// Monochrome + Red Filter.
    MonochromeRed,
    /// Monochrome + Green Filter.
    MonochromeGreen,
    /// Sepia.
    Sepia,
    /// Nostalgic Neg - warm, nostalgic colors.
    NostalgicNeg,
    /// Reala Ace - new standard film simulation.
    RealaAce,
}

pub fn camera_profile_for_film_simulation(sim: FilmSimulation) -> CameraProfile {
    match sim {
        FilmSimulation::Provia => CameraProfile::FujifilmProvia,
        FilmSimulation::Velvia => CameraProfile::FujifilmVelvia,
        FilmSimulation::Astia => CameraProfile::FujifilmAstia,
        FilmSimulation::ClassicChrome => CameraProfile::FujifilmClassicChrome,
        FilmSimulation::ProNegHi => CameraProfile::FujifilmProNegHi,
        FilmSimulation::ProNegStd => CameraProfile::FujifilmProNegStd,
        FilmSimulation::ClassicNeg => CameraProfile::FujifilmClassicNeg,
        FilmSimulation::Eterna => CameraProfile::FujifilmEterna,
        FilmSimulation::EternaBleachBypass => CameraProfile::FujifilmEternaBleachBypass,
        FilmSimulation::Acros => CameraProfile::FujifilmAcros,
        FilmSimulation::AcrosYellow | FilmSimulation::AcrosYe => CameraProfile::FujifilmAcrosYe,
        FilmSimulation::AcrosRed | FilmSimulation::AcrosR => CameraProfile::FujifilmAcrosR,
        FilmSimulation::AcrosGreen | FilmSimulation::AcrosG => CameraProfile::FujifilmAcrosG,
        FilmSimulation::Monochrome => CameraProfile::FujifilmMonochrome,
        FilmSimulation::MonochromeYellow => CameraProfile::FujifilmMonochromeYe,
        FilmSimulation::MonochromeRed => CameraProfile::FujifilmMonochromeR,
        FilmSimulation::MonochromeGreen => CameraProfile::FujifilmMonochromeG,
        FilmSimulation::Sepia => CameraProfile::FujifilmSepia,
        FilmSimulation::NostalgicNeg => CameraProfile::FujifilmNostalgicNeg,
        FilmSimulation::RealaAce => CameraProfile::FujifilmRealaAce,
    }
}

/// True when a [`CameraProfile`] is a black-&-white (monochrome) profile.
///
/// Covers every brand's mono variants, broader than the writer's Fuji-only
/// `is_monochrome_adjustments`, because the decision-plan B&W signal needs
/// them all. Sepia is toned colour, not B&W.
pub fn is_monochrome_profile(profile: &CameraProfile) -> bool {
    matches!(
        profile,
        CameraProfile::AdobeMonochrome
            | CameraProfile::CanonMonochrome
            | CameraProfile::NikonMonochrome
            | CameraProfile::SonyMonochrome
            | CameraProfile::SonyBlackWhite
            | CameraProfile::FujifilmAcros
            | CameraProfile::FujifilmAcrosYe
            | CameraProfile::FujifilmAcrosR
            | CameraProfile::FujifilmAcrosG
            | CameraProfile::FujifilmMonochrome
            | CameraProfile::FujifilmMonochromeYe
            | CameraProfile::FujifilmMonochromeR
            | CameraProfile::FujifilmMonochromeG
            | CameraProfile::LeicaMonochrome
            | CameraProfile::LeicaMonochromeHC
            | CameraProfile::PanasonicMonochrome
            | CameraProfile::PanasonicLMonochrome
            | CameraProfile::PanasonicLMonochromeD
            | CameraProfile::OlympusMonotone
            | CameraProfile::ColorlessLnx
    )
}

/// True when a [`FilmSimulation`] is black-&-white. Sepia is toned colour, not
/// B&W.
pub fn is_monochrome_film_simulation(sim: &FilmSimulation) -> bool {
    matches!(
        sim,
        FilmSimulation::Acros
            | FilmSimulation::AcrosYellow
            | FilmSimulation::AcrosYe
            | FilmSimulation::AcrosRed
            | FilmSimulation::AcrosR
            | FilmSimulation::AcrosGreen
            | FilmSimulation::AcrosG
            | FilmSimulation::Monochrome
            | FilmSimulation::MonochromeYellow
            | FilmSimulation::MonochromeRed
            | FilmSimulation::MonochromeGreen
    )
}

/// Dynamic range settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DynamicRange {
    /// Standard dynamic range (100%).
    #[default]
    DR100,
    /// 200% dynamic range.
    DR200,
    /// 400% dynamic range.
    DR400,
    /// Auto dynamic range selection.
    Auto,
}

/// Monochrome/B&W settings with filters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MonochromeSettings {
    /// Enable monochrome mode.
    pub enabled: bool,
    /// Monochrome filter type.
    pub filter: MonochromeFilter,
    /// Filter strength (0-100).
    pub filter_strength: f32,
    /// Toning color for monochrome.
    pub toning: ToningColor,
    /// Toning intensity (0-100).
    pub toning_intensity: f32,
    /// Contrast for B&W (0-100).
    pub contrast: f32,
    /// Shadow toning (split toning for shadows).
    pub shadow_toning: Option<ToningColor>,
    /// Highlight toning (split toning for highlights).
    pub highlight_toning: Option<ToningColor>,
}

impl Default for MonochromeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            filter: MonochromeFilter::None,
            filter_strength: 50.0,
            toning: ToningColor::None,
            toning_intensity: 0.0,
            contrast: 0.0,
            shadow_toning: None,
            highlight_toning: None,
        }
    }
}

/// Monochrome filter types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MonochromeFilter {
    /// No filter.
    #[default]
    None,
    /// Yellow filter - darkens blues, lightens yellows.
    Yellow,
    /// Orange filter - stronger sky darkening.
    Orange,
    /// Red filter - very strong sky darkening.
    Red,
    /// Green filter - lightens greens, darkens reds.
    Green,
    /// Blue filter - lightens blues, darkens yellows.
    Blue,
}

/// Toning colors for monochrome images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ToningColor {
    /// No toning (neutral B&W).
    #[default]
    None,
    /// Sepia/brown toning.
    Sepia,
    /// Warm tone.
    Warm,
    /// Cool tone.
    Cool,
    /// Green tone.
    Green,
    /// Blue tone (cyanotype).
    Blue,
    /// Purple tone.
    Purple,
    /// Red tone.
    Red,
    /// Custom color.
    Custom(u8, u8, u8), // RGB values
}

/// Filter strength/intensity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FilterStrength {
    /// Filter intensity (0-100).
    pub intensity: f32,
    /// Blend mode with original.
    pub blend_mode: FilterBlendMode,
    /// Opacity of filter effect (0-100).
    pub opacity: f32,
}

impl Default for FilterStrength {
    fn default() -> Self {
        Self {
            intensity: 50.0,
            blend_mode: FilterBlendMode::Normal,
            opacity: 100.0,
        }
    }
}

/// Filter blend modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FilterBlendMode {
    /// Normal blend.
    #[default]
    Normal,
    /// Multiply blend.
    Multiply,
    /// Screen blend.
    Screen,
    /// Overlay blend.
    Overlay,
    /// Soft light blend.
    SoftLight,
    /// Hard light blend.
    HardLight,
    /// Color blend.
    Color,
    /// Luminosity blend.
    Luminosity,
}

/// Profile settings bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileSettings {
    /// Selected camera profile.
    pub profile: CameraProfile,
    /// Film simulation (if applicable).
    pub film_simulation: Option<FilmSimulation>,
    /// Dynamic range setting.
    pub dynamic_range: DynamicRange,
    /// Monochrome settings.
    pub monochrome: MonochromeSettings,
    /// Amount of profile effect (0-100).
    pub amount: f32,
    /// Apply as calibration (affects raw processing).
    pub apply_as_calibration: bool,
}

impl Default for ProfileSettings {
    fn default() -> Self {
        Self {
            profile: CameraProfile::default(),
            film_simulation: None,
            dynamic_range: DynamicRange::default(),
            monochrome: MonochromeSettings::default(),
            amount: 100.0,
            apply_as_calibration: false,
        }
    }
}

/// Profile browser/search options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileBrowserOptions {
    /// Filter by camera brand.
    pub camera_brand: Option<String>,
    /// Filter by camera model.
    pub camera_model: Option<String>,
    /// Show only monochrome profiles.
    pub monochrome_only: bool,
    /// Show only color profiles.
    pub color_only: bool,
    /// Show the generic profiles.
    pub show_adobe: bool,
    /// Show camera matching profiles.
    pub show_camera_matching: bool,
    /// Show legacy profiles.
    pub show_legacy: bool,
    /// Show user profiles.
    pub show_user: bool,
    /// Sort order.
    pub sort_by: ProfileSortOrder,
}

impl Default for ProfileBrowserOptions {
    fn default() -> Self {
        Self {
            camera_brand: None,
            camera_model: None,
            monochrome_only: false,
            color_only: false,
            show_adobe: true,
            show_camera_matching: true,
            show_legacy: false,
            show_user: true,
            sort_by: ProfileSortOrder::Name,
        }
    }
}

/// Profile sort order options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileSortOrder {
    /// Sort alphabetically by name.
    Name,
    /// Sort by camera brand.
    Brand,
    /// Sort by type (color, monochrome, etc.).
    Type,
    /// Sort by recently used.
    RecentlyUsed,
    /// Custom user order.
    Custom,
}
