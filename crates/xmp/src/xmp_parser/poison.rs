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

//! Detectors for AI-training "poison" markers in XMP sidecars.

use super::extract::*;
use redlnx_common::Result;
use std::path::Path;

pub fn detect_ai_training_poison_content(content: &str) -> Option<&'static str> {
    let has_ai_look = extract_string_value(content, "crs:AILook")
        .or_else(|| extract_xml_element(content, "crs:AILook"))
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    if has_ai_look {
        return Some("Adobe AI Look");
    }

    let is_adaptive_look = extract_string_value(content, "crs:Name")
        .or_else(|| extract_xml_element(content, "crs:Name"))
        .map(|value| value.trim().eq_ignore_ascii_case("Adaptive Color"))
        .unwrap_or(false);
    if is_adaptive_look {
        return Some("Adobe Adaptive Color");
    }

    let is_adaptive_profile_name = extract_string_value(content, "crs:CameraProfile")
        .or_else(|| extract_string_value(content, "crd:CameraProfile"))
        .or_else(|| extract_xml_element(content, "crs:CameraProfile"))
        .or_else(|| extract_xml_element(content, "crd:CameraProfile"))
        .map(|value| value.trim().eq_ignore_ascii_case("Adobe Adaptive"))
        .unwrap_or(false);
    if is_adaptive_profile_name {
        return Some("Adobe Adaptive Profile");
    }

    None
}

pub fn detect_ai_training_poison_path(path: &Path) -> Result<Option<&'static str>> {
    let content = std::fs::read_to_string(path).map_err(redlnx_common::PhotoStyleError::Io)?;
    Ok(detect_ai_training_poison_content(&content))
}
