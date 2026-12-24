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

//! Camera parsing: profile, film simulation, film controls and EXIF shooting metadata.

use super::doc::*;
use redlnx_common::{
    CameraProfile, DevelopSettings, FilmSimulation,
    profile_bridge::normalize_camera_profile_with_make,
};

/// Parse camera profile from XMP.
pub(crate) fn parse_camera_profile(content: &XmpDoc<'_>) -> CameraProfile {
    let camera_make = extract_string_value(content, "tiff:Make")
        .or_else(|| extract_xml_element(content, "tiff:Make"));

    if let Some(profile_str) = extract_string_value(content, "crs:CameraProfile")
        .or_else(|| extract_string_value(content, "crd:CameraProfile"))
        .map(|value| unescape_xml_attr(&value))
    {
        let profile_lower = profile_str.to_lowercase();

        // Resolve exact wire names before legacy aliases. In particular a
        // filtered ACROS name must not collapse into the unfiltered family,
        // and a Panasonic/Leica monochrome must retain its maker identity.
        let brand = camera_make
            .as_deref()
            .and_then(redlnx_common::normalize_camera_make_to_brand);
        let mut brands = vec!["Adobe"];
        if let Some(brand) = brand {
            brands.push(brand);
        }
        brands.extend([
            "Canon",
            "Nikon",
            "Sony",
            "Fujifilm",
            "Leica",
            "Panasonic",
            "Olympus",
        ]);
        for brand in brands {
            for candidate in redlnx_common::profile_bridge::profiles_for_brand(brand) {
                if crate::encode_camera_profile(&candidate).eq_ignore_ascii_case(&profile_str) {
                    return normalize_camera_profile_with_make(&candidate, camera_make.as_deref());
                }
            }
        }

        let parsed = match profile_str.as_str() {
            // Generic profiles
            "Adobe Standard" => CameraProfile::AdobeStandard,
            "Embedded" => CameraProfile::Embedded,
            "Camera User Defined" => CameraProfile::CanonUserDefined,
            "Adobe Portrait" => CameraProfile::AdobePortrait,
            "Adobe Landscape" => CameraProfile::AdobeLandscape,
            "Adobe Neutral" => CameraProfile::AdobeNeutral,
            "Adobe Vivid" => CameraProfile::AdobeVivid,

            // Canon profiles
            "Camera Standard" => CameraProfile::CanonStandard,
            "Camera Portrait" => CameraProfile::CanonPortrait,
            "Camera Landscape" => CameraProfile::CanonLandscape,
            "Camera Neutral" => CameraProfile::CanonNeutral,
            "Camera Faithful" => CameraProfile::CanonFaithful,
            "Camera Monochrome" => CameraProfile::CanonMonochrome,

            // RedLnx-native B&W signature (exact match). A maker's "Camera
            // Monochrome" above stays a maker variant.
            "ColorlessLnx" => CameraProfile::ColorlessLnx,

            // Fujifilm-specific names.
            // Keep these checks before generic Nikon keywords so entries like
            // "Camera PROVIA/Standard" don't collapse to Nikon Standard.
            _ if profile_lower.contains("classic chrome") => CameraProfile::FujifilmClassicChrome,
            _ if profile_lower.contains("classic neg") => CameraProfile::FujifilmClassicNeg,
            _ if profile_lower.contains("pro neg hi") => CameraProfile::FujifilmProNegHi,
            _ if profile_lower.contains("pro neg std") => CameraProfile::FujifilmProNegStd,
            _ if profile_lower.contains("eterna bleach") => {
                CameraProfile::FujifilmEternaBleachBypass
            }
            _ if profile_lower.contains("eterna") => CameraProfile::FujifilmEterna,
            _ if profile_lower.contains("nostalgic neg") => CameraProfile::FujifilmNostalgicNeg,
            _ if profile_lower.contains("reala ace") => CameraProfile::FujifilmRealaAce,
            _ if profile_lower.contains("provia") => CameraProfile::FujifilmProvia,
            _ if profile_lower.contains("velvia") => CameraProfile::FujifilmVelvia,
            _ if profile_lower.contains("astia") => CameraProfile::FujifilmAstia,
            _ if profile_lower.contains("acros") => CameraProfile::FujifilmAcros,
            _ if profile_lower.contains("fuji")
                && (profile_lower.contains("monochrome") || profile_lower.contains("b&w")) =>
            {
                CameraProfile::FujifilmMonochrome
            }
            _ if profile_lower.contains("sepia") => CameraProfile::FujifilmSepia,

            // Nikon profiles
            _ if profile_lower == "nikon standard" => CameraProfile::NikonStandard,
            _ if profile_lower == "nikon neutral" => CameraProfile::NikonNeutral,
            _ if profile_lower == "nikon vivid" => CameraProfile::NikonVivid,
            _ if profile_lower == "nikon portrait" => CameraProfile::NikonPortrait,
            _ if profile_lower == "nikon landscape" => CameraProfile::NikonLandscape,
            _ if profile_lower == "nikon flat" => CameraProfile::NikonFlat,
            _ if profile_lower == "nikon monochrome" => CameraProfile::NikonMonochrome,

            // Sony profiles
            _ if profile_lower.contains("sony") && profile_lower.contains("standard") => {
                CameraProfile::SonyStandard
            }
            _ if profile_lower.contains("sony") && profile_lower.contains("vivid") => {
                CameraProfile::SonyVivid
            }
            _ if profile_lower.contains("sony") && profile_lower.contains("portrait") => {
                CameraProfile::SonyPortrait
            }
            _ if profile_lower.contains("sony") && profile_lower.contains("landscape") => {
                CameraProfile::SonyLandscape
            }
            _ if profile_lower.contains("sony") && profile_lower.contains("monochrome") => {
                CameraProfile::SonyMonochrome
            }

            // Custom profile
            _ => CameraProfile::Custom(profile_str),
        };

        normalize_camera_profile_with_make(&parsed, camera_make.as_deref())
    } else {
        CameraProfile::AdobeStandard
    }
}

