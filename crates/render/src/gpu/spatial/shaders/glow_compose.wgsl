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
// Shared composition module for the glow family, in the encoded space of
// effect_recipe.wgsl. Separate entry points keep the scalar screen layer and
// the packed three-plane Orton layout exact without dummy buffers.

struct ComposeParams {
    dims: vec4<u32>,
    factors: vec4<f32>,
    scale: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: ComposeParams;
@group(0) @binding(1) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> glow_plane: array<f32>;
@group(0) @binding(3) var<storage, read> soften_planes: array<f32>;

// Screen of the glow at opacity `factors.x`, tinted per channel by `factors.wyz`,
// evaluated in exposure-shifted opRGB (`scale.x = ev_gain`, `scale.y = 1 / ev_gain`).
@compute @workgroup_size(16, 16)
fn compose_screen(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let original = frame[i];
    let layer = recipe_light_layer(glow_plane[i]) * P.factors.x
        * vec3<f32>(P.factors.w, P.factors.y, P.factors.z);
    let e = recipe_encode(original.xyz) * P.scale.x;
    frame[i] = vec4<f32>(recipe_decode(recipe_screen(e, layer) * P.scale.y), original.w);
}

// Chromatic RGB screen of a three-plane glow at opacity `factors.x`,
// evaluated in exposure-shifted opRGB (`scale.x = ev_gain`, `scale.y = 1 / ev_gain`).
@compute @workgroup_size(16, 16)
fn compose_screen_rgb(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let plane_len = P.dims.x * P.dims.y;
    let g = vec3<f32>(
        soften_planes[i],
        soften_planes[plane_len + i],
        soften_planes[2u * plane_len + i],
    );
    let layer = vec3<f32>(
        recipe_light_layer(g.x),
        recipe_light_layer(g.y),
        recipe_light_layer(g.z),
    ) * P.factors.x;
    let original = frame[i];
    let e = recipe_encode(original.xyz) * P.scale.x;
    frame[i] = vec4<f32>(recipe_decode(recipe_screen(e, layer) * P.scale.y), original.w);
}

// Orton: the square root of the image times its blurred copy, at opacity `factors.x`,
// evaluated in exposure-shifted opRGB (`scale.x = ev_gain`, `scale.y = 1 / ev_gain`).
@compute @workgroup_size(16, 16)
fn compose_soften(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let plane_len = P.dims.x * P.dims.y;
    let glow = vec3<f32>(
        soften_planes[i],
        soften_planes[plane_len + i],
        soften_planes[2u * plane_len + i],
    );
    let original = frame[i];
    let e = recipe_encode(original.xyz) * P.scale.x;
    let orton = sqrt(max(e, vec3<f32>(0.0))) * glow;
    frame[i] = vec4<f32>(recipe_decode((e + (orton - e) * P.factors.x) * P.scale.y), original.w);
}
