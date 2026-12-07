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
// Plane kernels shared by both Texture + Clarity modes.
// The public entry points remain in the startup warm set; uniform shape selects
// either guided bands or the CPU-planned local-laplacian primitive.
// Bounded dispatches use y_base/y_count and preserve global addressing.

struct Params {
    w: u32,
    h: u32,
    dw: u32,
    dh: u32,
    s: u32,
    radius: u32,
    y_base: u32,
    y_count: u32,
    f0: f32,
    f1: f32,
    f2: f32,
    f3: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> p0: array<f32>;
@group(0) @binding(3) var<storage, read> p1: array<f32>;
@group(0) @binding(4) var<storage, read_write> q0: array<f32>;
@group(0) @binding(5) var<storage, read_write> q1: array<f32>;
@group(0) @binding(6) var<storage, read> p2: array<f32>;
@group(0) @binding(7) var<storage, read> p3: array<f32>;
@group(0) @binding(8) var<storage, read> p4: array<f32>;

// Luma plane from the RGBA image; f0/f1/f2 = the working-space luma
// weights passed from crate::color (no duplicated constants). f3 > 0 writes
// the cube-root luma texture and clarity measure detail on.
@compute @workgroup_size(16, 16)
fn luma_from_rgba(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.dw > 0u) {
        ll_pad_luma(gid);
        return;
    }
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let c = rgba[i];
    let luma = P.f0 * c.x + P.f1 * c.y + P.f2 * c.z;
    q0[i] = select(luma, pow(max(luma, 0.0), 1.0 / 3.0), P.f3 > 0.0);
}

// Central-difference gradient magnitude |gx|+|gy|, border-clamped
// (filters::edge_mask gradient stage). p0 = luma, q0 = grad.
@compute @workgroup_size(16, 16)
fn gradient(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let x = gid.x;
    let xm = select(0u, x - 1u, x > 0u);
    let xp = min(x + 1u, P.w - 1u);
    let ym = select(0u, y - 1u, y > 0u);
    let yp = min(y + 1u, P.h - 1u);
    let gx = abs(p0[y * P.w + xp] - p0[y * P.w + xm]);
    let gy = abs(p0[yp * P.w + x] - p0[ym * P.w + x]);
    q0[y * P.w + x] = gx + gy;
}

// Smoothstep knee of the edge mask; f0 = lo, f1 = hi (filters::edge_mask).
@compute @workgroup_size(16, 16)
fn smoothstep_map(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.dw > 0u) {
        ll_copy(gid);
        return;
    }
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let denom = max(P.f1 - P.f0, 1e-6);
    let t = clamp((p0[i] - P.f0) / denom, 0.0, 1.0);
    q0[i] = t * t * (3.0 - 2.0 * t);
}

// Self-guided per-window linear fit (filters::fast_guided, guide == src):
// p0 = mean, p1 = corr, f0 = epsilon; q0 = a, q1 = b. cov stays unclamped
// exactly like the CPU fit (only var is floored at 0).
@compute @workgroup_size(16, 16)
fn guided_fit(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.radius > 0u) {
        ll_curve(gid);
        return;
    }
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let m = p0[i];
    let corr = p1[i];
    let variance = max(corr - m * m, 0.0);
    let cov = corr - m * m;
    let a = cov / (variance + P.f0);
    q0[i] = a;
    q1[i] = m - a * m;
}

// s = 1 combine: q0 = mean_a * guide + mean_b (p0 = mean_a, p1 = mean_b,
// p2 = full-res guide).
@compute @workgroup_size(16, 16)
fn combine_full(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.dw > 0u) {
        ll_blend_pair(gid);
        return;
    }
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    q0[i] = p0[i] * p2[i] + p1[i];
}

