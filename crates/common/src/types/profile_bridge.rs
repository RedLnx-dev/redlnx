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

//! Camera profiles by brand: the profiles a brand offers, the brand of a
//! profile or of a camera make, and whether a profile may land on a body.

use crate::CameraProfile;

/// Get all profiles for a given brand.
pub fn profiles_for_brand(brand: &str) -> Vec<CameraProfile> {
    match brand.to_lowercase().as_str() {
        "adobe" => vec![
            CameraProfile::AdobeStandard,
            CameraProfile::AdobeColor,
            CameraProfile::AdobeLandscape,
            CameraProfile::AdobePortrait,
            CameraProfile::AdobeVivid,
            CameraProfile::AdobeMonochrome,
            CameraProfile::AdobeNeutral,
            CameraProfile::AdobeClear,
            CameraProfile::AdobeDeep,
        ],
        "canon" => vec![
            CameraProfile::CanonStandard,
            CameraProfile::CanonPortrait,
            CameraProfile::CanonLandscape,
            CameraProfile::CanonNeutral,
            CameraProfile::CanonFaithful,
            CameraProfile::CanonMonochrome,
        ],
        "nikon" => vec![
            CameraProfile::NikonStandard,
            CameraProfile::NikonNeutral,
            CameraProfile::NikonVivid,
            CameraProfile::NikonMonochrome,
            CameraProfile::NikonPortrait,
            CameraProfile::NikonLandscape,
            CameraProfile::NikonFlat,
            CameraProfile::NikonDeepTone,
        ],
        "sony" => vec![
            CameraProfile::SonyStandard,
            CameraProfile::SonyVivid,
            CameraProfile::SonyNeutral,
            CameraProfile::SonyClear,
            CameraProfile::SonyDeep,
            CameraProfile::SonyLight,
            CameraProfile::SonyPortrait,
            CameraProfile::SonyLandscape,
            CameraProfile::SonyNightScene,
            CameraProfile::SonyAutumnLeaves,
            CameraProfile::SonyBlackWhite,
            CameraProfile::SonyMonochrome,
            CameraProfile::SonySepia,
        ],
        "fujifilm" | "fuji" => vec![
            CameraProfile::FujifilmProvia,
            CameraProfile::FujifilmVelvia,
            CameraProfile::FujifilmAstia,
            CameraProfile::FujifilmClassicChrome,
            CameraProfile::FujifilmProNegHi,
            CameraProfile::FujifilmProNegStd,
            CameraProfile::FujifilmClassicNeg,
            CameraProfile::FujifilmEterna,
            CameraProfile::FujifilmEternaBleachBypass,
            CameraProfile::FujifilmAcros,
            CameraProfile::FujifilmAcrosYe,
            CameraProfile::FujifilmAcrosR,
            CameraProfile::FujifilmAcrosG,
            CameraProfile::FujifilmMonochrome,
            CameraProfile::FujifilmMonochromeYe,
            CameraProfile::FujifilmMonochromeR,
            CameraProfile::FujifilmMonochromeG,
            CameraProfile::FujifilmSepia,
            CameraProfile::FujifilmNostalgicNeg,
            CameraProfile::FujifilmRealaAce,
        ],
        "leica" => vec![
            CameraProfile::LeicaStandard,
            CameraProfile::LeicaVivid,
            CameraProfile::LeicaNatural,
            CameraProfile::LeicaMonochrome,
            CameraProfile::LeicaMonochromeHC,
        ],
        "panasonic" => vec![
            CameraProfile::PanasonicStandard,
            CameraProfile::PanasonicVivid,
            CameraProfile::PanasonicNatural,
            CameraProfile::PanasonicMonochrome,
            CameraProfile::PanasonicLMonochrome,
            CameraProfile::PanasonicLMonochromeD,
            CameraProfile::PanasonicCinelikeD,
            CameraProfile::PanasonicCinelikeV,
        ],
        "olympus" => vec![
            CameraProfile::OlympusStandard,
            CameraProfile::OlympusVivid,
            CameraProfile::OlympusNatural,
            CameraProfile::OlympusPortrait,
            CameraProfile::OlympusMonotone,
            CameraProfile::OlympusColorCreator,
            CameraProfile::OlympusEPortrait,
            CameraProfile::OlympusMovie,
        ],
        _ => vec![CameraProfile::AdobeStandard],
    }
}

