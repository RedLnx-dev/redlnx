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

//! Creative effects types including grain and vignette.
//!
//! This module provides types for applying creative effects
//! like film grain and vignetting to images.

use serde::{Deserialize, Serialize};

/// Film grain settings for adding texture to images.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GrainSettings {
    /// Enable grain effect.
    pub enabled: bool,
    /// Grain amount/intensity (0-100).
    pub amount: f32,
    /// Grain size (0-100, higher = larger grains).
    pub size: f32,
    /// Grain roughness (0-100).
    pub roughness: f32,
    /// Apply color grain (vs luminance only).
    pub color_grain: bool,
    /// Film type emulation.
    pub film_type: FilmGrainType,
}

impl Default for GrainSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 25.0,
            size: 25.0,
            roughness: 50.0,
            color_grain: false,
            film_type: FilmGrainType::Generic,
        }
    }
}

/// Film grain type/emulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FilmGrainType {
    /// Generic digital grain.
    #[default]
    Generic,
    /// Kodak Tri-X 400 emulation.
    KodakTriX,
    /// Kodak Portra 400 emulation.
    KodakPortra,
    /// Ilford Delta 3200 emulation.
    IlfordDelta,
    /// Fujifilm Neopan emulation.
    FujifilmNeopan,
    /// Custom grain characteristics.
    Custom,
}

/// Vignette settings for darkening/lightening image edges.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VignetteSettings {
    /// Enable vignette effect.
    pub enabled: bool,
    /// Vignette amount (-100 to +100, negative = light edges).
    pub amount: f32,
    /// Midpoint of vignette effect (0-100).
    /// Lower values push vignette toward center.
    pub midpoint: f32,
    /// Vignette roundness on the crs: scale (-100 to +100): -100 a rounded
    /// rectangle, 0 the ellipse of the frame, +100 a circle.
    pub roundness: f32,
    /// Vignette feathering (0-100, 0 = hard edge).
    pub feather: f32,
    /// Style of vignette.
    pub style: VignetteStyle,
    /// Highlight priority (protect highlights from vignette).
    pub highlight_priority: bool,
    /// Post-crop highlight contrast/protection amount (0-100), `crs:` scale.
    #[serde(default)]
    pub highlight_contrast: f32,
}

impl Default for VignetteSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 0.0,
            midpoint: 50.0,
            roundness: 0.0,
            feather: 50.0,
            style: VignetteStyle::HighlightPriority,
            highlight_priority: true,
            highlight_contrast: 0.0,
        }
    }
}

/// Vignette style/type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VignetteStyle {
    /// Highlight priority vignette (standard).
    #[default]
    HighlightPriority,
    /// Color priority vignette.
    ColorPriority,
    /// Paint overlay vignette.
    PaintOverlay,
    /// Post-crop vignette (applied after crop).
    PostCrop,
    /// Soft/gradual vignette.
    Soft,
    /// Hard/movie-style vignette.
    Hard,
}

/// Split toning effect: a Gradient Map from the
/// shadow tint through neutral grey to the highlight tint, in Soft Light at
/// `strength` opacity. `balance` moves the grey stop. Persisted as
/// `redlnx:SplitToning`; `crs:SplitToning*` maps to Color Grading instead.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitToning {
    /// Enable split toning.
    pub enabled: bool,
    /// Highlights hue (0-360 degrees).
    pub highlights_hue: f32,
    /// Highlights saturation (0-100).
    pub highlights_saturation: f32,
    /// Shadows hue (0-360 degrees).
    pub shadows_hue: f32,
    /// Shadows saturation (0-100).
    pub shadows_saturation: f32,
    /// Balance between highlights and shadows (-100 to +100).
    /// Negative = favor shadows, Positive = favor highlights.
    pub balance: f32,
    /// Opacity of the toning layer (0-100).
    pub strength: f32,
}