// Box-average downsample by integer factor s (filters::downsample_box):
// ceil-dims, edge blocks truncated, mean over the actual count.
// p0 = full (w×h), q0 = small (dw×dh).
@compute @workgroup_size(16, 16)
fn downsample_box(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.s == 0u) {
        ll_reduce(gid);
        return;
    }
    let count = select(P.dh, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.dw || gid.y >= count || y >= P.dh) {
        return;
    }
    let x0 = gid.x * P.s;
    let y0 = y * P.s;
    let x1 = min(x0 + P.s, P.w);
    let y1 = min(y0 + P.s, P.h);
    var sum = 0.0;
    var cnt = 0u;
    for (var yy = y0; yy < y1; yy = yy + 1u) {
        for (var xx = x0; xx < x1; xx = xx + 1u) {
            sum = sum + p0[yy * P.w + xx];
            cnt = cnt + 1u;
        }
    }
    q0[y * P.dw + gid.x] = sum / f32(max(cnt, 1u));
}

// Fused bilinear upsample of (a, b) + combine with the full-res guide —
// the fast-guided s>1 tail, same center-aligned sample math as the CPU
// ((p+0.5)/s − 0.5, border-clamped). p0 = a_small, p1 = b_small (dw×dh),
// p2 = full-res guide, q0 = full-res output.
@compute @workgroup_size(16, 16)
fn upsample_combine(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (P.s == 0u) {
        ll_expand(gid);
        return;
    }
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    // f0/f1 = the canvas coordinate of the buffer's first pixel (a multiple
    // of s; 0 on a full frame). The sample position is taken on the canvas and
    // the low-resolution index shifted back, so a region interpolates with the
    // canvas's own weights.
    // The origin in blocks is an exact integer division: a float division is
    // not correctly rounded on the device, and a quotient a hair above the
    // integer would shift every block index of a region by one.
    let sf = f32(P.s);
    let ox = u32(P.f0) / P.s;
    let oy = u32(P.f1) / P.s;
    let sy = clamp((f32(y) + P.f1 + 0.5) / sf - 0.5, 0.0, f32(oy + P.dh - 1u));
    let fy_floor = floor(sy);
    let y0 = min(u32(fy_floor) - min(u32(fy_floor), oy), P.dh - 1u);
    let y1 = min(y0 + 1u, P.dh - 1u);
    let fy = sy - fy_floor;
    let sx = clamp((f32(gid.x) + P.f0 + 0.5) / sf - 0.5, 0.0, f32(ox + P.dw - 1u));
    let fx_floor = floor(sx);
    let x0 = min(u32(fx_floor) - min(u32(fx_floor), ox), P.dw - 1u);
    let x1 = min(x0 + 1u, P.dw - 1u);
    let fx = sx - fx_floor;

    let a_top = p0[y0 * P.dw + x0] + (p0[y0 * P.dw + x1] - p0[y0 * P.dw + x0]) * fx;
    let a_bot = p0[y1 * P.dw + x0] + (p0[y1 * P.dw + x1] - p0[y1 * P.dw + x0]) * fx;
    let ma = a_top + (a_bot - a_top) * fy;
    let b_top = p1[y0 * P.dw + x0] + (p1[y0 * P.dw + x1] - p1[y0 * P.dw + x0]) * fx;
    let b_bot = p1[y1 * P.dw + x0] + (p1[y1 * P.dw + x1] - p1[y1 * P.dw + x0]) * fx;
    let mb = b_top + (b_bot - b_top) * fy;

    let i = y * P.w + gid.x;
    q0[i] = ma * p2[i] + mb;
}

fn ll_pad_luma(gid: vec3<u32>) {
    let count = select(P.dh, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.dw || gid.y >= count || y >= P.dh) {
        return;
    }
    let sx = u32(clamp(i32(gid.x) - i32(P.s), 0, i32(P.w) - 1));
    let sy = u32(clamp(i32(y) - i32(P.s), 0, i32(P.h) - 1));
    let c = rgba[sy * P.w + sx];
    var l = P.f0 * c.x + P.f1 * c.y + P.f2 * c.z;
    if (l != l || abs(l) > 3.4e38) {
        l = 0.0;
    }
    q0[y * P.dw + gid.x] = pow(max(l, 0.0), 1.0 / 3.0); // WorkingDomain::CubeRoot
}