/// Get the brand name for a profile.
pub fn profile_brand(profile: &CameraProfile) -> &'static str {
    match profile {
        CameraProfile::AdobeStandard
        | CameraProfile::AdobeColor
        | CameraProfile::AdobeLandscape
        | CameraProfile::AdobePortrait
        | CameraProfile::AdobeVivid
        | CameraProfile::AdobeMonochrome
        | CameraProfile::AdobeNeutral
        | CameraProfile::AdobeClear
        | CameraProfile::AdobeDeep => "Adobe",
        CameraProfile::CanonStandard
        | CameraProfile::CanonPortrait
        | CameraProfile::CanonLandscape
        | CameraProfile::CanonNeutral
        | CameraProfile::CanonFaithful
        | CameraProfile::CanonMonochrome
        | CameraProfile::CanonUserDefined => "Canon",
        CameraProfile::NikonStandard
        | CameraProfile::NikonNeutral
        | CameraProfile::NikonVivid
        | CameraProfile::NikonMonochrome
        | CameraProfile::NikonPortrait
        | CameraProfile::NikonLandscape
        | CameraProfile::NikonFlat
        | CameraProfile::NikonDeepTone => "Nikon",
        CameraProfile::SonyStandard
        | CameraProfile::SonyVivid
        | CameraProfile::SonyNeutral
        | CameraProfile::SonyClear
        | CameraProfile::SonyDeep
        | CameraProfile::SonyLight
        | CameraProfile::SonyPortrait
        | CameraProfile::SonyLandscape
        | CameraProfile::SonyNightScene
        | CameraProfile::SonyAutumnLeaves
        | CameraProfile::SonyBlackWhite
        | CameraProfile::SonyMonochrome
        | CameraProfile::SonySepia => "Sony",
        CameraProfile::FujifilmProvia
        | CameraProfile::FujifilmVelvia
        | CameraProfile::FujifilmAstia
        | CameraProfile::FujifilmClassicChrome
        | CameraProfile::FujifilmProNegHi
        | CameraProfile::FujifilmProNegStd
        | CameraProfile::FujifilmClassicNeg
        | CameraProfile::FujifilmEterna
        | CameraProfile::FujifilmEternaBleachBypass
        | CameraProfile::FujifilmAcros
        | CameraProfile::FujifilmAcrosYe
        | CameraProfile::FujifilmAcrosR
        | CameraProfile::FujifilmAcrosG
        | CameraProfile::FujifilmMonochrome
        | CameraProfile::FujifilmMonochromeYe
        | CameraProfile::FujifilmMonochromeR
        | CameraProfile::FujifilmMonochromeG
        | CameraProfile::FujifilmSepia
        | CameraProfile::FujifilmNostalgicNeg
        | CameraProfile::FujifilmRealaAce => "Fujifilm",
        CameraProfile::LeicaStandard
        | CameraProfile::LeicaVivid
        | CameraProfile::LeicaNatural
        | CameraProfile::LeicaMonochrome
        | CameraProfile::LeicaMonochromeHC => "Leica",
        CameraProfile::PanasonicStandard
        | CameraProfile::PanasonicVivid
        | CameraProfile::PanasonicNatural
        | CameraProfile::PanasonicMonochrome
        | CameraProfile::PanasonicLMonochrome
        | CameraProfile::PanasonicLMonochromeD
        | CameraProfile::PanasonicCinelikeD
        | CameraProfile::PanasonicCinelikeV => "Panasonic",
        CameraProfile::OlympusStandard
        | CameraProfile::OlympusVivid
        | CameraProfile::OlympusNatural
        | CameraProfile::OlympusPortrait
        | CameraProfile::OlympusMonotone
        | CameraProfile::OlympusColorCreator
        | CameraProfile::OlympusEPortrait
        | CameraProfile::OlympusMovie => "Olympus",
        CameraProfile::Custom(value) => {
            let lower = value.to_lowercase();
            if lower.contains("fuji")
                || lower.contains("provia")
                || lower.contains("velvia")
                || lower.contains("acros")
                || lower.contains("classic chrome")
                || lower.contains("classic neg")
                || lower.contains("nostalgic neg")
                || lower.contains("reala")
            {
                "Fujifilm"
            } else if lower.contains("adobe") {
                "Adobe"
            } else if lower.contains("canon") {
                "Canon"
            } else if lower.contains("nikon") {
                "Nikon"
            } else if lower.contains("sony") {
                "Sony"
            } else if lower.contains("leica") {
                "Leica"
            } else if lower.contains("panasonic") || lower.contains("lumix") {
                "Panasonic"
            } else if lower.contains("olympus") || lower.contains("om system") {
                "Olympus"
            } else {
                "Unknown"
            }
        }
        // RedLnx-native signature — sovereign brand, not a maker.
        CameraProfile::ColorlessLnx => "RedLnx",
        CameraProfile::Embedded => "Unknown",
    }
}

