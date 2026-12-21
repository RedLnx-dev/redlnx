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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Shared WGSL colour primitives for pointwise resident operators. CPU code
// resolves operator parameters; this module only composes common shader math.

use super::super::plumbing;

pub(super) fn module(
    device: &wgpu::Device,
    label: &str,
    kernel: &'static str,
) -> wgpu::ShaderModule {
    let source = [include_str!("../shaders/colour_common.wgsl"), "\n", kernel].concat();
    plumbing::module(device, label, &source)
}

pub(super) fn colour_module(
    device: &wgpu::Device,
    label: &str,
    kernel: &'static str,
) -> wgpu::ShaderModule {
    use crate::operators::colour::{color_grading, colorist, skin_tone};
    let [hue_c, hue_full, hue_zero] = colorist::SKIN_HUE;
    let [band_lo0, band_lo1, band_hi1, band_hi0] = colorist::SKIN_SATURATION_BAND;
    let [ceil_lo, ceil_hi] = colorist::SKIN_LIGHTNESS_CEILING;
    let skin_policy = format!(
        "const SKIN_AXIS: vec2<f32> = vec2<f32>({:.9}, {:.9});\n\
         const SKIN_ACCEPT_COS: f32 = {:.9};\n\
         const SKIN_CHROMA_FLOOR: f32 = {:.9};\n\
         const COLOR_GRADING_KNOTS: u32 = {}u;\n\
         const COLOR_GRADING_KNOT_STEP: f32 = {:.9};\n\
         const COLORIST_SKIN_HUE: vec3<f32> = vec3<f32>({:.9}, {:.9}, {:.9});\n\
         const COLORIST_SKIN_BAND: vec4<f32> = vec4<f32>({:.9}, {:.9}, {:.9}, {:.9});\n\
         const COLORIST_SKIN_CEILING: vec2<f32> = vec2<f32>({:.9}, {:.9});\n",
        skin_tone::SKIN_AXIS_A,
        skin_tone::SKIN_AXIS_B,
        skin_tone::SKIN_ACCEPT_COS,
        skin_tone::CHROMA_FLOOR,
        color_grading::KNOTS,
        color_grading::KNOT_STEP,
        hue_c,
        hue_full,
        hue_zero,
        band_lo0,
        band_lo1,
        band_hi1,
        band_hi0,
        ceil_lo,
        ceil_hi,
    );
    let source = [
        skin_policy.as_str(),
        include_str!("../shaders/colour_common.wgsl"),
        "\n",
        include_str!("../shaders/colour_ops.wgsl"),
        "\n",
        include_str!("../shaders/colorist.wgsl"),
        "\n",
        kernel,
    ]
    .concat();
    plumbing::module(device, label, &source)
}
