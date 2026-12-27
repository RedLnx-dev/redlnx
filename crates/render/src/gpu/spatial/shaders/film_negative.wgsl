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
// Pointwise film-negative inversion, the device twin of
// operators/basic/film_negative.rs::Kernel::pixel, which resolves every number.

struct FilmNegativeParams {
    // w: gain.
    scale: vec4<f32>,
    exponent: vec4<f32>,
    floor: vec4<f32>,
    // width, height, one silver layer.
    dims: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: FilmNegativeParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn film_negative(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let index = gid.y * P.dims.x + gid.x;
    var transmission = pixels[index].rgb * P.scale.xyz;
    if (P.dims.z != 0u) {
        transmission = vec3<f32>(transmission.r + transmission.g + transmission.b);
    }
    let light = pow(max(transmission, P.floor.xyz), -P.exponent.xyz);
    pixels[index] = vec4<f32>(max(P.scale.w * (light - 1.0), vec3<f32>(0.0)), 1.0);
}
