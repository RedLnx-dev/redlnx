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
// Mirrors operators/basic/auto_white_balance.rs::tile. Each invocation has
// exactly 64 samples and at most 112 within-tile edges; no floating atomics.
@group(0) @binding(0) var<uniform> dims: vec4<u32>;
@group(0) @binding(1) var<storage, read> input: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<vec4<f32>>;

fn sample_pixel(tx: u32, ty: u32, x: u32, y: u32) -> vec3<f32> {
    let sx = min(((2u * (tx * 8u + x) + 1u) * dims.x) / 256u, dims.x - 1u);
    let sy = min(((2u * (ty * 8u + y) + 1u) * dims.y) / 256u, dims.y - 1u);
    return input[sy * dims.x + sx].rgb;
}
fn valid(p: vec3<f32>) -> bool { return all(p > vec3(0.00001)) && all(p < vec3(0.98)); }
fn sixth(p: vec3<f32>) -> vec3<f32> { let cube = p * p * p; return cube * cube; }

@compute @workgroup_size(16, 16)
fn statistics(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= 16u || id.y >= 16u { return; }
    var shades = vec3(0.0);
    var edges = vec3(0.0);
    var neutral = vec3(0.0);
    var counts = vec3(0.0);
    for (var y = 0u; y < 8u; y++) {
        for (var x = 0u; x < 8u; x++) {
            let p = sample_pixel(id.x, id.y, x, y);
            if !valid(p) { continue; }
            counts.x += 1.0;
            shades += sixth(p);
            let hi = max(max(p.r, p.g), p.b);
            let lo = min(min(p.r, p.g), p.b);
            let chroma = (hi - lo) / hi;
            if chroma < 0.5 {
                let weight = 1.0 / (chroma * chroma + 0.01);
                neutral += p * weight;
                counts.z += 1.0;
            }
            for (var direction = 0u; direction < 2u; direction++) {
                let nx = x + select(0u, 1u, direction == 0u);
                let ny = y + select(0u, 1u, direction == 1u);
                if nx >= 8u || ny >= 8u { continue; }
                let q = sample_pixel(id.x, id.y, nx, ny);
                if !valid(q) { continue; }
                let d = abs(p - q);
                if max(max(d.r, d.g), d.b) < hi * 0.01 { continue; }
                edges += sixth(d);
                counts.y += 1.0;
            }
        }
    }
    let base = (id.y * 16u + id.x) * 4u;
    output[base] = vec4(shades, 0.0);
    output[base + 1u] = vec4(edges, 0.0);
    output[base + 2u] = vec4(neutral, 0.0);
    output[base + 3u] = vec4(counts, 0.0);
}
