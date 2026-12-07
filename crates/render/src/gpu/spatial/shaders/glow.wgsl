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
// Highlight gather shared by bloom and halation: the encoded luma through a
// Levels black point at the threshold. The luma and blur stages stay in the
// common spatial primitives; source weighting happens before the blur so the
// resulting light radiates from its source. Needs effect_recipe.wgsl.

struct GlowParams {
    dims: vec4<u32>,
    controls: vec4<f32>,
    luma: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: GlowParams;
@group(0) @binding(1) var<storage, read> luma: array<f32>;
@group(0) @binding(2) var<storage, read> source_weight: array<f32>;
@group(0) @binding(3) var<storage, read_write> source: array<f32>;
@group(0) @binding(4) var<storage, read> frame_rgba: array<vec4<f32>>;

@compute @workgroup_size(16, 16)
fn gather(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let y = recipe_encode1(luma[i]) * P.controls.w;
    var weight = 1.0;
    if (P.dims.z != 0u) {
        let span = max(1.0 - P.controls.x, 0.1);
        let t = clamp((y - P.controls.x) / span, 0.0, 1.0);
        let live = t * t * (3.0 - 2.0 * t) * P.controls.y;
        weight = max(source_weight[i], live);
    }
    source[i] = recipe_levels_black(y, P.controls.x) * weight;
}

// What a streak is drawn from: the gathered light (bound as `luma`) less its
// own blurred glow (bound as `source_weight`), at gain `controls.z`.
@compute @workgroup_size(16, 16)
fn spill(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    source[i] = max(luma[i] - source_weight[i], 0.0) * P.controls.z;
}

// Chromatic RGB highlight gather for Bloom: keeps `luma.w` of source chroma
// past `controls.x` on exposure-shifted encoded luma (`controls.w = ev_gain`),
// packed as three contiguous planes in `source`.
@compute @workgroup_size(16, 16)
fn gather_rgb(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let i = gid.y * P.dims.x + gid.x;
    let n = P.dims.x * P.dims.y;
    let e = recipe_encode(frame_rgba[i].xyz) * P.controls.w;
    let y = max(dot(e, P.luma.xyz), 0.0);
    let excess = recipe_levels_black(y, P.controls.x);
    let gate = excess / max(y, 1e-6);
    let rgb = max(vec3<f32>(y) + (e - vec3<f32>(y)) * P.luma.w, vec3<f32>(0.0)) * gate;
    source[i] = rgb.x;
    source[n + i] = rgb.y;
    source[2u * n + i] = rgb.z;
}
