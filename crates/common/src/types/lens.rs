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

//! Lens correction types: distortion, chromatic aberration, defringing.

use serde::{Deserialize, Serialize};

/// A validated, destination-radius optical correction curve. The small fixed
/// capacity keeps per-photo metadata cheap to copy into the render context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensSpline {
    pub count: u8,
    pub knots: [f32; 16],
    pub values: [f32; 16],
}

impl LensSpline {
    pub fn new(knots: &[f32], values: &[f32]) -> Option<Self> {
        if !(2..=16).contains(&knots.len()) || knots.len() != values.len() {
            return None;
        }
        if knots.iter().any(|v| !v.is_finite() || *v < 0.0)
            || values.iter().any(|v| !v.is_finite() || *v <= 0.0)
            || knots.windows(2).any(|w| w[0] >= w[1])
        {
            return None;
        }
        let mut result = Self {
            count: knots.len() as u8,
            knots: [0.0; 16],
            values: [1.0; 16],
        };
        result.knots[..knots.len()].copy_from_slice(knots);
        result.values[..values.len()].copy_from_slice(values);
        Some(result)
    }

    #[inline]
    pub fn at(&self, radius: f32) -> f32 {
        let count = self.count as usize;
        if count < 2 || radius <= self.knots[0] {
            return self.values[0];
        }
        for i in 1..count {
            if radius <= self.knots[i] {
                let t = (radius - self.knots[i - 1]) / (self.knots[i] - self.knots[i - 1]);
                return self.values[i - 1] + t * (self.values[i] - self.values[i - 1]);
            }
        }
        self.values[count - 1]
    }

    #[inline]
    pub fn scaled(&self, strength: f32) -> Self {
        let mut result = *self;
        for value in &mut result.values[..self.count as usize] {
            *value = 1.0 + (*value - 1.0) * strength;
        }
        result
    }
}

/// Independent components found in the RAW header. Missing components must
/// not be fabricated; Lensfun may fill only components absent here.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EmbeddedLensCorrection {
    pub distortion: Option<LensSpline>,
    pub ca_red: Option<LensSpline>,
    pub ca_blue: Option<LensSpline>,
    pub vignetting: Option<LensSpline>,
}

impl EmbeddedLensCorrection {
    pub fn has_ca(&self) -> bool {
        self.ca_red.is_some() && self.ca_blue.is_some()
    }

    pub fn has_any(&self) -> bool {
        self.distortion.is_some() || self.has_ca() || self.vignetting.is_some()
    }
}

/// Lens correction settings for distortion, aberrations, and defringing.
// Not `Copy`: `profile_override` carries an owned String.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LensCorrections {
    /// Enable automatic lens profile-based corrections.
    pub enable_profile_corrections: bool,
    /// Crop corrected profile geometry to fill the frame. Off preserves the
    /// original field of view, including edge-clamped borders.
    #[serde(default = "default_auto_scale")]
    pub auto_scale: bool,
    /// Lens-profile override: the lensfun record key the user picked (the
    /// record `model`, or `"maker|model"` on a cross-maker clash), forced over
    /// the EXIF auto-match. `None` = auto. Any DB lens is accepted, with no
    /// mount/body check.
    pub profile_override: Option<String>,
    /// LensProfile **distortion** correction scale (0..150, 100 = full).
    /// Modulates the resolved lensfun distortion coeffs: `k_eff = k · v/100`
    /// (`crs:LensProfileDistortionScale`). Default 100. It is *not* a manual
    /// barrel/pincushion slider — that is `manual.distortion`.
    pub distortion_amount: f32,
    /// LensProfile **vignetting** correction scale (0..150, 100 = full).
    /// Modulates the resolved de-vignetting `k1/k2/k3`: `k_eff = k · v/100`
    /// (`crs:LensProfileVignettingScale`). Default 100.
    pub vignetting_amount: f32,
    /// LensProfile **lateral-CA** correction scale (0..150, 100 = full).
    /// Modulates the resolved anti-TCA per-channel scale toward identity
    /// (`crs:LensProfileChromaticAberrationScale`). Default 100.
    pub profile_ca_scale: f32,
    /// Chromatic aberration correction settings.
    pub chromatic_aberration: ChromaticAberrationSettings,
    /// Defringe settings for purple and green fringes.
    pub defringe: DefringeSettings,
    /// Manual lens correction parameters.
    pub manual: ManualLensCorrections,
}

