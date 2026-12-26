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
// The separable resize of `print_window.rs`: a row of the photo to the width of
// the page's window, then the rows to its height. The taps come from the host,
// which lays them once for this path and for its reference.

struct Params {
    // xy = the pass's output; z = pixels in a row of `src`.
    extent: vec4<u32>,
    // x = taps of an output column; y = taps of an output row.
    taps: vec4<u32>,
};

@group(0) @binding(0) var<uniform> P: Params;
// RGB8 in the low three bytes.
@group(0) @binding(1) var<storage, read> src: array<u32>;
@group(0) @binding(2) var<storage, read> first: array<u32>;
@group(0) @binding(3) var<storage, read> weights: array<f32>;
@group(0) @binding(4) var<storage, read_write> narrowed: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> rows: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> dst: array<u32>;

@compute @workgroup_size(16, 16)
fn across(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.extent.x || gid.y >= P.extent.y) {
        return;
    }
    let start = gid.y * P.extent.z + first[gid.x];
    var sum = vec3<f32>(0.0);
    for (var tap = 0u; tap < P.taps.x; tap = tap + 1u) {
        let pixel = src[start + tap];
        let value = vec3<f32>(
            f32(pixel & 255u), f32((pixel >> 8u) & 255u), f32((pixel >> 16u) & 255u));
        sum = sum + value * weights[gid.x * P.taps.x + tap];
    }
    narrowed[gid.y * P.extent.x + gid.x] = vec4<f32>(sum, 0.0);
}

@compute @workgroup_size(16, 16)
fn down(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.extent.x || gid.y >= P.extent.y) {
        return;
    }
    var sum = vec3<f32>(0.0);
    for (var tap = 0u; tap < P.taps.y; tap = tap + 1u) {
        let row = first[gid.y] + tap;
        sum = sum + rows[row * P.extent.x + gid.x].xyz * weights[gid.y * P.taps.y + tap];
    }
    let code = vec3<u32>(floor(clamp(sum, vec3<f32>(0.0), vec3<f32>(255.0)) + 0.5));
    dst[gid.y * P.extent.x + gid.x] = code.x | (code.y << 8u) | (code.z << 16u);
}
