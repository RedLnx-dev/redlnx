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
// Per-pixel preparation for the batched three-plane Orton blur: the square
// root of the encoded image, desaturated and lifted. Composition is shared
// with bloom and halation by glow_compose.wgsl; needs effect_recipe.wgsl.

struct SoftenParams {
    dims: vec4<u32>,
    source: vec4<f32>,
    luma: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: SoftenParams;
@group(0) @binding(1) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> planes: array<f32>;

@compute @workgroup_size(16, 16)
fn soften_prepare(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let e = recipe_encode(frame[i].xyz) * P.source.z;
    let s = sqrt(max(e, vec3<f32>(0.0)));
    let y = P.luma.x * s.x + P.luma.y * s.y + P.luma.z * s.z;
    let glow = (vec3<f32>(y) + (s - vec3<f32>(y)) * P.source.x) * P.source.y;
    let plane_len = P.dims.x * P.dims.y;
    planes[i] = glow.x;
    planes[plane_len + i] = glow.y;
    planes[2u * plane_len + i] = glow.z;
}
