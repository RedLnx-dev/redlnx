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
// Storage wrapper for the shared Color Grading pointwise function.

struct ColorGradingDispatch {
    dims: vec4<u32>,
    op: ColorGradingParams,
};

@group(0) @binding(0) var<uniform> P: ColorGradingDispatch;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn color_grading(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let index = gid.y * P.dims.x + gid.x;
    let pixel = pixels[index];
    let lab = linear_rgb_to_oklab(pixel.rgb) * P.op.exposure.x;
    let knot = color_grading_knot(lab.x);
    let k = u32(knot.x);
    pixels[index] = apply_color_grading_weights(
        pixel,
        lab,
        P.op.pushes,
        mix(P.op.chroma[k], P.op.chroma[k + 1u], knot.y),
        mix(P.op.luma_add[k], P.op.luma_add[k + 1u], knot.y),
        mix(P.op.luma_scale[k], P.op.luma_scale[k + 1u], knot.y),
        P.op.exposure.y,
        P.op.exposure.z,
    );
}