/// Parse Fujifilm film simulation from XMP or EXIF.
pub(crate) fn parse_film_simulation(content: &XmpDoc<'_>) -> Option<FilmSimulation> {
    let film_sim_str = extract_string_value(content, "crs:FilmMode")
        .or_else(|| extract_string_value(content, "fuji:FilmMode"))
        .or_else(|| extract_string_value(content, "FilmSimulation"))
        // lrcat/lrtemplate blobs carry the bare `FilmSimulation` key, mapped
        // to the crs: wire form by the direct-attrs entry point.
        .or_else(|| extract_string_value(content, "crs:FilmSimulation"));

    if let Some(sim_str) = film_sim_str {
        // `PRO Neg. Hi` is written with its dot.
        let sim_lower = sim_str.to_lowercase().replace('.', "");

        Some(match () {
            _ if sim_lower.contains("provia") || sim_lower.contains("standard") => {
                FilmSimulation::Provia
            }
            _ if sim_lower.contains("velvia") || sim_lower.contains("vivid") => {
                FilmSimulation::Velvia
            }
            _ if sim_lower.contains("astia") || sim_lower.contains("soft") => FilmSimulation::Astia,
            _ if sim_lower.contains("classic chrome") => FilmSimulation::ClassicChrome,
            _ if sim_lower.contains("classic neg") => FilmSimulation::ClassicNeg,
            _ if sim_lower.contains("pro neg hi") => FilmSimulation::ProNegHi,
            _ if sim_lower.contains("pro neg std") => FilmSimulation::ProNegStd,
            _ if sim_lower.contains("acros") && sim_lower.contains("ye") => FilmSimulation::AcrosYe,
            _ if sim_lower.contains("acros")
                && (sim_lower.contains("+ r")
                    || sim_lower.contains("-r")
                    || sim_lower.ends_with("acros r")) =>
            {
                FilmSimulation::AcrosR
            }
            _ if sim_lower.contains("acros")
                && (sim_lower.contains("+ g")
                    || sim_lower.contains("-g")
                    || sim_lower.ends_with("acros g")) =>
            {
                FilmSimulation::AcrosG
            }
            _ if sim_lower.contains("acros") => FilmSimulation::Acros,
            _ if sim_lower.contains("eterna") && sim_lower.contains("bleach") => {
                FilmSimulation::EternaBleachBypass
            }
            _ if sim_lower.contains("eterna") => FilmSimulation::Eterna,
            _ if sim_lower.contains("nostalgic neg") => FilmSimulation::NostalgicNeg,
            _ if sim_lower.contains("reala ace") => FilmSimulation::RealaAce,
            _ if sim_lower.contains("sepia") => FilmSimulation::Sepia,
            _ if sim_lower.contains("monochrome") && sim_lower.contains("+ ye") => {
                FilmSimulation::MonochromeYellow
            }
            _ if sim_lower.contains("monochrome") && sim_lower.contains("+ r") => {
                FilmSimulation::MonochromeRed
            }
            _ if sim_lower.contains("monochrome") && sim_lower.contains("+ g") => {
                FilmSimulation::MonochromeGreen
            }
            _ if sim_lower.contains("monochrome") || sim_lower.contains("b&w") => {
                FilmSimulation::Monochrome
            }
            _ => return None,
        })
    } else {
        None
    }
}