impl Default for SplitToning {
    fn default() -> Self {
        // Warm highlights over cool shadows, the pairing the recipes start from,
        // as half-saturated stops; the layer at 30%, inside their 20-50%.
        Self {
            enabled: false,
            highlights_hue: 45.0,
            highlights_saturation: 50.0,
            shadows_hue: 225.0,
            shadows_saturation: 50.0,
            balance: 0.0,
            strength: 30.0,
        }
    }
}

/// Colorize effect: every pixel
/// keeps its lightness and takes one hue and saturation, at `strength` opacity.
/// The tint "Toned" in the Basic panel uses. RedLnx-native (persisted as
/// `redlnx:Colorize`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorizeSettings {
    pub enabled: bool,
    /// Hue (0-360 degrees).
    pub hue: f32,
    /// Saturation (0-100).
    pub saturation: f32,
    /// Opacity of the colorized layer (0-100).
    pub strength: f32,
}

impl Default for ColorizeSettings {
    fn default() -> Self {
        // The sepia of the recipes: hue 35-40, saturation 25, full opacity.
        Self {
            enabled: false,
            hue: 35.0,
            saturation: 25.0,
            strength: 100.0,
        }
    }
}

/// Soften (Orton effect) settings — the Orton sandwich: a blurred copy in
/// Multiply over the sharp one, each at half density so a flat tone keeps its
/// value, at `mix` opacity. Persisted via `redlnx:Soften*`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SoftenSettings {
    /// Enable the soften effect.
    pub enabled: bool,
    /// Blur size (0-100, quadratic fraction of the 1%-of-diagonal radius).
    pub size: f32,
    /// Saturation of the blurred copy (0-100%); only ever desaturates.
    pub saturation: f32,
    /// Brightness lift of the blurred copy, in EV (-2..+2).
    pub brightness: f32,
    /// Mix of the effect back over the original (0-100%).
    pub mix: f32,
}

impl Default for SoftenSettings {
    fn default() -> Self {
        // Classic luminous Orton glow: moderate blur (size 50), gentle EV lift
        // and slight blur desaturation so enabling Soften reads cleanly right away.
        Self {
            enabled: false,
            size: 50.0,
            saturation: 88.0,
            brightness: 0.25,
            mix: 50.0,
        }
    }
}

/// Bloom (highlight glow) settings: the highlights
/// past a Levels black point, blurred, screened back. Persisted via
/// `redlnx:Bloom*`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BloomSettings {
    /// Enable the bloom effect.
    pub enabled: bool,
    /// Glow size (0-100, fraction of the 2%-of-diagonal blur radius).
    pub size: f32,
    /// Levels black point on the encoded luminance (0-100, 100 ~ white).
    pub threshold: f32,
    /// Opacity of the screened glow (0-100).
    pub strength: f32,
}

impl Default for BloomSettings {
    fn default() -> Self {
        // The recipe's 10-20 px blur on a 24 MP frame (size 12), the highlights
        // as Color Range picks them (upper quarter of the tones), a low opacity.
        Self {
            enabled: false,
            size: 12.0,
            threshold: 75.0,
            strength: 25.0,
        }
    }
}

/// Halation settings: Bloom's Levels-gated highlight + blur chain, screened
/// through a warm channel mix, modelling the red halo film gets when light
/// reflects off the base and re-exposes the emulsion. Persisted via
/// `redlnx:Halation*`; `enabled: false` (default) is a no-op.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HalationSettings {
    /// Enable the halation effect.
    pub enabled: bool,
    /// Glow size (0-100, fraction of the 2%-of-diagonal blur radius).
    pub size: f32,
    /// Levels black point on the encoded luminance (0-100, 100 ~ white).
    pub threshold: f32,
    /// Opacity of the screened glow (0-100).
    pub strength: f32,
    /// Warmth of the tint (0-100): 0 ~ achromatic (≈ bloom), higher pushes the
    /// glow toward red/orange (attenuates green, then blue).
    pub warmth: f32,
}