fn ll_reduce_sample(x: u32, y: u32) -> f32 {
    let fx = 2u * x;
    let fy = 2u * y;
    var vertical: array<f32, 5>;
    for (var k = 0u; k < 5u; k = k + 1u) {
        let xx = fx + k - 2u;
        let r0 = (fy - 2u) * P.w + xx;
        let r1 = (fy - 1u) * P.w + xx;
        let r2 = fy * P.w + xx;
        let r3 = (fy + 1u) * P.w + xx;
        let r4 = (fy + 2u) * P.w + xx;
        vertical[k] = p0[r0] + 4.0 * (p0[r1] + p0[r3]) + 6.0 * p0[r2] + p0[r4];
    }
    return (vertical[0] + 4.0 * (vertical[1] + vertical[3]) + 6.0 * vertical[2] + vertical[4]) / 256.0;
}

fn ll_reduce(gid: vec3<u32>) {
    let count = select(P.dh, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.dw || gid.y >= count || y >= P.dh) {
        return;
    }
    let x_sample = clamp(gid.x, 1u, P.dw - 2u);
    let y_sample = clamp(y, 1u, P.dh - 2u);
    q0[y * P.dw + gid.x] = ll_reduce_sample(x_sample, y_sample);
}

fn ll_curve(gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let x = p0[i];
    let c = x - P.f0;
    let sigma = P.f1;
    let two_sigma = 2.0 * sigma;
    var value = 0.0;
    if (c > two_sigma) {
        value = P.f0 + sigma + P.f2 * (c - sigma);
    } else if (c < -two_sigma) {
        value = P.f0 - sigma + P.f3 * (c + sigma);
    } else if (c > 0.0) {
        let t = clamp(c / two_sigma, 0.0, 1.0);
        value = P.f0 + sigma * 2.0 * (1.0 - t) * t + t * t * (sigma + sigma * P.f2);
    } else {
        let t = clamp(-c / two_sigma, 0.0, 1.0);
        value = P.f0 - sigma * 2.0 * (1.0 - t) * t + t * t * (-sigma - sigma * P.f3);
    }
    let clarity = bitcast<f32>(P.radius);
    q0[i] = value + clarity * c * exp(-1.5 * c * c / (sigma * sigma));
}

fn ll_expand_sample_p0(x: u32, y: u32) -> f32 {
    let coarse_w = (P.w - 1u) / 2u + 1u;
    let ind = (y / 2u) * coarse_w + x / 2u;
    let odd = (x & 1u) + 2u * (y & 1u);
    if (odd == 0u) {
        return (4.0 / 256.0) * (6.0 * (p0[ind - coarse_w] + p0[ind - 1u] + 6.0 * p0[ind] + p0[ind + 1u] + p0[ind + coarse_w]) + p0[ind - coarse_w - 1u] + p0[ind - coarse_w + 1u] + p0[ind + coarse_w - 1u] + p0[ind + coarse_w + 1u]);
    }
    if (odd == 1u) {
        return (4.0 / 256.0) * (24.0 * (p0[ind] + p0[ind + 1u]) + 4.0 * (p0[ind - coarse_w] + p0[ind - coarse_w + 1u] + p0[ind + coarse_w] + p0[ind + coarse_w + 1u]));
    }
    if (odd == 2u) {
        return (4.0 / 256.0) * (24.0 * (p0[ind] + p0[ind + coarse_w]) + 4.0 * (p0[ind - 1u] + p0[ind + 1u] + p0[ind + coarse_w - 1u] + p0[ind + coarse_w + 1u]));
    }
    return 0.25 * (p0[ind] + p0[ind + 1u] + p0[ind + coarse_w] + p0[ind + coarse_w + 1u]);
}

fn ll_boundary2_coord(value: u32, size: u32) -> u32 {
    if (value == 0u) {
        return 1u;
    }
    if ((size & 1u) == 0u && value >= size - 2u) {
        return size - 3u;
    }
    if ((size & 1u) == 1u && value == size - 1u) {
        return size - 2u;
    }
    return value;
}

fn ll_expand(gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let sx = ll_boundary2_coord(gid.x, P.w);
    let sy = ll_boundary2_coord(y, P.h);
    q0[y * P.w + gid.x] = ll_expand_sample_p0(sx, sy);
}

