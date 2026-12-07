// File - camera_profile.rs - UI dual-naming mapping (XMP `crs:` round-trip invariant) + Layer 4d baked-baseline selector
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
// CameraProfile bridge.
// Owns the metadata surface: UI <-> `crs:CameraProfile` dual naming (XMP
// round-trip), the Layer 4d baked-baseline selector and the External-DCP
// disclosure text. Layer 4a/4b (linear cam->XYZ, including the user
// ForwardMatrix of a caller-supplied DCP) is decided pre-demosaic in
// crates/core/src/raw_processor/dcp.rs, its single owner.
//
// The Fuji film-sim mapping is `operators::film_simulation::film_sim_from_camera_profile`.
//
// X-Trans-safe: the baked baselines are pixelwise passes
// (camera_profile_presets.rs).

use redlnx_common::CameraProfile;

use super::camera_profile_presets::{self, CameraProfileBaseline};
use crate::pipeline::LinearImage;

/// Disclosure text shown under the External DCP file picker: RedLnx reads
/// user-supplied DCP files but does not include or distribute third-party profiles.
/// Must be surfaced in the UI; this is the authoritative copy the Tauri layer
/// pulls.
pub const DCP_DISCLOSURE_TEXT: &str = "External profile applied as user-supplied bridge. \
     RedLnx does not include or distribute Adobe profiles.";

/// UI selection in the Calibration panel dropdown, with RedLnx labels instead
/// of the vendor-branded names a sidecar carries. `ExternalDcp` and `Custom` carry the DCP filename /
/// verbatim profile string for round-trip preservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiSelection {
    /// Layer 4a linear; no baked profile applied.
    Neutral,
    /// Standard camera look (write: "Camera Standard").
    Standard,
    /// Standard's character on the measured reference tone curve, the base of
    /// a develop imported with the generic Standard profile (write: the
    /// sidecar's own "Adobe Standard").
    StandardCompatible,
    /// Landscape (write: "Camera Landscape").
    Landscape,
    /// Portrait (write: "Camera Portrait").
    Portrait,
    /// ColorlessLnx — RedLnx-native B&W (Acros-like channel mixer). Maps to
    /// `CameraProfileBaseline::Monochrome`.
    Monochrome,
    /// User-supplied DCP (path or filename verbatim, round-trip-safe).
    ExternalDcp(String),
    /// Verbatim preservation of any other / unknown XMP profile string
    /// (round-trip invariant). User-visible label.
    Custom(String),
}

