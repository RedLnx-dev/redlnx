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
struct Params {
    dims: vec4<u32>,
    controls: vec4<f32>, // strength, Rec.2020 luma RGB
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> chroma: array<vec2<f32>>;

fn index_at(x: i32, y: i32) -> u32 {
    let sx = u32(clamp(x, 0, i32(p.dims.x) - 1));
    let sy = u32(clamp(y, 0, i32(p.dims.y) - 1));
    return sy * p.dims.x + sx;
}

fn chroma_at(x: i32, y: i32) -> vec2<f32> {
    let rgb = frame[index_at(x, y)].rgb;
    let luma = dot(rgb, p.controls.yzw);
    return vec2<f32>(rgb.r - luma, rgb.b - luma);
}

// Fixed data-independent comparator schedule: both chroma components sort
// independently through vec2 min/max, with no sample-dependent loop exit.
fn sort9(values: ptr<function, array<vec2<f32>, 9>>) {
    for (var i = 0u; i < 8u; i++) {
        for (var j = i + 1u; j < 9u; j++) {
            let lo = min((*values)[i], (*values)[j]);
            let hi = max((*values)[i], (*values)[j]);
            (*values)[i] = lo;
            (*values)[j] = hi;
        }
    }
}

@compute @workgroup_size(16, 16)
fn median_chroma(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    var values: array<vec2<f32>, 9>;
    var cursor = 0u;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            values[cursor] = chroma_at(i32(id.x) + dx, i32(id.y) + dy);
            cursor += 1u;
        }
    }
    sort9(&values);
    chroma[id.y * p.dims.x + id.x] = values[4];
}

@compute @workgroup_size(16, 16)
fn mean_reconstruct(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    var filtered = vec2<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            filtered += chroma[index_at(i32(id.x) + dx, i32(id.y) + dy)];
        }
    }
    filtered /= 9.0;
    let index = id.y * p.dims.x + id.x;
    let source = frame[index];
    let luma = dot(source.rgb, p.controls.yzw);
    let r = luma + filtered.x;
    let b = luma + filtered.y;
    let g = (luma - p.controls.y * r - p.controls.w * b) / p.controls.z;
    let destination = vec3<f32>(r, g, b);
    frame[index] = vec4<f32>(
        source.rgb + p.controls.x * (destination - source.rgb),
        source.a,
    );
}