impl Default for LensCorrections {
    fn default() -> Self {
        Self {
            enable_profile_corrections: true,
            auto_scale: true,
            profile_override: None,
            distortion_amount: 100.0,
            vignetting_amount: 100.0,
            profile_ca_scale: 100.0,
            chromatic_aberration: ChromaticAberrationSettings::default(),
            defringe: DefringeSettings::default(),
            manual: ManualLensCorrections::default(),
        }
    }
}

fn default_auto_scale() -> bool {
    true
}

/// Chromatic aberration correction settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChromaticAberrationSettings {
    /// Red/cyan fringe correction (-100 to +100).
    pub red_cyan: f32,
    /// Blue/yellow fringe correction (-100 to +100).
    pub blue_yellow: f32,
    /// Green/magenta fringe correction (-100 to +100).
    pub green_magenta: f32,
    /// Fringe amount threshold (0-100).
    pub fringe_threshold: f32,
    /// Defringe radius in pixels (0-20).
    pub defringe_radius: f32,
    /// Remove chromatic aberration checkbox.
    pub remove_chromatic_aberration: bool,
}

impl Default for ChromaticAberrationSettings {
    fn default() -> Self {
        Self {
            red_cyan: 0.0,
            blue_yellow: 0.0,
            green_magenta: 0.0,
            fringe_threshold: 50.0,
            defringe_radius: 2.0,
            remove_chromatic_aberration: false,
        }
    }
}

/// `crs:DefringePurpleAmount`/`GreenAmount` run 0-20, RedLnx's 0-100: sidecars
/// carry the 0-20 number.
pub const CRS_DEFRINGE_SCALE: f32 = 5.0;

/// Defringe settings for removing color fringes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DefringeSettings {
    /// Purple defringe amount (0-100).
    pub purple_amount: f32,
    /// Purple hue range start (0-100).
    pub purple_hue_low: f32,
    /// Purple hue range end (0-100).
    pub purple_hue_high: f32,
    /// Green defringe amount (0-100).
    pub green_amount: f32,
    /// Green hue range start (0-100).
    pub green_hue_low: f32,
    /// Green hue range end (0-100).
    pub green_hue_high: f32,
    /// Enable purple defringing.
    pub enable_purple: bool,
    /// Enable green defringing.
    pub enable_green: bool,
    /// Automatic fringe removal at strong edges, on the fixed fringe bands.
    #[serde(default)]
    pub automatic: bool,
}

impl Default for DefringeSettings {
    fn default() -> Self {
        Self {
            // 0 on both bands: a non-zero default would desaturate every
            // sidecar-less frame wherever the scene sits in the fringe hue band
            // (stage-lit wash).
            purple_amount: 0.0,
            purple_hue_low: 30.0,
            purple_hue_high: 70.0,
            green_amount: 0.0,
            green_hue_low: 40.0,
            green_hue_high: 60.0,
            enable_purple: false,
            enable_green: false,
            automatic: false,
        }
    }
}

/// Manual lens correction parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ManualLensCorrections {
    /// Barrel/pincushion distortion (-100 to +100).
    /// Negative = barrel, Positive = pincushion.
    pub distortion: f32,
    /// Distortion midpoint/center (0-100).
    pub distortion_midpoint: f32,
    /// Manual vignette amount (-100 to +100).
    pub vignette_amount: f32,
    /// Manual vignette midpoint (0-100).
    pub vignette_midpoint: f32,
    /// Horizontal perspective correction (-100 to +100).
    pub horizontal_perspective: f32,
    /// Vertical perspective correction (-100 to +100).
    pub vertical_perspective: f32,
    /// Aspect ratio adjustment (-100 to +100).
    pub aspect_ratio: f32,
    /// Scale factor for the image (0-200, where 100 is no change).
    pub scale: f32,
    /// Rotation angle in degrees (-15 to +15).
    pub rotation: f32,
    /// X offset for distortion center.
    pub center_x: f32,
    /// Y offset for distortion center.
    pub center_y: f32,
}

impl Default for ManualLensCorrections {
    fn default() -> Self {
        Self {
            distortion: 0.0,
            distortion_midpoint: 50.0,
            vignette_amount: 0.0,
            vignette_midpoint: 50.0,
            horizontal_perspective: 0.0,
            vertical_perspective: 0.0,
            aspect_ratio: 0.0,
            scale: 100.0,
            rotation: 0.0,
            center_x: 0.0,
            center_y: 0.0,
        }
    }
}
