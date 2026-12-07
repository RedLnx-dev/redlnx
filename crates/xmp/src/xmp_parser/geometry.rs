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

//! Geometry parsing: crop, upright, transform and lens corrections.

use super::doc::*;
use redlnx_common::{AspectRatio, CropSettings, DevelopSettings, UprightMode};

/// Parse crop settings from XMP. `crs:HasCrop` decides whether the rect is
/// live: a removed crop can leave a stale rect behind, and a
/// live crop switches the straighten autofit off (black wedges). A document
/// without the flag falls back to inferring the crop from the rect.
pub(crate) fn parse_crop_settings(content: &XmpDoc<'_>) -> CropSettings {
    let rect_present = extract_float_value(content, "crs:CropLeft").is_some()
        || extract_float_value(content, "crs:CropTop").is_some();
    let has_crop = rect_present && extract_bool_value(content, "crs:HasCrop").unwrap_or(true);

    if !has_crop {
        return CropSettings::default();
    }

    let left = extract_float_value(content, "crs:CropLeft").unwrap_or(0.0);
    let top = extract_float_value(content, "crs:CropTop").unwrap_or(0.0);
    let right = extract_float_value(content, "crs:CropRight").unwrap_or(1.0);
    let bottom = extract_float_value(content, "crs:CropBottom").unwrap_or(1.0);

    CropSettings {
        enabled: true,
        aspect_ratio: AspectRatio::Custom,
        custom_ratio_width: right - left,
        custom_ratio_height: bottom - top,
        // A positive `crs:CropAngle` turns the image clockwise; `crop.angle`
        // turns it counter-clockwise. Measured on reference previews of
        // straightened photos.
        angle: -extract_float_value(content, "crs:CropAngle").unwrap_or(0.0),
        left,
        top,
        right,
        bottom,
        // `crs:CropConstrainToWarp` is not read: it is 0 on nearly every
        // foreign develop. An off set in RedLnx comes back from
        // `redlnx:CropConstrainToImage`.
        constrain_to_image: true,
        show_overlay: true,
        grid_lines: 3,
    }
}

/// Parse upright/straightening mode from XMP.
pub(crate) fn parse_upright_mode(content: &XmpDoc<'_>) -> UprightMode {
    if let Some(mode_str) = extract_string_value(content, "crs:UprightMode") {
        match mode_str.as_str() {
            "Auto" => UprightMode::Auto,
            "Level" => UprightMode::Level,
            "Vertical" => UprightMode::Vertical,
            "Full" => UprightMode::Full,
            "Guided" => UprightMode::Guided,
            "Manual" => UprightMode::Manual,
            _ => UprightMode::Off,
        }
    } else if let Some(val) = extract_int_value(content, "crs:UprightMode") {
        match val {
            1 => UprightMode::Auto,
            2 => UprightMode::Level,
            3 => UprightMode::Vertical,
            4 => UprightMode::Full,
            5 => UprightMode::Guided,
            6 => UprightMode::Manual,
            _ => UprightMode::Off,
        }
    } else if let Some(val) = extract_int_value(content, "crs:PerspectiveUpright") {
        match val {
            1 => UprightMode::Auto,
            2 => UprightMode::Level,
            3 => UprightMode::Vertical,
            4 => UprightMode::Full,
            5 => UprightMode::Guided,
            6 => UprightMode::Manual,
            _ => UprightMode::Off,
        }
    } else {
        UprightMode::Off
    }
}