/// Brand-compatibility guard for applying a decided camera profile to a photo:
/// never put a brand-specific profile (e.g. Fujifilm Classic Chrome) on a body
/// of another brand. `true` only when the profile is confirmed safe for
/// `camera_make`, `false` on any doubt (conditional-policy contract):
///
/// * brand-agnostic profiles (the generic set and "Unknown") → always ok;
/// * otherwise the make must be present and contain the profile's brand token.
pub fn brand_compatible(profile: &CameraProfile, camera_make: Option<&str>) -> bool {
    let brand = profile_brand(profile);
    if brand == "Adobe" || brand == "Unknown" {
        return true;
    }
    match camera_make {
        Some(make) => make.to_lowercase().contains(&brand.to_lowercase()),
        None => false,
    }
}

/// Normalize a camera make string to a canonical brand label.
pub fn normalize_camera_make_to_brand(camera_make: &str) -> Option<&'static str> {
    let make = camera_make.trim().to_lowercase();
    if make.is_empty() {
        return None;
    }

    if make.contains("fujifilm") || make == "fuji" || make.contains("fuji") {
        return Some("Fujifilm");
    }
    if make.contains("sony") {
        return Some("Sony");
    }
    if make.contains("canon") {
        return Some("Canon");
    }
    if make.contains("nikon") {
        return Some("Nikon");
    }
    if make.contains("leica") {
        return Some("Leica");
    }
    if make.contains("panasonic") || make.contains("lumix") {
        return Some("Panasonic");
    }
    if make.contains("olympus") || make.contains("om system") || make.contains("om digital") {
        return Some("Olympus");
    }
    if make.contains("adobe") {
        return Some("Adobe");
    }

    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenericProfileFamily {
    Standard,
    Portrait,
    Landscape,
    Neutral,
    Vivid,
    Monochrome,
}

fn generic_profile_family(profile: &CameraProfile) -> Option<GenericProfileFamily> {
    match profile {
        CameraProfile::CanonStandard
        | CameraProfile::NikonStandard
        | CameraProfile::SonyStandard
        | CameraProfile::FujifilmProvia
        | CameraProfile::LeicaStandard
        | CameraProfile::PanasonicStandard
        | CameraProfile::OlympusStandard => Some(GenericProfileFamily::Standard),
        CameraProfile::CanonPortrait
        | CameraProfile::NikonPortrait
        | CameraProfile::SonyPortrait
        | CameraProfile::OlympusPortrait => Some(GenericProfileFamily::Portrait),
        CameraProfile::CanonLandscape
        | CameraProfile::NikonLandscape
        | CameraProfile::SonyLandscape => Some(GenericProfileFamily::Landscape),
        CameraProfile::CanonNeutral | CameraProfile::NikonNeutral | CameraProfile::SonyNeutral => {
            Some(GenericProfileFamily::Neutral)
        }
        CameraProfile::NikonVivid
        | CameraProfile::SonyVivid
        | CameraProfile::LeicaVivid
        | CameraProfile::PanasonicVivid
        | CameraProfile::OlympusVivid => Some(GenericProfileFamily::Vivid),
        CameraProfile::CanonMonochrome
        | CameraProfile::NikonMonochrome
        | CameraProfile::SonyMonochrome
        | CameraProfile::SonyBlackWhite
        | CameraProfile::FujifilmMonochrome
        | CameraProfile::LeicaMonochrome
        | CameraProfile::PanasonicMonochrome
        | CameraProfile::OlympusMonotone => Some(GenericProfileFamily::Monochrome),
        _ => None,
    }
}