fn ll_expand_sample_lo(x: u32, y: u32) -> f32 {
    let coarse_w = (P.w - 1u) / 2u + 1u;
    let ind = (y / 2u) * coarse_w + x / 2u;
    let odd = (x & 1u) + 2u * (y & 1u);
    if (odd == 0u) {
        return (4.0 / 256.0) * (6.0 * (p2[ind - coarse_w] + p2[ind - 1u] + 6.0 * p2[ind] + p2[ind + 1u] + p2[ind + coarse_w]) + p2[ind - coarse_w - 1u] + p2[ind - coarse_w + 1u] + p2[ind + coarse_w - 1u] + p2[ind + coarse_w + 1u]);
    }
    if (odd == 1u) {
        return (4.0 / 256.0) * (24.0 * (p2[ind] + p2[ind + 1u]) + 4.0 * (p2[ind - coarse_w] + p2[ind - coarse_w + 1u] + p2[ind + coarse_w] + p2[ind + coarse_w + 1u]));
    }
    if (odd == 2u) {
        return (4.0 / 256.0) * (24.0 * (p2[ind] + p2[ind + coarse_w]) + 4.0 * (p2[ind - 1u] + p2[ind + 1u] + p2[ind + coarse_w - 1u] + p2[ind + coarse_w + 1u]));
    }
    return 0.25 * (p2[ind] + p2[ind + 1u] + p2[ind + coarse_w] + p2[ind + coarse_w + 1u]);
}

fn ll_expand_sample_hi(x: u32, y: u32) -> f32 {
    let coarse_w = (P.w - 1u) / 2u + 1u;
    let ind = (y / 2u) * coarse_w + x / 2u;
    let odd = (x & 1u) + 2u * (y & 1u);
    if (odd == 0u) {
        return (4.0 / 256.0) * (6.0 * (p4[ind - coarse_w] + p4[ind - 1u] + 6.0 * p4[ind] + p4[ind + 1u] + p4[ind + coarse_w]) + p4[ind - coarse_w - 1u] + p4[ind - coarse_w + 1u] + p4[ind + coarse_w - 1u] + p4[ind + coarse_w + 1u]);
    }
    if (odd == 1u) {
        return (4.0 / 256.0) * (24.0 * (p4[ind] + p4[ind + 1u]) + 4.0 * (p4[ind - coarse_w] + p4[ind - coarse_w + 1u] + p4[ind + coarse_w] + p4[ind + coarse_w + 1u]));
    }
    if (odd == 2u) {
        return (4.0 / 256.0) * (24.0 * (p4[ind] + p4[ind + coarse_w]) + 4.0 * (p4[ind - 1u] + p4[ind + 1u] + p4[ind + coarse_w - 1u] + p4[ind + coarse_w + 1u]));
    }
    return 0.25 * (p4[ind] + p4[ind + 1u] + p4[ind + coarse_w] + p4[ind + coarse_w + 1u]);
}

fn ll_laplacian_lo(x: u32, y: u32) -> f32 {
    let max_x = max(((P.w - 1u) & 0xfffffffeu) - 1u, 1u);
    let max_y = max(((P.h - 1u) & 0xfffffffeu) - 1u, 1u);
    let sx = clamp(x, 1u, max_x);
    let sy = clamp(y, 1u, max_y);
    return p1[y * P.w + x] - ll_expand_sample_lo(sx, sy);
}

fn ll_laplacian_hi(x: u32, y: u32) -> f32 {
    let max_x = max(((P.w - 1u) & 0xfffffffeu) - 1u, 1u);
    let max_y = max(((P.h - 1u) & 0xfffffffeu) - 1u, 1u);
    let sx = clamp(x, 1u, max_x);
    let sy = clamp(y, 1u, max_y);
    return p3[y * P.w + x] - ll_expand_sample_hi(sx, sy);
}