/// Read mapping (XMP `crs:CameraProfile` -> UI selection), per the decision
/// file's table. Maker Standard / Faithful / Vivid collapse to Standard. Fuji
/// film names collapse to Standard; the look is carried by
/// `adj.film_simulation`. Unknown strings become Custom.
pub fn camera_profile_to_ui(profile: &CameraProfile) -> UiSelection {
    use CameraProfile::*;
    match profile {
        // The cross-maker default an imported file carries without a maker
        // rendering maps to Standard, where a fresh photo opens. The flat
        // rendering is the generic and the maker Neutral variants, which keep the default settings' identity reachable.
        AdobeNeutral | CanonNeutral | NikonNeutral | SonyNeutral => UiSelection::Neutral,
        AdobePortrait | CanonPortrait | NikonPortrait | SonyPortrait | OlympusPortrait
        | OlympusEPortrait => UiSelection::Portrait,
        AdobeLandscape | CanonLandscape | NikonLandscape | SonyLandscape => UiSelection::Landscape,
        // The generic Standard an imported develop names keeps the tone it was
        // edited on; a photo born here carries `CanonStandard`.
        AdobeStandard => UiSelection::StandardCompatible,
        // Native baseline substitutions, not claims of vendor colour parity.
        AdobeColor | AdobeVivid | CanonStandard | CanonFaithful | NikonStandard | NikonVivid
        | NikonFlat | SonyStandard | SonyVivid | SonyClear | SonyDeep | SonyLight
        | LeicaStandard | LeicaVivid | PanasonicStandard | PanasonicVivid | OlympusStandard
        | OlympusVivid => UiSelection::Standard,
        // RedLnx-native B&W + maker monochrome imports land on the B&W look.
        ColorlessLnx
        | AdobeMonochrome
        | CanonMonochrome
        | NikonMonochrome
        | SonyMonochrome
        | SonyBlackWhite
        | LeicaMonochrome
        | LeicaMonochromeHC
        | PanasonicMonochrome
        | PanasonicLMonochrome
        | PanasonicLMonochromeD
        | OlympusMonotone => UiSelection::Monochrome,
        // Fuji family: `film_simulation` carries the look; the selector lands
        // on Standard.
        FujifilmProvia
        | FujifilmVelvia
        | FujifilmAstia
        | FujifilmClassicChrome
        | FujifilmClassicNeg
        | FujifilmProNegHi
        | FujifilmProNegStd
        | FujifilmEterna
        | FujifilmEternaBleachBypass
        | FujifilmNostalgicNeg
        | FujifilmRealaAce
        | FujifilmAcros
        | FujifilmAcrosYe
        | FujifilmAcrosR
        | FujifilmAcrosG
        | FujifilmMonochrome
        | FujifilmMonochromeYe
        | FujifilmMonochromeR
        | FujifilmMonochromeG
        | FujifilmSepia => UiSelection::Standard,
        // Custom preserves the verbatim string so a foreign profile
        // round-trips through the UI without normalisation.
        Custom(s) => UiSelection::Custom(s.clone()),
        Embedded => UiSelection::Neutral,
        // These looks have no calibrated native equivalent. Keep the named
        // selection visible without inventing character coefficients. Sepia's
        // toning is supplied by the existing film-simulation operator.
        AdobeClear | AdobeDeep | CanonUserDefined | NikonDeepTone | SonyNightScene
        | SonyAutumnLeaves | SonySepia | LeicaNatural | PanasonicNatural | PanasonicCinelikeD
        | PanasonicCinelikeV | OlympusNatural | OlympusColorCreator | OlympusMovie => {
            UiSelection::Custom(redlnx_xmp::encode_camera_profile(profile))
        }
    }
}

/// Map a UI selection onto the Layer 4d baked-preset baseline selector.
/// External DCP / Custom selections fall back to Neutral: the linear
/// cam->XYZ layer owns those (the DCP read in raw_processor/dcp.rs), and a
/// baked look must not stack on top of a user-supplied forward matrix.
pub fn baseline_from_ui(ui: &UiSelection) -> CameraProfileBaseline {
    match ui {
        UiSelection::Neutral => CameraProfileBaseline::Neutral,
        UiSelection::Standard => CameraProfileBaseline::Standard,
        UiSelection::StandardCompatible => CameraProfileBaseline::StandardCompatible,
        UiSelection::Landscape => CameraProfileBaseline::Landscape,
        UiSelection::Portrait => CameraProfileBaseline::Portrait,
        UiSelection::Monochrome => CameraProfileBaseline::Monochrome,
        UiSelection::ExternalDcp(_) | UiSelection::Custom(_) => CameraProfileBaseline::Neutral,
    }
}

/// The baked baseline a `crs:CameraProfile` resolves to (profile -> UI
/// selection -> baseline). The one walk shared by the develop chain (character
/// preset), the GPU chain (run breaks) and the display seam (tone curve), so
/// they cannot disagree.
pub fn baseline_from_profile(profile: &CameraProfile) -> CameraProfileBaseline {
    baseline_from_ui(&camera_profile_to_ui(profile))
}

/// Layer 4d baseline-preset dispatcher. Runs on the linear buffer after the
/// cam->XYZ layer (raw_processor/dcp.rs); the two are disjoint (linear forward
/// matrix vs baked look).
///
/// The presets are character-only (`camera_profile_presets.rs`):
/// Standard/Landscape/Portrait apply saturation + hue-band + skin-wedge
/// character (tonality belongs to the CAM ODT); Monochrome (ColorlessLnx)
/// applies the Acros-like channel mixer; Neutral is a bit-exact no-op.
pub fn apply_baseline_preset(image: &mut LinearImage, baseline: CameraProfileBaseline) {
    camera_profile_presets::apply_baseline(image, baseline);
}

#[cfg(test)]
#[path = "camera_profile_tests.rs"]
mod tests;
