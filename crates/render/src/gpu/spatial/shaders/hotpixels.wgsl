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
// CFA detection from darktable hotpixels.c, GPL-3.0+, darktable contributors.
// Separate detection and write dispatches prevent neighbouring fixes from racing.

struct Params {
    w: u32, h: u32, dw: u32, dh: u32,
    s: u32, radius: u32, pad0: u32, pad1: u32,
    threshold: f32, multiplier: f32, f2: f32, f3: f32,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read_write> raw: array<f32>;
@group(0) @binding(2) var<storage, read_write> fixes: array<f32>;
@group(0) @binding(3) var<storage, read_write> count: atomic<u32>;
@group(0) @binding(4) var<storage, read> offsets: array<vec2<i32>>;

@compute @workgroup_size(16, 16)
fn detect(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i = id.y * p.w + id.x;
    fixes[i] = -1.0;
    if id.x < 2u || id.y < 2u || id.x + 2u >= p.w || id.y + 2u >= p.h { return; }
    let value = raw[i];
    if value <= p.threshold { return; }
    let mid = value * p.multiplier;
    var cell = 0u;
    if p.s > 2u || p.radius > 2u {
        cell = ((id.y % p.radius) * p.s + id.x % p.s) * 4u;
    }
    var neighbours: vec4<f32>;
    for (var k = 0u; k < 4u; k = k + 1u) {
        let pos = vec2<i32>(id.xy) + offsets[cell + k];
        neighbours[k] = raw[u32(pos.y) * p.w + u32(pos.x)];
    }
    if all(vec4<f32>(mid) > neighbours) {
        // RedLnx scene-support guard, at the same ratio gate as the CPU.
        for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
            for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
                if (dx != 0 || dy != 0) && raw[u32(i32(id.y) + dy) * p.w + u32(i32(id.x) + dx)] >= mid {
                    return;
                }
            }
        }
        fixes[i] = max(0.0, max(max(neighbours.x, neighbours.y), max(neighbours.z, neighbours.w)));
        atomicAdd(&count, 1u);
    }
}

@compute @workgroup_size(16, 16)
fn apply(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i = id.y * p.w + id.x;
    if fixes[i] >= 0.0 { raw[i] = clamp(fixes[i], 0.0, 1.0); }
}