pub(crate) fn apply_film_controls(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(v) = extract_int_value(content, "crs:FilmSimulationStrength") {
        adjustments.film_simulation_strength = v;
    }
    if let Some(v) = extract_int_value(content, "crs:HighlightTone") {
        adjustments.highlight_tone = v;
    }
    if let Some(v) = extract_int_value(content, "crs:ShadowTone") {
        adjustments.shadow_tone = v;
    }
    if let Some(v) = extract_int_value(content, "crs:FilmColor") {
        adjustments.film_color = v;
    }
    if let Some(v) = extract_int_value(content, "crs:FilmSharpness") {
        adjustments.film_sharpness = v;
    }
    if let Some(v) = extract_int_value(content, "crs:FilmNoiseReduction") {
        adjustments.film_noise_reduction = v;
    }
    if let Some(v) = extract_int_value(content, "crs:HDREditMode") {
        adjustments.hdr.enabled = v > 0;
    }
    if let Some(v) = extract_bool_value(content, "crs:ConvertToGrayscale") {
        adjustments.convert_to_grayscale = v;
    }
}

pub(crate) fn parse_iso_value(content: &XmpDoc<'_>) -> Option<u32> {
    extract_int_value(content, "exif:PhotographicSensitivity")
        .map(|value| value.max(0) as u32)
        .or_else(|| {
            extract_xml_sequence_first_value(content, "exif:ISOSpeedRatings")
                .and_then(|raw| raw.parse::<u32>().ok())
        })
}

/// Apply camera profile plus EXIF shooting metadata (make/model/iso/focal/aperture/exposure).
pub(crate) fn apply_camera_metadata(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    adjustments.camera_profile = parse_camera_profile(content);
    adjustments.camera_profile_source = extract_string_value(content, "crs:CameraProfile")
        .or_else(|| extract_string_value(content, "crd:CameraProfile"))
        .map(|name| (adjustments.camera_profile.clone(), unescape_xml_attr(&name)));

    // Try as attributes first, then as XML elements
    adjustments.camera_make = extract_string_value(content, "tiff:Make")
        .or_else(|| extract_xml_element(content, "tiff:Make"));
    adjustments.camera_model = extract_string_value(content, "tiff:Model")
        .or_else(|| extract_xml_element(content, "tiff:Model"));
    adjustments.iso = parse_iso_value(content);
    adjustments.focal_length = parse_rational_or_float_value(content, "exif:FocalLength")
        .or_else(|| parse_rational_or_float_element(content, "exif:FocalLength"));
    adjustments.aperture = parse_rational_or_float_value(content, "exif:FNumber")
        .or_else(|| parse_rational_or_float_element(content, "exif:FNumber"));
    adjustments.exposure_time = parse_rational_or_float_value(content, "exif:ExposureTime")
        .or_else(|| parse_rational_or_float_element(content, "exif:ExposureTime"));
}