pub(crate) fn apply_lens_corrections(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(enabled) = extract_bool_value(content, "crs:LensProfileEnable") {
        adjustments.lens_corrections.enable_profile_corrections = enabled;
    }
    adjustments.lens_corrections.auto_scale =
        extract_bool_value(content, "redlnxLens:AutoScale").unwrap_or(true);
    adjustments.lens_corrections.defringe.automatic =
        extract_bool_value(content, "redlnxLens:AutoDefringe").unwrap_or(false);
    // Free lens-profile override: the RedLnx custom tag, unescaped back to the
    // exact record key. Absent = auto-match (`None`). `redlnx:` is the older
    // spelling of the `redlnxLens:` prefix, still read.
    adjustments.lens_corrections.profile_override =
        extract_string_value(content, "redlnxLens:LensProfileOverride")
            .or_else(|| extract_string_value(content, "redlnx:LensProfileOverride"))
            .map(|v| unescape_xml_attr(&v));
    if let Some(remove_ca) = extract_bool_value(content, "crs:AutoLateralCA") {
        adjustments
            .lens_corrections
            .chromatic_aberration
            .remove_chromatic_aberration = remove_ca;
    }

    if let Some(v) = extract_float_value(content, "crs:LensProfileDistortionScale")
        .or_else(|| extract_float_value(content, "crs:LensProfileDistortionAmount"))
    {
        adjustments.lens_corrections.distortion_amount = v;
    }
    if let Some(v) = extract_float_value(content, "crs:LensProfileVignettingScale")
        .or_else(|| extract_float_value(content, "crs:LensProfileVignettingAmount"))
    {
        adjustments.lens_corrections.vignetting_amount = v;
    }
    if let Some(v) = extract_float_value(content, "crs:LensProfileChromaticAberrationScale") {
        adjustments.lens_corrections.profile_ca_scale = v;
    }
    if let Some(v) = extract_float_value(content, "crs:LensManualVignettingAmount")
        .or_else(|| extract_float_value(content, "crs:VignetteAmount"))
    {
        adjustments.lens_corrections.manual.vignette_amount = v;
    }
    if let Some(v) = extract_float_value(content, "crs:VignetteMidpoint") {
        adjustments.lens_corrections.manual.vignette_midpoint = v;
    }

    if let Some(v) = extract_float_value(content, "crs:LensManualDistortionAmount") {
        adjustments.lens_corrections.manual.distortion = v;
    }
    if let Some(v) = extract_float_value(content, "crs:LensManualDistortionMidpoint") {
        adjustments.lens_corrections.manual.distortion_midpoint = v;
    }

    if let Some(v) = extract_float_value(content, "crs:DefringePurpleAmount") {
        adjustments.lens_corrections.defringe.purple_amount =
            (v * redlnx_common::CRS_DEFRINGE_SCALE).min(100.0);
        adjustments.lens_corrections.defringe.enable_purple = v > 0.0;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringePurpleHueLo") {
        adjustments.lens_corrections.defringe.purple_hue_low = v;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringePurpleHueHi") {
        adjustments.lens_corrections.defringe.purple_hue_high = v;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringeGreenAmount") {
        adjustments.lens_corrections.defringe.green_amount =
            (v * redlnx_common::CRS_DEFRINGE_SCALE).min(100.0);
        adjustments.lens_corrections.defringe.enable_green = v > 0.0;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringeGreenHueLo") {
        adjustments.lens_corrections.defringe.green_hue_low = v;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringeGreenHueHi") {
        adjustments.lens_corrections.defringe.green_hue_high = v;
    }

    if let Some(v) = extract_float_value(content, "crs:DefringeRadius") {
        adjustments
            .lens_corrections
            .chromatic_aberration
            .defringe_radius = v;
    }
    if let Some(v) = extract_float_value(content, "crs:DefringeThreshold") {
        adjustments
            .lens_corrections
            .chromatic_aberration
            .fringe_threshold = v;
    }
}

pub(crate) fn apply_transform_adjustments(content: &XmpDoc<'_>, adjustments: &mut DevelopSettings) {
    if let Some(v) = extract_float_value(content, "crs:PerspectiveVertical") {
        adjustments.transform.perspective.vertical = v;
        adjustments.lens_corrections.manual.vertical_perspective = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PerspectiveHorizontal") {
        adjustments.transform.perspective.horizontal = v;
        adjustments.lens_corrections.manual.horizontal_perspective = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PerspectiveRotate") {
        adjustments.transform.perspective.rotate = v;
        adjustments.lens_corrections.manual.rotation = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PerspectiveScale") {
        adjustments.transform.perspective.scale = v;
        adjustments.lens_corrections.manual.scale = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PerspectiveAspect") {
        adjustments.transform.perspective.aspect = v;
        adjustments.lens_corrections.manual.aspect_ratio = v;
    }
    // Transform offsets only: the manual lens centre is a -1..1 distortion
    // origin `crs:` has no field for, and this -100..100 value would put it
    // on the frame edge.
    if let Some(v) = extract_float_value(content, "crs:PerspectiveX") {
        adjustments.transform.perspective.offset_x = v;
    }
    if let Some(v) = extract_float_value(content, "crs:PerspectiveY") {
        adjustments.transform.perspective.offset_y = v;
    }

    if let Some(v) = extract_float_value(content, "crs:StraightenAngle")
        .or_else(|| extract_float_value(content, "crs:Rotate"))
    {
        adjustments.transform.rotation = v;
    }

    if let Some(v) = extract_bool_value(content, "crs:FlipHorizontal") {
        adjustments.transform.flip_horizontal = v;
    }
    if let Some(v) = extract_bool_value(content, "crs:FlipVertical") {
        adjustments.transform.flip_vertical = v;
    }
}
