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
// Single-dispatch storage wrapper for the canonical MiddleTail colour order.

struct ColourStackParams {
    dims: vec4<u32>,
    enabled: vec4<u32>,
    vibrance_saturation: VibranceSaturationParams,
    calibration: CalibrationParams,
    colorist: ColoristParams,
    color_grading: ColorGradingParams,
    film_simulation: FilmSimulationParams,
};

@group(0) @binding(0) var<uniform> P: ColourStackParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn colour_stack(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let index = gid.y * P.dims.x + gid.x;
    var pixel = pixels[index];
    if ((P.enabled.x & 1u) != 0u) {
        pixel = apply_vibrance_saturation(pixel, P.vibrance_saturation);
    }
    if ((P.enabled.x & 4u) != 0u) {
        pixel = apply_calibration(pixel, P.calibration);
    }
    if ((P.enabled.x & 32u) != 0u) {
        pixel = apply_colorist(pixel, P.colorist);
    }
    if ((P.enabled.x & 8u) != 0u) {
        let lab = linear_rgb_to_oklab(pixel.rgb) * P.color_grading.exposure.x;
        let knot = color_grading_knot(lab.x);
        let k = u32(knot.x);
        pixel = apply_color_grading_weights(
            pixel,
            lab,
            P.color_grading.pushes,
            mix(P.color_grading.chroma[k], P.color_grading.chroma[k + 1u], knot.y),
            mix(P.color_grading.luma_add[k], P.color_grading.luma_add[k + 1u], knot.y),
            mix(P.color_grading.luma_scale[k], P.color_grading.luma_scale[k + 1u], knot.y),
            P.color_grading.exposure.y,
            P.color_grading.exposure.z,
        );
    }
    if ((P.enabled.x & 16u) != 0u) {
        pixel = apply_film_simulation(pixel, P.film_simulation);
    }
    pixels[index] = pixel;
}