impl Default for HalationSettings {
    fn default() -> Self {
        // Only the brightest highlights (encoded 88 is scene-linear 0.75), a
        // compact halo, the screened layer at a quarter opacity, full warmth
        // for a film-red halo.
        Self {
            enabled: false,
            size: 18.0,
            threshold: 88.0,
            strength: 25.0,
            warmth: 100.0,
        }
    }
}

/// Anamorphic glow: the highlights as an anamorphic lens draws them. A round
/// glow like Bloom's, tinted like Halation's, and the horizontal streak the
/// lens pulls through each small light. `streak` makes the flares evident, from
/// none at 0; `warmth` runs from the lens's blue (-100) to amber (+100).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnamorphicSettings {
    pub enabled: bool,
    /// Opacity of the screened light (0-100).
    pub strength: f32,
    /// Glow size (0-100, fraction of the 2%-of-diagonal blur radius).
    pub size: f32,
    /// Levels black point on the encoded luminance (0-100, 100 ~ white).
    pub threshold: f32,
    /// Length and opacity of the streaks (0-100).
    pub streak: f32,
    /// Tint of the light (-100 blue to +100 amber).
    pub warmth: f32,
}
impl Default for AnamorphicSettings {
    fn default() -> Self {
        // Bloom's low opacity on the brighter lights only, a glow a little
        // wider than its own, streaks at half travel in the blue an uncoated
        // anamorphic front element gives them.
        Self {
            enabled: false,
            strength: 40.0,
            size: 20.0,
            threshold: 85.0,
            streak: 50.0,
            warmth: -40.0,
        }
    }
}

/// Creative optical diffusion: a blurred
/// copy in Normal (`softness`, half opacity at 100) and the light the blurred
/// highlights spill past their own area screened (`veil` widens it), at
/// `strength` opacity; `blacks` keeps the shadows clear. No physical
/// filter-density equivalence is implied.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProMistSettings {
    pub enabled: bool,
    pub strength: f32,
    pub size: f32,
    /// Highlight threshold on encoded luma (0-100, default 62 ~ 0.35 linear).
    pub threshold: f32,
    pub veil: f32,
    pub blacks: f32,
    pub softness: f32,
    pub color: f32,
}
impl Default for ProMistSettings {
    fn default() -> Self {
        // The recipes' blur of 0.8% of the long edge (size 64) at 40% opacity;
        // a quarter of it is the plain diffused copy, so skin keeps its texture.
        // The blacks are protected by less than half: a halo is read on the
        // dark around a light, where full protection would remove it.
        Self {
            enabled: false,
            strength: 40.0,
            size: 64.0,
            threshold: 62.0,
            veil: 50.0,
            blacks: 40.0,
            softness: 50.0,
            color: 100.0,
        }
    }
}

/// Dark Orton: a blurred copy in Multiply at
/// `strength` opacity (half the layer at 100), held off the `highlights`;
/// `density` is a Levels midtone on the copy, `saturation` its colour.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DarkOrtonSettings {
    pub enabled: bool,
    pub strength: f32,
    pub size: f32,
    pub density: f32,
    pub highlights: f32,
    pub saturation: f32,
}
impl Default for DarkOrtonSettings {
    fn default() -> Self {
        // The recipes' 20 px blur on a 20 MP frame (size 40), Multiply with no
        // Levels or saturation step, at 20%: the low end of their 10-70% opacity.
        Self {
            enabled: false,
            strength: 40.0,
            size: 40.0,
            density: 0.0,
            highlights: 80.0,
            saturation: 100.0,
        }
    }
}

