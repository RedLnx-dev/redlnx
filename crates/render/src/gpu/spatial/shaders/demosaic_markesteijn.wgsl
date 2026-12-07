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
// Markesteijn 1-pass X-Trans demosaic on the device. Ported from darktable
// release-5.6.0 (3c17b2976793303c186a5f64e8c9635ecf8b15d3):
// data/kernels/demosaic_markesteijn.cl and src/iop/demosaicing/xtrans.c,
// Copyright (C) 2010-2026 darktable developers (kernels (c) 2016 Ulrich
// Pegelow), GPL-3.0-or-later; used from an AGPL-3.0 work under AGPL-3.0 §13.
//
// The kernel split and the enqueue order are the .cl file's — one dispatch per
// sub-pass over flat full-band planes, no algorithmic tile. Every expression is
// the C one, because the reference of this arm is our own C port
// (operators::demosaic_xtrans_dt, determinism contract R2) and the .cl is not a
// transcription of the C in three places:
//
//   * green1/green3 takes the min/max of the first pixel of a red/blue pair
//     (xtrans.c:194-241); the .cl merges both hexagons of the pair
//     (demosaic_markesteijn.cl:128-144). `pair_source` below is the closed form
//     of the C serpentine, minus the one thing in it that depends on where a
//     tile starts.
//   * the C seeds that max with 0.0f (xtrans.c:198), the .cl with FLT_MIN.
//   * the 2x2-green fill divides by 3 / by 2 (xtrans.c:383,389); the .cl
//     multiplies by a reciprocal.
//
// Geometry: horizontal bands with `PAD_TILE` rows of overlap, darktable's own
// GPU tiling (demosaic.c:625-635) and not the C port's 122² cache tile. Buffer
// indices are band-local; the mosaic phase is carried by `P.y0`, so every
// pattern lookup is on the frame row and no band needs a phase-aligned origin.
// The band's outer `PAD_TILE` frame is deliberately left unwritten: it is the
// only region that would need darktable's mirrored tile edge, and the VNG
// border pass (demosaic_vng_border.wgsl) overwrites exactly that ring.
//
// Not here: Markesteijn-3 (ndir = 8, unreachable from the export), the local
// memory halo caches (the .cl sizes them from the host per device; WGSL wants a
// compile-time size), and the FDC variant.

