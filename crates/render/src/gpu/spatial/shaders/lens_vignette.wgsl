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
// Pointwise manual-vignette gain with frame terms resolved on the CPU.

struct LensVignetteParams {
    dims: vec4<u32>,
    radial: vec4<f32>,
    scale: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: LensVignetteParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

fn smoothstep_reference(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@compute @workgroup_size(16, 16)
fn lens_vignette(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    // dims.zw = the canvas coordinate of the buffer's first pixel.
    let dx = (f32(gid.x + P.dims.z) - P.radial.x) * P.radial.z;
    let dy = (f32(gid.y + P.dims.w) - P.radial.y) * P.radial.z;
    let radius = sqrt(dx * dx + dy * dy);
    let gain = 1.0 + P.scale.x * smoothstep_reference(P.radial.w, 1.0, radius);
    let index = gid.y * P.dims.x + gid.x;
    let pixel = pixels[index];
    pixels[index] = vec4<f32>(pixel.rgb * gain, pixel.a);
}