fn generic_profile_label(family: GenericProfileFamily) -> &'static str {
    match family {
        GenericProfileFamily::Standard => "Camera Standard",
        GenericProfileFamily::Portrait => "Camera Portrait",
        GenericProfileFamily::Landscape => "Camera Landscape",
        GenericProfileFamily::Neutral => "Camera Neutral",
        GenericProfileFamily::Vivid => "Camera Vivid",
        GenericProfileFamily::Monochrome => "Camera Monochrome",
    }
}

fn profile_for_brand_family(brand: &str, family: GenericProfileFamily) -> Option<CameraProfile> {
    match (brand, family) {
        ("Canon", GenericProfileFamily::Standard) => Some(CameraProfile::CanonStandard),
        ("Canon", GenericProfileFamily::Portrait) => Some(CameraProfile::CanonPortrait),
        ("Canon", GenericProfileFamily::Landscape) => Some(CameraProfile::CanonLandscape),
        ("Canon", GenericProfileFamily::Neutral) => Some(CameraProfile::CanonNeutral),
        ("Canon", GenericProfileFamily::Monochrome) => Some(CameraProfile::CanonMonochrome),
        ("Nikon", GenericProfileFamily::Standard) => Some(CameraProfile::NikonStandard),
        ("Nikon", GenericProfileFamily::Portrait) => Some(CameraProfile::NikonPortrait),
        ("Nikon", GenericProfileFamily::Landscape) => Some(CameraProfile::NikonLandscape),
        ("Nikon", GenericProfileFamily::Neutral) => Some(CameraProfile::NikonNeutral),
        ("Nikon", GenericProfileFamily::Vivid) => Some(CameraProfile::NikonVivid),
        ("Nikon", GenericProfileFamily::Monochrome) => Some(CameraProfile::NikonMonochrome),
        ("Sony", GenericProfileFamily::Standard) => Some(CameraProfile::SonyStandard),
        ("Sony", GenericProfileFamily::Portrait) => Some(CameraProfile::SonyPortrait),
        ("Sony", GenericProfileFamily::Landscape) => Some(CameraProfile::SonyLandscape),
        ("Sony", GenericProfileFamily::Neutral) => Some(CameraProfile::SonyNeutral),
        ("Sony", GenericProfileFamily::Vivid) => Some(CameraProfile::SonyVivid),
        ("Sony", GenericProfileFamily::Monochrome) => Some(CameraProfile::SonyMonochrome),
        // No Fujifilm Standard: a Fuji profile is a film simulation and binds its
        // look, so the RedLnx Standard a sidecar carries as "Camera Standard"
        // must not come back as PROVIA on a Fuji body.
        ("Fujifilm", GenericProfileFamily::Monochrome) => Some(CameraProfile::FujifilmMonochrome),
        ("Leica", GenericProfileFamily::Standard) => Some(CameraProfile::LeicaStandard),
        ("Leica", GenericProfileFamily::Vivid) => Some(CameraProfile::LeicaVivid),
        ("Leica", GenericProfileFamily::Monochrome) => Some(CameraProfile::LeicaMonochrome),
        ("Panasonic", GenericProfileFamily::Standard) => Some(CameraProfile::PanasonicStandard),
        ("Panasonic", GenericProfileFamily::Vivid) => Some(CameraProfile::PanasonicVivid),
        ("Panasonic", GenericProfileFamily::Monochrome) => Some(CameraProfile::PanasonicMonochrome),
        ("Olympus", GenericProfileFamily::Standard) => Some(CameraProfile::OlympusStandard),
        ("Olympus", GenericProfileFamily::Portrait) => Some(CameraProfile::OlympusPortrait),
        ("Olympus", GenericProfileFamily::Vivid) => Some(CameraProfile::OlympusVivid),
        ("Olympus", GenericProfileFamily::Monochrome) => Some(CameraProfile::OlympusMonotone),
        _ => None,
    }
}

/// Resolve generic profile families like `Camera Standard` by camera make, so
/// mixed-brand training sets do not collapse onto one brand.
pub fn normalize_camera_profile_with_make(
    profile: &CameraProfile,
    camera_make: Option<&str>,
) -> CameraProfile {
    let Some(family) = generic_profile_family(profile) else {
        return profile.clone();
    };
    let Some(camera_make) = camera_make else {
        return profile.clone();
    };

    let Some(brand) = normalize_camera_make_to_brand(camera_make) else {
        return CameraProfile::Custom(generic_profile_label(family).to_string());
    };

    profile_for_brand_family(brand, family).unwrap_or_else(|| profile.clone())
}
