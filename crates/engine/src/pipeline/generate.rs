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

//! Adjustment generation helpers: clamping and genre targets.

use redlnx_common::DevelopSettings;

pub(crate) fn clamp_range(value: i32, min: i32, max: i32) -> i32 {
    value.clamp(min, max)
}

pub(crate) fn clamp_exposure(value: f32) -> f32 {
    value.clamp(-5.0, 5.0)
}

pub(crate) fn blend_i32_value(a: i32, b: i32, weight: f32) -> i32 {
    ((a as f32) * (1.0 - weight) + (b as f32) * weight).round() as i32
}

pub(crate) fn genre_target_brightness(genre: redlnx_common::PhotoGenre) -> f32 {
    use redlnx_common::PhotoGenre;
    match genre {
        PhotoGenre::Concert => 0.46,
        PhotoGenre::Wedding => 0.58,
        PhotoGenre::Portrait => 0.56,
        PhotoGenre::Landscape => 0.52,
        PhotoGenre::Architecture => 0.5,
        PhotoGenre::Street => 0.49,
        PhotoGenre::Event => 0.51,
        PhotoGenre::Sports => 0.5,
        PhotoGenre::Wildlife => 0.5,
        PhotoGenre::Macro => 0.53,
        PhotoGenre::StillLife => 0.54,
        PhotoGenre::Astrophotography => 0.38,
        PhotoGenre::Food => 0.57,
        PhotoGenre::General => 0.5,
    }
}

pub(crate) fn clamp_adjustments(adjustments: &mut DevelopSettings) {
    adjustments.exposure = clamp_exposure(adjustments.exposure);
    adjustments.contrast = clamp_range(adjustments.contrast, -100, 100);
    adjustments.highlights = clamp_range(adjustments.highlights, -100, 100);
    adjustments.shadows = clamp_range(adjustments.shadows, -100, 100);
    adjustments.whites = clamp_range(adjustments.whites, -100, 100);
    adjustments.blacks = clamp_range(adjustments.blacks, -100, 100);
    adjustments.texture = clamp_range(adjustments.texture, -100, 100);
    // Clarity is positive-only: a negative `crs:Clarity` is translated to
    // Bloom + Soften at import.
    adjustments.clarity = clamp_range(adjustments.clarity, 0, 100);
    adjustments.dehaze = clamp_range(adjustments.dehaze, -100, 100);
    adjustments.vibrance = clamp_range(adjustments.vibrance, -100, 100);
    adjustments.saturation = clamp_range(adjustments.saturation, -100, 100);
    adjustments.tint = clamp_range(adjustments.tint, -150, 150);
    if adjustments.temperature > 0 {
        adjustments.temperature = clamp_range(adjustments.temperature, 2000, 50000);
    }
    adjustments.sharpening.amount = clamp_range(adjustments.sharpening.amount, 0, 150);
    adjustments.sharpening.radius = adjustments.sharpening.radius.clamp(0.5, 3.0);
    adjustments.sharpening.detail = clamp_range(adjustments.sharpening.detail, 0, 100);
    adjustments.sharpening.masking = clamp_range(adjustments.sharpening.masking, 0, 100);
    adjustments.noise_reduction.luminance =
        clamp_range(adjustments.noise_reduction.luminance, 0, 100);
    adjustments.noise_reduction.luminance_detail =
        clamp_range(adjustments.noise_reduction.luminance_detail, 0, 100);
    adjustments.noise_reduction.luminance_contrast =
        clamp_range(adjustments.noise_reduction.luminance_contrast, 0, 100);
    adjustments.noise_reduction.smoothness =
        clamp_range(adjustments.noise_reduction.smoothness, 0, 100);
    adjustments.color_noise_reduction.amount =
        clamp_range(adjustments.color_noise_reduction.amount, 0, 100);
    adjustments.color_noise_reduction.detail =
        clamp_range(adjustments.color_noise_reduction.detail, 0, 100);
    adjustments.color_noise_reduction.smoothness =
        clamp_range(adjustments.color_noise_reduction.smoothness, 0, 100);
}
