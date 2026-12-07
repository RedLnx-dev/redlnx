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

//! Adjustment merging: a style's set values over the photo's own develop.

use redlnx_common::{DevelopSettings, camera_profile_for_film_simulation};

pub(crate) fn merge_adjustments(
    base: &DevelopSettings,
    style: &DevelopSettings,
) -> DevelopSettings {
    let mut merged = base.clone();

    // Override only fields explicitly set by style (non-zero/non-empty values).
    if style.exposure != 0.0 {
        merged.exposure = style.exposure;
    }
    if style.contrast != 0 {
        merged.contrast = style.contrast;
    }
    if style.highlights != 0 {
        merged.highlights = style.highlights;
    }
    if style.shadows != 0 {
        merged.shadows = style.shadows;
    }
    if style.whites != 0 {
        merged.whites = style.whites;
    }
    if style.blacks != 0 {
        merged.blacks = style.blacks;
    }
    if style.texture != 0 {
        merged.texture = style.texture;
    }
    if style.clarity != 0 {
        merged.clarity = style.clarity;
    }
    if style.dehaze != 0 {
        merged.dehaze = style.dehaze;
    }
    if style.vibrance != 0 {
        merged.vibrance = style.vibrance;
    }
    if style.saturation != 0 {
        merged.saturation = style.saturation;
    }
    if style.temperature > 0 {
        merged.temperature = style.temperature;
    }
    if style.tint != 0 {
        merged.tint = style.tint;
    }
    if !style.tone_curve.is_empty() {
        merged.tone_curve = style.tone_curve.clone();
    }
    if style.tone_curve_settings != redlnx_common::ToneCurveSettings::default() {
        merged.tone_curve_settings = style.tone_curve_settings.clone();
    }
    if style.hsl != redlnx_common::HSLAdjustments::default() {
        merged.hsl = style.hsl.clone();
    }
    if style.point_colors.is_some() {
        merged.point_colors = style.point_colors.clone();
    }
    if !style.native_point_colors.is_empty() {
        merged.native_point_colors = style.native_point_colors.clone();
    }
    if style.lens_blur.is_some() {
        merged.lens_blur = style.lens_blur.clone();
    }
    if style.shadows_tint != redlnx_common::ColorGrading::default() {
        merged.shadows_tint = style.shadows_tint.clone();
    }
    if style.highlights_tint != redlnx_common::ColorGrading::default() {
        merged.highlights_tint = style.highlights_tint.clone();
    }
    if style.midtones_tint != redlnx_common::ColorGrading::default() {
        merged.midtones_tint = style.midtones_tint.clone();
    }
    if style.global_tint != redlnx_common::ColorGrading::default() {
        merged.global_tint = style.global_tint.clone();
    }
    if style.color_grading_blending != 0 {
        merged.color_grading_blending = style.color_grading_blending;
    }
    if style.split_toning_balance != 0 {
        merged.split_toning_balance = style.split_toning_balance;
    }
    if style.convert_to_grayscale {
        merged.convert_to_grayscale = true;
    }
    if style.calibration != redlnx_common::CameraCalibration::default() {
        merged.calibration = style.calibration;
    }
    if style.lens_corrections != redlnx_common::LensCorrections::default() {
        merged.lens_corrections = style.lens_corrections.clone();
    }

    if style.sharpening.amount != 25 {
        merged.sharpening.amount = style.sharpening.amount;
    }
    if (style.sharpening.radius - 1.0).abs() > f32::EPSILON {
        merged.sharpening.radius = style.sharpening.radius;
    }
    if style.sharpening.detail != 25 {
        merged.sharpening.detail = style.sharpening.detail;
    }
    if style.sharpening.masking != 0 {
        merged.sharpening.masking = style.sharpening.masking;
    }
    if style.noise_reduction.luminance != 0 {
        merged.noise_reduction.luminance = style.noise_reduction.luminance;
    }
    if style.color_noise_reduction.amount != 0 {
        merged.color_noise_reduction.amount = style.color_noise_reduction.amount;
    }

    if !matches!(
        style.camera_profile,
        redlnx_common::CameraProfile::AdobeStandard
    ) {
        merged.camera_profile = style.camera_profile.clone();
    }
    if style.film_simulation.is_some() {
        merged.film_simulation = style.film_simulation;
    }
    // Keep source image camera metadata when present.
    // Only backfill from style metadata if the base photo does not provide it.
    if merged.camera_make.is_none() && style.camera_make.is_some() {
        merged.camera_make = style.camera_make.clone();
    }
    if merged.camera_model.is_none() && style.camera_model.is_some() {
        merged.camera_model = style.camera_model.clone();
    }

    if merged
        .camera_make
        .as_deref()
        .and_then(redlnx_common::profile_bridge::normalize_camera_make_to_brand)
        .map(|brand| brand.eq_ignore_ascii_case("Fujifilm"))
        .unwrap_or(false)
        && let Some(sim) = merged.film_simulation
    {
        merged.camera_profile = camera_profile_for_film_simulation(sim);
    }

    merged
}
