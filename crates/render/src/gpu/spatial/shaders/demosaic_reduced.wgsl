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
// Reduced preview demosaic on the device: the twin of
// operators::demosaic::reduced, ported from darktable src/develop/imageop_math.c
// (dt_iop_clip_and_zoom_demosaic_half_size_f and
// dt_iop_clip_and_zoom_demosaic_third_size_xtrans_f; Copyright (C) darktable
// developers, GPL-3.0-or-later; used from an AGPL-3.0 work under AGPL-3.0 §13).
// One invocation per output pixel; the block windows, clamps and divisors are
// the CPU kernels', so the arms differ only by float summation order.
// Also here: the preview bridge's clip-to-white (operators::highlights::
// bridge_clip_to_white), which the CPU preview runs on the same buffer before
// the colour matrix.

struct Params {
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
    // Bayer: the RGGB alignment offset and the block-origin clamps.
    off_x: u32,
    off_y: u32,
    x_base_cap: u32,
    y_base_cap: u32,
    imax_cap: u32,
    jmax_cap: u32,
    // X-Trans: the CFA period; `pattern` holds its colours row-major.
    cfa_w: u32,
    cfa_h: u32,
    // Bridge: the green-normalised white balance in xyz, the clip floor in w.
    wb: vec4<f32>,
    pattern: array<vec4<u32>, 9>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> cfa_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> rgba: array<vec4<f32>>;

// `frame.raw_value(x, y).unwrap_or(0.0)`: outside the frame reads zero.
fn raw_at(x: u32, y: u32) -> f32 {
    if (x >= P.in_w || y >= P.in_h) {
        return 0.0;
    }
    return cfa_in[y * P.in_w + x];
}

// `cfa.color_at(row, col).min(2)`.
fn colour_at(row: u32, col: u32) -> u32 {
    let k = (row % P.cfa_h) * P.cfa_w + (col % P.cfa_w);
    return min(P.pattern[k / 4u][k % 4u], 2u);
}

@compute @workgroup_size(16, 16)
fn bayer_half_size(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ox = gid.x;
    let oy = gid.y;
    if (ox >= P.out_w || oy >= P.out_h) {
        return;
    }
    let py = min(P.y_base_cap, 2u * oy) + P.off_y;
    let jmax = min(P.jmax_cap, py + 2u);
    let px = min(P.x_base_cap, 2u * ox) + P.off_x;
    let imax = min(P.imax_cap, px + 2u);
    var col = vec3<f32>(0.0);
    for (var j = py; j <= jmax; j = j + 2u) {
        for (var i = px; i <= imax; i = i + 2u) {
            col.x += raw_at(i, j);
            col.y += raw_at(i + 1u, j) + raw_at(i, j + 1u);
            col.z += raw_at(i + 1u, j + 1u);
        }
    }
    let num = f32(((imax - px) / 2u + 1u) * ((jmax - py) / 2u + 1u));
    let c = max(col, vec3<f32>(0.0));
    rgba[oy * P.out_w + ox] = vec4<f32>(c.x / num, c.y / num / 2.0, c.z / num, 1.0);
}

// `round((o - 0.5) * 3)` clamped to [0, hi], in integers: -1.5 rounds away
// from zero below 0, and every later origin is an exact half above 3o - 1.5.
fn third_base(o: u32, hi: u32) -> u32 {
    if (o == 0u) {
        return 0u;
    }
    return min(3u * o - 1u, hi);
}

@compute @workgroup_size(16, 16)
fn xtrans_third_size(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ox = gid.x;
    let oy = gid.y;
    if (ox >= P.out_w || oy >= P.out_h) {
        return;
    }
    let py = third_base(oy, P.in_h - 3u);
    let ymax = min(P.in_h - 3u, py + 3u);
    let px = third_base(ox, P.in_w - 3u);
    let xmax = min(P.in_w - 3u, px + 3u);
    var col = array<f32, 3>(0.0, 0.0, 0.0);
    var num = 0u;
    for (var yy = py; yy <= ymax; yy = yy + 3u) {
        for (var xx = px; xx <= xmax; xx = xx + 3u) {
            for (var j = 0u; j < 3u; j = j + 1u) {
                for (var i = 0u; i < 3u; i = i + 1u) {
                    let c = colour_at(yy + j, xx + i);
                    col[c] += raw_at(xx + i, yy + j);
                }
            }
            num = num + 1u;
        }
    }
    let n = f32(num);
    rgba[oy * P.out_w + ox] = vec4<f32>(
        max(col[0], 0.0) / (n * 2.0),
        max(col[1], 0.0) / (n * 5.0),
        max(col[2], 0.0) / (n * 2.0),
        1.0,
    );
}

@compute @workgroup_size(16, 16)
fn bridge_clip_to_white(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.out_w || gid.y >= P.out_h) {
        return;
    }
    let idx = gid.y * P.out_w + gid.x;
    let px = rgba[idx];
    let floor_ = P.wb.w;
    let ceiling = max(max(px.x, px.y), px.z);
    if (ceiling <= floor_) {
        return;
    }
    let t = clamp((ceiling - floor_) / (1.0 - floor_), 0.0, 1.0);
    let weight = t * t * (3.0 - 2.0 * t);
    let wb = P.wb.xyz;
    let balanced = px.xyz * wb;
    let balanced_ceiling = max(max(balanced.x, balanced.y), balanced.z);
    let rgb = px.xyz + (vec3<f32>(balanced_ceiling) / wb - px.xyz) * weight;
    rgba[idx] = vec4<f32>(rgb, px.w);
}
