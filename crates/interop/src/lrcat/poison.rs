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

//! Detect "AI training poison" markers in a develop-settings blob.
//!
//! Flags AI Look / Adaptive Color / adaptive-profile signals (directly,
//! and through the CRS-attribute wrapper) so poisoned edits can be excluded.

use redlnx_xmp::xmp_parser;

use crate::lrcat::adjustments::wrap_attribute_blob;
use crate::lrcat::blob_parse::extract_setting_value;

pub fn detect_training_poison_reason(settings_blob: &str) -> Option<&'static str> {
    let trimmed = settings_blob.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(reason) = xmp_parser::detect_ai_training_poison_content(trimmed) {
        return Some(reason);
    }

    if trimmed.contains("crs:") {
        let wrapped = wrap_attribute_blob(trimmed);
        if let Some(reason) = xmp_parser::detect_ai_training_poison_content(&wrapped) {
            return Some(reason);
        }
    }

    let has_ai_look = extract_setting_value(trimmed, "AILook")
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false);
    if has_ai_look {
        return Some("Adobe AI Look");
    }

    let is_adaptive_color = extract_setting_value(trimmed, "Name")
        .map(|value| value.trim().eq_ignore_ascii_case("Adaptive Color"))
        .unwrap_or(false);
    if is_adaptive_color {
        return Some("Adobe Adaptive Color");
    }

    let is_adaptive_profile_name = extract_setting_value(trimmed, "CameraProfile")
        .map(|value| value.trim().eq_ignore_ascii_case("Adobe Adaptive"))
        .unwrap_or(false);
    if is_adaptive_profile_name {
        return Some("Adobe Adaptive Profile");
    }

    None
}