fn ll_blend_pair(gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    let v = p0[i];
    let pair = P.radius;
    let selected = select(select(v >= P.f0 && v < P.f1, v < P.f1, pair == 0u), v >= P.f0, pair == 4u);
    if (!selected) {
        return;
    }
    let a = clamp((v - P.f0) / (P.f1 - P.f0), 0.0, 1.0);
    let l0 = ll_laplacian_lo(gid.x, y);
    let l1 = ll_laplacian_hi(gid.x, y);
    q0[i] = q0[i] + l0 * (1.0 - a) + l1 * a;
}

// The tone pyramid of tone_log (gpu/spatial/ops/tone_log.rs): its levels are
// built pivot by pivot and summed into one output pyramid.
// p0 = a w×h plane, q0 = its dw×dh copy with the plane at (s, radius), edges
// clamped.
@compute @workgroup_size(16, 16)
fn ll_pad_plane(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dw || gid.y >= P.dh) {
        return;
    }
    let sx = u32(clamp(i32(gid.x) - i32(P.s), 0, i32(P.w) - 1));
    let sy = u32(clamp(i32(gid.y) - i32(P.radius), 0, i32(P.h) - 1));
    q0[gid.y * P.dw + gid.x] = p0[sy * P.w + sx];
}

// ll_pad_plane for a frame inside a larger canvas: beyond the frame's edges
// the copy reads p1, the canvas's plane (y_base×y_count), at (f0 + x·f2,
// f1 + y·f3) for frame pixel (x, y), bilinear, clamped to its extent.
@compute @workgroup_size(16, 16)
fn ll_pad_context(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dw || gid.y >= P.dh) {
        return;
    }
    let x = i32(gid.x) - i32(P.s);
    let y = i32(gid.y) - i32(P.radius);
    let o = gid.y * P.dw + gid.x;
    if (x >= 0 && x < i32(P.w) && y >= 0 && y < i32(P.h)) {
        q0[o] = p0[u32(y) * P.w + u32(x)];
        return;
    }
    let u = clamp(P.f0 + f32(x) * P.f2, 0.0, f32(P.y_base - 1u));
    let v = clamp(P.f1 + f32(y) * P.f3, 0.0, f32(P.y_count - 1u));
    let x0 = u32(floor(u));
    let y0 = u32(floor(v));
    let x1 = min(x0 + 1u, P.y_base - 1u);
    let y1 = min(y0 + 1u, P.y_count - 1u);
    let fx = u - f32(x0);
    let fy = v - f32(y0);
    let cw = P.y_base;
    let top = p1[y0 * cw + x0] + fx * (p1[y0 * cw + x1] - p1[y0 * cw + x0]);
    let bottom = p1[y1 * cw + x0] + fx * (p1[y1 * cw + x1] - p1[y1 * cw + x0]);
    q0[o] = top + fy * (bottom - top);
}

// The interpolation weight of pivot f0 (pivots f1 apart) at input level v: a
// hat, open below for the first pivot (radius bit 0) and above for the last
// (bit 1). Summed over the pivots it is the pair blend of ll_blend_pair.
fn ll_pivot_weight(v: f32) -> f32 {
    let t = (v - P.f0) / P.f1;
    if ((t < 0.0 && (P.radius & 1u) != 0u) || (t > 0.0 && (P.radius & 2u) != 0u)) {
        return 1.0;
    }
    return max(1.0 - abs(t), 0.0);
}

// One pivot's share of an output level (w×h): q0 += weight(p0) * (p1 -
// expand(p2)), p0 = the input level, p1 and p2 = the pivot's remapped level
// and the next coarser one. dh = 1: the residual, q0 += weight(p0) * p1.
@compute @workgroup_size(16, 16)
fn ll_accumulate(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let weight = ll_pivot_weight(p0[i]);
    if (weight == 0.0) {
        return;
    }
    var detail = p1[i];
    if (P.dh == 0u) {
        detail = ll_laplacian_lo(gid.x, gid.y);
    }
    q0[i] = q0[i] + weight * detail;
}

