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
// The VNG-linear border pass that closes an X-Trans Markesteijn frame. Ported
// from darktable release-5.6.0 (3c17b2976793303c186a5f64e8c9635ecf8b15d3)
// src/iop/demosaicing/vng.c `_vng_lininterpolate` (filters == 9, colors == 3),
// Copyright (C) 2010-2026 darktable developers, GPL-3.0-or-later; used from an
// AGPL-3.0 work under AGPL-3.0 §13.
//
// It runs on the device because it writes the ring the banded Markesteijn body
// leaves unwritten; patching that ring after a readback would end the frame's
// residency at the demosaic.
//
// The C builds a 6x6 lookup of the neighbour offsets, weights and per-colour
// weight sums first; here the same walk is done per invocation in the same
// order, because the table only ever encodes what the 3x3 mosaic phase already
// says and the accumulation order is what has to be preserved.
//
// Not here: the rest of VNG. darktable's OpenCL path runs a whole VNG before
// the body (xtrans.c:1661); our C port runs this pass after it (xtrans.c:512),
// and the C port is this arm's reference.

struct Params {
    w: i32,
    h: i32,
    border: i32,
    pad0: i32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> cfa_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> xtrans: array<u32>;

fn fcxtrans(row: i32, col: i32) -> i32 {
    return i32(xtrans[((row + 600) % 6) * 6 + ((col + 600) % 6)]);
}

fn sample(row: i32, col: i32) -> f32 {
    return max(0.0, cfa_in[row * P.w + col]);
}

// vng.c:32-60 — the outermost pixel frame, colour-averaged over its 3x3.
@compute @workgroup_size(16, 16)
fn vng_frame(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (x >= P.w || y >= P.h) {
        return;
    }
    if (y > 0 && y < P.h - 1 && x > 0 && x < P.w - 1) {
        return;
    }
    var sum = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var count = array<i32, 4>(0, 0, 0, 0);
    for (var yy = y - 1; yy < y + 2; yy = yy + 1) {
        for (var xx = x - 1; xx < x + 2; xx = xx + 1) {
            if (yy >= 0 && xx >= 0 && yy < P.h && xx < P.w) {
                let c = fcxtrans(yy, xx);
                sum[c] = sum[c] + sample(yy, xx);
                count[c] = count[c] + 1;
            }
        }
    }
    let f = fcxtrans(y, x);
    let own = sample(y, x);
    var out = vec4<f32>(own, own, own, 1.0);
    for (var c = 0; c < 3; c = c + 1) {
        if (c != f && count[c] != 0) {
            out[c] = sum[c] / f32(count[c]);
        }
    }
    frame[y * P.w + x] = out;
}

// vng.c:105-132 — every pixel within `border` of an edge, linearly interpolated
// from real neighbours instead of the mirrored tile the body would have used.
@compute @workgroup_size(16, 16)
fn vng_border(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (x < 1 || x >= P.w - 1 || y < 1 || y >= P.h - 1) {
        return;
    }
    // The skipped interior is the intersection of both axes, so a frame
    // narrower than twice the border keeps its whole row.
    let resume = max(0, P.w - P.border);
    let skips = y >= P.border && y + P.border < P.h && resume > P.border;
    if (skips && x >= P.border && x < resume) {
        return;
    }
    let f = fcxtrans(y, x);
    var sum = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    var totweight = array<i32, 4>(0, 0, 0, 0);
    for (var yy = -1; yy <= 1; yy = yy + 1) {
        for (var xx = -1; xx <= 1; xx = xx + 1) {
            let c = fcxtrans(y + yy, x + xx);
            if (c == f) {
                continue;
            }
            let weight = 1i << u32(select(0i, 1i, yy == 0) + select(0i, 1i, xx == 0));
            sum[c] = sum[c] + sample(y + yy, x + xx) * f32(weight);
            totweight[c] = totweight[c] + weight;
        }
    }
    var out = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    for (var c = 0; c < 3; c = c + 1) {
        if (c != f) {
            out[c] = sum[c] / f32(totweight[c]);
        }
    }
    // FXC (DX12) rejects `out[f] = ...` through a runtime index.
    out = select(out, vec4<f32>(sample(y, x)), vec4<i32>(f) == vec4<i32>(0, 1, 2, 3));
    frame[y * P.w + x] = vec4<f32>(max(out.xyz, vec3<f32>(0.0, 0.0, 0.0)), 1.0);
}