struct Params {
    // The band is always frame-wide, so `w` is both strides.
    w: i32,
    h: i32,
    y0: i32,
    bh: i32,
    // The inset this dispatch owns; darktable's per-sub-pass padding.
    border: i32,
    d: i32,
    // Solitary-green sampling step: one pixel or one row.
    step: i32,
    hcomp: i32,
    sgx: i32,
    sgy: i32,
    pad0: i32,
    pad1: i32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> cfa_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> rgb0: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> rgb1: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> rgb2: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> rgb3: array<vec4<f32>>;
// The one direction a per-direction dispatch owns. WGSL has no runtime-selected
// storage pointer (the .cl's `global float *rgb[4]`), and the four planes are
// past a binding at Fuji sizes, so the selection moves to the bind group
// everywhere except `interpolate_green`, which writes all four at once.
@group(0) @binding(7) var<storage, read_write> rgb_d: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> gminmax: array<vec2<f32>>;
// darktable's declared aliasing (xtrans.c:1918-1921,1974-1977), reproduced:
// `thresh` and `maxval` are `aux` seen as one scalar per pixel, each after the
// last read of the previous tenant. Separate buffers would add 8 B/px to the
// band peak for nothing.
@group(0) @binding(9) var<storage, read_write> aux: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read_write> thresh: array<f32>;
@group(0) @binding(11) var<storage, read_write> maxval: array<u32>;
@group(0) @binding(12) var<storage, read_write> drv: array<f32>;
@group(0) @binding(13) var<storage, read_write> homo: array<u32>;
@group(0) @binding(14) var<storage, read_write> homosum: array<u32>;
@group(0) @binding(15) var<storage, read> xtrans: array<u32>;
@group(0) @binding(16) var<storage, read> allhex: array<vec2<i32>>;

const GREEN: i32 = 1;
const FLT_MAX: f32 = 3.4028235e38;

// common.h:128-132 — the +600 keeps the index non-negative, as in the C.
fn fcxtrans(row: i32, col: i32) -> i32 {
    return i32(xtrans[((row + 600) % 6) * 6 + ((col + 600) % 6)]);
}

fn hex_at(row: i32, col: i32, c: i32) -> vec2<i32> {
    return allhex[(((row + 600) % 3) * 3 + ((col + 600) % 3)) * 8 + c];
}

fn hex_flat(row: i32, col: i32, c: i32) -> i32 {
    let o = hex_at(row, col, c);
    return o.x + o.y * P.w;
}

fn chan(v: vec4<f32>, c: i32) -> f32 {
    var t = v;
    return t[c];
}

fn sqrf(a: f32) -> f32 {
    return a * a;
}

// darktable CLAMPS(A,L,H) (common.h): low wins over high.
fn clamps(a: f32, l: f32, h: f32) -> f32 {
    if (a > l) {
        if (a < h) {
            return a;
        }
        return h;
    }
    return l;
}

fn outside(x: i32, y: i32) -> bool {
    return x < P.border || x >= P.w - P.border || y < P.border || y >= P.bh - P.border;
}

// xtrans.c:134-178 without the mirrored edge: the rows that would read it are
// the ring the VNG border pass replaces (see the file head).
@compute @workgroup_size(16, 16)
fn initial_copy(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (x >= P.w || y >= P.bh) {
        return;
    }
    let gy = y + P.y0;
    // A select, not `px[c] = v`: FXC (DX12) rejects a vector component
    // written through a runtime index, which sends the whole pass to the CPU.
    let lane = vec4<i32>(fcxtrans(gy, x)) == vec4<i32>(0, 1, 2, 3);
    let px = select(vec4<f32>(0.0), vec4<f32>(max(0.0, cfa_in[gy * P.w + x])), lane);
    let p = y * P.w + x;
    rgb0[p] = px;
    rgb1[p] = px;
    rgb2[p] = px;
    rgb3[p] = px;
}

// The pixel whose green hexagon feeds this one's min/max. The C walks red/blue
// pairs in scan order and computes the hexagon once per pair (xtrans.c:194-241),
// so the second member reads the first member's: the lower one of a vertical
// pair, the right one of a horizontal pair. A pair whose first member has no
// green above 0.0 re-arms the `max == 0.0f` sentinel (xtrans.c:214) and the
// second member computes its own.
//
// The C's own serpentine cannot step above or left of its tile, so at its first
// scanned row and column it silently takes the pixel's own hexagon instead; that
// depends on where the tile happens to start and is not reproduced here. It is
// what makes this arm's output independent of the band height.
fn pair_source(gy: i32, x: i32) -> vec2<i32> {
    let m = (gy - P.sgy) % 3;
    if (m == 2) {
        return vec2<i32>(x, gy - 1);
    }
    if (m == 1) {
        return vec2<i32>(x, gy);
    }
    if (fcxtrans(gy, x - 1) != GREEN) {
        return vec2<i32>(x - 1, gy);
    }
    return vec2<i32>(x, gy);
}

fn hex_minmax(gy: i32, x: i32) -> vec2<f32> {
    let p = (gy - P.y0) * P.w + x;
    var lo = FLT_MAX;
    var hi = 0.0;
    for (var c = 0; c < 6; c = c + 1) {
        let val = rgb_d[p + hex_flat(gy, x, c)].y;
        if (lo > val) {
            lo = val;
        }
        if (hi < val) {
            hi = val;
        }
    }
    return vec2<f32>(lo, hi);
}

// xtrans.c:194-241 (PAD_G1_G3 = 3).
@compute @workgroup_size(16, 16)
fn green_minmax(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gy = y + P.y0;
    if (fcxtrans(gy, x) == GREEN) {
        return;
    }
    let src = pair_source(gy, x);
    var mm = hex_minmax(src.y, src.x);
    if (mm.y == 0.0) {
        mm = hex_minmax(gy, x);
    }
    gminmax[y * P.w + x] = mm;
}

// xtrans.c:245-265 (PAD_G_INTERP = 3). The four destinations are permuted by
// the solitary-green row phase, which is the one place a runtime buffer choice
// survives into the shader.
@compute @workgroup_size(16, 16)
fn interpolate_green(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gy = y + P.y0;
    let f = fcxtrans(gy, x);
    if (f == GREEN) {
        return;
    }
    let p = y * P.w + x;
    let h0 = hex_flat(gy, x, 0);
    let h1 = hex_flat(gy, x, 1);
    let h2 = hex_flat(gy, x, 2);
    let h3 = hex_flat(gy, x, 3);
    let h4 = hex_flat(gy, x, 4);
    let h5 = hex_flat(gy, x, 5);
    let own = chan(rgb0[p], f);

    var color = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    color[0] = 0.6796875 * (rgb0[p + h1].y + rgb0[p + h0].y)
        - 0.1796875 * (rgb0[p + 2 * h1].y + rgb0[p + 2 * h0].y);
    color[1] = 0.87109375 * rgb0[p + h3].y
        + rgb0[p + h2].y * 0.13
        + 0.359375 * (own - chan(rgb0[p - h2], f));
    color[2] = 0.640625 * rgb0[p + h4].y
        + 0.359375 * rgb0[p - 2 * h4].y
        + 0.12890625 * (2.0 * own - chan(rgb0[p + 3 * h4], f) - chan(rgb0[p - 3 * h4], f));
    color[3] = 0.640625 * rgb0[p + h5].y
        + 0.359375 * rgb0[p - 2 * h5].y
        + 0.12890625 * (2.0 * own - chan(rgb0[p + 3 * h5], f) - chan(rgb0[p - 3 * h5], f));

    let mm = gminmax[p];
    let sel = select(0, 1, (gy - P.sgy) % 3 == 0);
    for (var c = 0; c < 4; c = c + 1) {
        let v = clamps(color[c], mm.x, mm.y);
        switch (c ^ sel) {
            case 0: {
                rgb0[p].y = v;
            }
            case 1: {
                rgb1[p].y = v;
            }
            case 2: {
                rgb2[p].y = v;
            }
            default: {
                rgb3[p].y = v;
            }
        }
    }
}

// xtrans.c:297-347 (pad 6 at one pass). The C keeps the six sub-passes in
// registers; here each is a dispatch, so `aux` carries the running colour pair
// and the previous sub-pass's `diff` between them, exactly as the .cl does.
@compute @workgroup_size(16, 16)
fn solitary_green(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gy = y + P.y0;
    if ((gy - P.sgy) % 3 != 0 || (x - P.sgx) % 3 != 0) {
        return;
    }
    let p = y * P.w + x;
    var h = fcxtrans(gy, x + 1) ^ P.hcomp;

    var c0 = 0.0;
    var c2 = 0.0;
    var prev0 = 0.0;
    var prev2 = 0.0;
    var prev_diff = 0.0;
    if (P.d > 0) {
        let a = aux[p];
        c0 = a.x;
        c2 = a.z;
        prev0 = a.x;
        prev2 = a.z;
        prev_diff = a.w;
    }

    var diff = 0.0;
    for (var c = 0; c < 2; c = c + 1) {
        let off = P.step << u32(c);
        let up = rgb_d[p + off];
        let dn = rgb_d[p - off];
        let g = 2.0 * rgb_d[p].y - up.y - dn.y;
        let v = g + chan(up, h) + chan(dn, h);
        if (h == 0) {
            c0 = v;
        } else {
            c2 = v;
        }
        if (P.d > 1) {
            diff = diff + sqrf(up.y - dn.y - chan(up, h) + chan(dn, h)) + sqrf(g);
        }
        h = h ^ 2;
    }

    if (P.d > 1 && (P.d & 1) != 0 && prev_diff < diff) {
        c0 = prev0;
        c2 = prev2;
    }
    if (P.d < 2 || (P.d & 1) != 0) {
        rgb_d[p].x = c0 / 2.0;
        rgb_d[p].z = c2 / 2.0;
    }
    aux[p] = vec4<f32>(c0, 0.0, c2, diff);
}

// xtrans.c:349-366 (pad 6 at one pass). The C picks the sampling axis with
// `c ^ TS ^ 1` on a tile stride that is even by construction; a band stride has
// no parity to lean on, so the same choice is written as the axis it means.
@compute @workgroup_size(16, 16)
fn red_and_blue(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gy = y + P.y0;
    let f = 2 - fcxtrans(gy, x);
    if (f == GREEN) {
        return;
    }
    let p = y * P.w + x;
    let horiz = (gy - P.sgy) % 3 == 0;
    let near = select(P.w, 1, horiz);
    let far = select(3, 3 * P.w, horiz);
    let axis_locked = select((P.d & 1) == 1, (P.d & 1) == 0, horiz);

    let g = rgb_d[p].y;
    let flat_near = abs(g - rgb_d[p + near].y) + abs(g - rgb_d[p - near].y);
    let flat_far = abs(g - rgb_d[p + far].y) + abs(g - rgb_d[p - far].y);
    let i = select(far, near, P.d > 1 || axis_locked || flat_near < 2.0 * flat_far);

    let up = rgb_d[p + i];
    let dn = rgb_d[p - i];
    let v = (chan(up, f) + chan(dn, f) + 2.0 * g - up.y - dn.y) / 2.0;
    if (f == 0) {
        rgb_d[p].x = v;
    } else {
        rgb_d[p].z = v;
    }
}

// xtrans.c:368-392 (pad 8 at one pass).
@compute @workgroup_size(16, 16)
fn interpolate_twoxtwo(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gy = y + P.y0;
    if ((gy - P.sgy) % 3 == 0 || (x - P.sgx) % 3 == 0) {
        return;
    }
    let p = y * P.w + x;
    let a = hex_at(gy, x, P.d);
    let b = hex_at(gy, x, P.d + 1);
    let ia = a.x + a.y * P.w;
    let ib = b.x + b.y * P.w;
    let pa = rgb_d[p + ia];
    let pb = rgb_d[p + ib];
    let g = rgb_d[p].y;

    if (a.x + b.x != 0 || a.y + b.y != 0) {
        let gg = 3.0 * g - 2.0 * pa.y - pb.y;
        rgb_d[p].x = (gg + 2.0 * pa.x + pb.x) / 3.0;
        rgb_d[p].z = (gg + 2.0 * pa.z + pb.z) / 3.0;
    } else {
        let gg = 2.0 * g - pa.y - pb.y;
        rgb_d[p].x = (gg + pa.x + pb.x) / 2.0;
        rgb_d[p].z = (gg + pa.z + pb.z) / 2.0;
    }
}

// xtrans.c:412-425 (pad 8 at one pass). Interleaved like the .cl instead of the
// C's three planes: the derivative reads one channel at a fixed offset, so the
// layout does not enter the arithmetic.
@compute @workgroup_size(16, 16)
fn convert_yuv(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    let px = rgb_d[p];
    let luma = 0.2627 * px.x + 0.6780 * px.y + 0.0593 * px.z;
    aux[p] = vec4<f32>(luma, (px.z - luma) * 0.56433, (px.x - luma) * 0.67815, 0.0);
}

// xtrans.c:431-440 (pad 9 at one pass).
@compute @workgroup_size(16, 16)
fn differentiate(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    // xtrans.c:56 dir[4], on the band stride.
    var f = 1;
    switch (P.d & 3) {
        case 0: {
            f = 1;
        }
        case 1: {
            f = P.w;
        }
        case 2: {
            f = P.w + 1;
        }
        default: {
            f = P.w - 1;
        }
    }
    let c = aux[p];
    let up = aux[p + f];
    let dn = aux[p - f];
    drv[p] = sqrf(2.0 * c.x - up.x - dn.x)
        + sqrf(2.0 * c.y - up.y - dn.y)
        + sqrf(2.0 * c.z - up.z - dn.z);
}

// xtrans.c:449-451 split into the .cl's running minimum (`d == 0` seeds it).
@compute @workgroup_size(16, 16)
fn homo_threshold(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    let deriv = drv[p];
    var tr = FLT_MAX;
    if (P.d != 0) {
        tr = thresh[p];
    }
    if (tr > deriv) {
        tr = deriv;
    }
    thresh[p] = tr;
}

// xtrans.c:452-456. The 3x3 count never exceeds 9 and the 5x5 sum below never
// exceeds 225, so the C's uint8 accumulators and these u32 ones agree without a
// wrap to reproduce; WGSL has no 8-bit scalar, and packing four counts per word
// would put a read-modify-write across the invocations that own them.
@compute @workgroup_size(16, 16)
fn homo_set(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    let tr = 8.0 * thresh[p];
    var acc = 0u;
    for (var v = -1; v <= 1; v = v + 1) {
        for (var hh = -1; hh <= 1; hh = hh + 1) {
            if (drv[p + v * P.w + hh] <= tr) {
                acc = acc + 1u;
            }
        }
    }
    homo[p] = acc;
}

// xtrans.c:459-476, whose rolling column sums are this 5x5 window.
@compute @workgroup_size(16, 16)
fn homo_sum(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    var acc = 0u;
    for (var v = -2; v <= 2; v = v + 1) {
        for (var hh = -2; hh <= 2; hh = hh + 1) {
            acc = acc + homo[p + v * P.w + hh];
        }
    }
    homosum[p] = acc;
}

// xtrans.c:483-487 (the running maximum) and :488 (the 1/8 relief), split as in
// the .cl because the maximum spans the directions and the relief does not.
@compute @workgroup_size(16, 16)
fn homo_max(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    let hm = homosum[p];
    var hmax = 0u;
    if (P.d != 0) {
        hmax = maxval[p];
    }
    if (hmax < hm) {
        hmax = hm;
    }
    maxval[p] = hmax;
}

@compute @workgroup_size(16, 16)
fn homo_max_corr(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    let hmax = maxval[p];
    maxval[p] = hmax - (hmax >> 3u);
}

@compute @workgroup_size(16, 16)
fn accu_zero(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    frame[(y + P.y0) * P.w + x] = vec4<f32>(0.0, 0.0, 0.0, 0.0);
}

// xtrans.c:497-505. Accumulated in place: with storage buffers the read and the
// write are the same invocation's, so the .cl's ping-pong image pair (and its
// second full-frame buffer) has nothing left to buy.
@compute @workgroup_size(16, 16)
fn accu(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let p = y * P.w + x;
    if (homosum[p] < maxval[p]) {
        return;
    }
    let gp = (y + P.y0) * P.w + x;
    var add = rgb_d[p];
    add.w = 1.0;
    frame[gp] = frame[gp] + add;
}

// xtrans.c:506-507.
@compute @workgroup_size(16, 16)
fn accu_final(@builtin(global_invocation_id) gid: vec3<u32>) {
    let x = i32(gid.x);
    let y = i32(gid.y);
    if (outside(x, y)) {
        return;
    }
    let gp = (y + P.y0) * P.w + x;
    let px = frame[gp];
    let avg = px.xyz / px.w;
    frame[gp] = vec4<f32>(max(avg, vec3<f32>(0.0, 0.0, 0.0)), 1.0);
}