/// Crisp, an Orton with detail: a blurred copy with its Levels pulled in, in Normal at
/// low opacity for the glow, and a High Pass of the sharp image in Soft Light
/// for the edges. `strength` scales the glow, `detail` the High Pass, `size`
/// the blur and `contrast` the Levels on the blurred copy.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrispSettings {
    pub enabled: bool,
    pub strength: f32,
    pub size: f32,
    pub detail: f32,
    pub contrast: f32,
}
impl Default for CrispSettings {
    fn default() -> Self {
        // The recipes' glow at 15% opacity (strength 50 of a 30% ceiling), a
        // blur near 1% of the long edge (size 40, as Dark Orton), Levels at
        // 60% of the recipes' contrast (black 25, white 245), held on
        // mid-grey, and the High Pass in Soft Light at 60%.
        Self {
            enabled: false,
            strength: 50.0,
            size: 40.0,
            detail: 60.0,
            contrast: 60.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LightWrapSettings {
    pub enabled: bool,
    pub strength: f32,
    pub size: f32,
    /// Selection receiving light; the surrounding unselected area is the source.
    pub mask_id: String,
}
impl Default for LightWrapSettings {
    fn default() -> Self {
        // A wrap about 1% of the short side wide (size 70), where compositing
        // guides put it, at 80% of full intensity.
        Self {
            enabled: false,
            strength: 40.0,
            size: 70.0,
            mask_id: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BleachBypassSettings {
    pub enabled: bool,
    pub strength: f32,
}
impl Default for BleachBypassSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            strength: 50.0,
        }
    }
}

/// Lens Blur panel settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LensBlurSettings {
    /// RedLnx relative focus (0 near, 1 far); absent preserves imported uniform blur.
    #[serde(default)]
    pub depth_focus: Option<f32>,
    /// Width of the sharp relative-depth interval; zero retains point focus.
    #[serde(default)]
    pub depth_focus_width: f32,
    /// Whether Lens Blur is enabled.
    pub enabled: bool,
    pub blur_amount: f32,
    pub bokeh_shape: i32,
    pub bokeh_shape_detail: f32,
    pub highlights_threshold: f32,
    pub highlights_boost: f32,
    pub cat_eye_amount: f32,
    pub cat_eye_scale: f32,
    pub bokeh_aspect: f32,
    pub bokeh_rotation: f32,
    pub spherical_aberration: f32,
    #[serde(default)]
    pub focal_range: Option<String>,
    #[serde(default)]
    pub focal_range_source: Option<String>,
    #[serde(default)]
    pub subject_range: Option<String>,
    #[serde(default)]
    pub sampled_range: Option<String>,
    #[serde(default)]
    pub sampled_area: Option<String>,
    #[serde(default)]
    pub depth_source: Option<String>,
}

/// Dehaze settings for atmospheric haze removal.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DehazeSettings {
    /// Enable dehaze effect.
    pub enabled: bool,
    /// Dehaze amount (-100 to +100).
    /// Negative adds haze, positive removes haze.
    pub amount: f32,
    /// Depth cutoff for dehaze (0-100).
    /// Controls how far into the image dehaze is applied.
    pub depth: f32,
    /// Local contrast enhancement (0-100).
    pub local_contrast: f32,
}

impl Default for DehazeSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 0.0,
            depth: 50.0,
            local_contrast: 0.0,
        }
    }
}

/// Clarity/texture settings for midtone contrast.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClaritySettings {
    /// Enable clarity effect.
    pub enabled: bool,
    /// Clarity amount (-100 to +100).
    pub amount: f32,
    /// Clarity mode/type.
    pub mode: ClarityMode,
    /// Texture amount for fine detail (-100 to +100).
    pub texture: f32,
    /// Small detail emphasis (0-100).
    pub small_details: f32,
    /// Large detail emphasis (0-100).
    pub large_details: f32,
}

impl Default for ClaritySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: 0.0,
            mode: ClarityMode::Normal,
            texture: 0.0,
            small_details: 50.0,
            large_details: 50.0,
        }
    }
}

/// Clarity processing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClarityMode {
    /// Standard clarity.
    #[default]
    Normal,
    /// Low clarity (subtle).
    Low,
    /// High clarity (strong).
    High,
    /// Punch/clarity boost.
    Punch,
    /// Natural clarity.
    Natural,
    /// Soft clarity.
    Soft,
}