// One collapse step: q0 (a level's summed detail, w×h) += expand(p0), p0 the
// collapsed coarser level.
@compute @workgroup_size(16, 16)
fn ll_collapse(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let sx = ll_boundary2_coord(gid.x, P.w);
    let sy = ll_boundary2_coord(gid.y, P.h);
    let i = gid.y * P.w + gid.x;
    q0[i] = q0[i] + ll_expand_sample_p0(sx, sy);
}

// A collapsed level (w×h) read from the coarse output of the canvas or of its
// reference, p0 (dw×dh): pixel (x, y) samples p0 at (f0 + x·f2, f1 + y·f3),
// bilinear, clamped to its extent. On the canvas's own grid the coordinates
// are whole and the copy exact.
@compute @workgroup_size(16, 16)
fn ll_seed(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let u = clamp(P.f0 + f32(gid.x) * P.f2, 0.0, f32(P.dw - 1u));
    let v = clamp(P.f1 + f32(gid.y) * P.f3, 0.0, f32(P.dh - 1u));
    let x0 = u32(floor(u));
    let y0 = u32(floor(v));
    let x1 = min(x0 + 1u, P.dw - 1u);
    let y1 = min(y0 + 1u, P.dh - 1u);
    let fx = u - f32(x0);
    let fy = v - f32(y0);
    let top = p0[y0 * P.dw + x0] + fx * (p0[y0 * P.dw + x1] - p0[y0 * P.dw + x0]);
    let bottom = p0[y1 * P.dw + x0] + fx * (p0[y1 * P.dw + x1] - p0[y1 * P.dw + x0]);
    q0[gid.y * P.w + gid.x] = top + fy * (bottom - top);
}

// The tail's C¹ excess above the knee (W = 0.5 stop).
fn ll_tail_over(d: f32) -> f32 {
    if (d >= 0.5) {
        return d - 0.25;
    }
    if (d > 0.0) {
        return d * d;
    }
    return 0.0;
}

// The EV window of the tone-log band table (tone_log::MIN_EV / MAX_EV).
const LL_BAND_MIN_EV: f32 = -8.0;
const LL_BAND_MAX_EV: f32 = 2.5;

// The bands the pyramid carries, in stops at level v: p1 = their gain table
// over the EV window (dw entries, monotone in output), s = the exposure as
// f32 bits; 0 without a table (dw < 2).
fn ll_band(v: f32) -> f32 {
    if (P.dw < 2u) {
        return 0.0;
    }
    let n = f32(P.dw - 1u);
    let ev = clamp(v + bitcast<f32>(P.s), LL_BAND_MIN_EV, LL_BAND_MAX_EV);
    let f = (ev - LL_BAND_MIN_EV) / (LL_BAND_MAX_EV - LL_BAND_MIN_EV) * n;
    let i = min(u32(f), P.dw - 2u);
    return log2(max(p1[i] + (f - f32(i)) * (p1[i + 1u] - p1[i]), 1e-9));
}

// The total pull at level v: the band, then f3 per stop of the banded level
// above the knee f2.
fn ll_tail_pull(v: f32) -> f32 {
    let banded = v + ll_band(v);
    return (v - banded) + P.f3 * ll_tail_over(banded - P.f2);
}

// The remap of one pivot g = f0 over a w×h plane of log2 luma: within f1
// stops of g the detail keeps slope 1 on the pulled g; beyond, the curve's
// own slope. Monotone in x, so no gradient reverses. radius = 1: the curve
// itself.
@compute @workgroup_size(16, 16)
fn ll_tail_curve(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let i = gid.y * P.w + gid.x;
    let x = p0[i];
    if (P.radius == 1u) {
        q0[i] = x - ll_tail_pull(x);
        return;
    }
    let g = P.f0;
    let near = clamp(x, g - P.f1, g + P.f1);
    q0[i] = g - ll_tail_pull(g) + (x - g) - (ll_tail_pull(x) - ll_tail_pull(near));
}

fn ll_copy(gid: vec3<u32>) {
    let count = select(P.h, P.y_count, P.y_count > 0u);
    let y = P.y_base + gid.y;
    if (gid.x >= P.w || gid.y >= count || y >= P.h) {
        return;
    }
    let i = y * P.w + gid.x;
    q0[i] = p0[i];
}
