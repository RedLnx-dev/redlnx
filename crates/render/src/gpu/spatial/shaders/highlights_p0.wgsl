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
// Kernels of the pre-demosaic OPPOSED highlight rebuild, mirroring
// `operators::highlights` primitive by primitive (darktable
// src/iop/hlreconstruct/{opposed,segbased}.c, GPL-3.0-or-later, re-implemented
// as original AGPL-3.0 code). The CPU operator is the reference.
//
// The chroma estimate is a float reduction and float addition is not
// associative, so its order is part of the result. `row_reduce` keeps the CPU's
// order inside a row and `chroma_fold` replays the rows in index order: the only
// re-association against the CPU sits at the row boundaries.
//
// WGSL has no cbrt. `opposed_cbrt` is a seeded Newton refinement because the
// rebuild cubes its result: `pow(x, 1.0/3.0)` carries three times its own error
// into the output.

struct Params {
    w: u32,
    h: u32,
    mw: u32,
    mh: u32,
    msize: u32,
    pw: u32,
    ph: u32,
    tiles_x: u32,
    tiles_y: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    gnorm: vec4<f32>,
    clips: vec4<f32>,
    correction: vec4<f32>,
    chroma_min_count: f32,
    pad3: f32,
    pad4: f32,
    pad5: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> cfa_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> wb: array<f32>;
@group(0) @binding(3) var<storage, read_write> nat: array<f32>;
@group(0) @binding(4) var<storage, read_write> mask: array<u32>;
@group(0) @binding(5) var<storage, read_write> dilated: array<u32>;
// The chroma deltas until the fold, then the rebuilt plane `neutral` reads.
@group(0) @binding(6) var<storage, read_write> delta: array<f32>;
@group(0) @binding(7) var<storage, read_write> row_acc: array<f32>;
@group(0) @binding(8) var<storage, read_write> stats: array<f32>;
@group(0) @binding(9) var<storage, read> pattern: array<u32>;
@group(0) @binding(10) var<storage, read_write> plane_out: array<f32>;
@group(0) @binding(11) var<storage, read_write> partial: array<f32>;
@group(0) @binding(12) var<storage, read_write> clipped: atomic<u32>;
@group(0) @binding(13) var<storage, read_write> rgba: array<vec4<f32>>;

var<workgroup> tile: array<f32, 256>;

const CHROMA: u32 = 0u;
const HEADROOM: u32 = 3u;
const F32_MAX: f32 = 3.4028235e38;

fn colour_at(row: i32, col: i32) -> i32 {
    let r = u32(row) % P.ph;
    let c = u32(col) % P.pw;
    return i32(pattern[r * P.pw + c]);
}

/// `RawLinearFrame::set_raw_value` runs every write through this, and
/// `demosaic::input::active_cfa` runs the read back through it again.
fn clean(v: f32) -> f32 {
    if (v == v && abs(v) <= F32_MAX) {
        return clamp(v, 0.0, 1.0);
    }
    return 0.0;
}

/// Newton refinement of the classic exponent-third seed. Callers pass
/// non-negative finite values only — the sums it feeds on are `max(0)`.
fn opposed_cbrt(x: f32) -> f32 {
    if (x <= 0.0) {
        return 0.0;
    }
    var t = bitcast<f32>(bitcast<u32>(x) / 3u + 0x2a5137a0u);
    t = t - (t - x / (t * t)) / 3.0;
    t = t - (t - x / (t * t)) / 3.0;
    t = t - (t - x / (t * t)) / 3.0;
    return t;
}

/// `highlights::calc_cfa_opposed_refavg`. The window stops at `height-1` /
/// `width-1`: darktable never reads the last row or column, and the port lands
/// on its oracle only because of that.
fn refavg(row: i32, col: i32) -> f32 {
    let colour = colour_at(row, col);
    let y0 = max(row - 1, 0);
    let x0 = max(col - 1, 0);
    let y1 = min(row + 2, i32(P.h) - 1);
    let x1 = min(col + 2, i32(P.w) - 1);
    var sums = array<f32, 3>(0.0, 0.0, 0.0);
    var counts = array<f32, 3>(0.0, 0.0, 0.0);
    for (var yy = y0; yy < y1; yy = yy + 1) {
        for (var xx = x0; xx < x1; xx = xx + 1) {
            let c = colour_at(yy, xx);
            sums[c] = sums[c] + max(wb[u32(yy) * P.w + u32(xx)], 0.0);
            counts[c] = counts[c] + 1.0;
        }
    }
    var corr = array<f32, 3>(P.correction.x, P.correction.y, P.correction.z);
    var mean = array<f32, 3>(0.0, 0.0, 0.0);
    for (var c = 0; c < 3; c = c + 1) {
        if (counts[c] > 0.0) {
            mean[c] = opposed_cbrt(max(corr[c] * sums[c] / counts[c], 0.0));
        }
    }
    var opposed = 0.0;
    if (colour == 0) {
        opposed = 0.5 * (mean[1] + mean[2]);
    } else if (colour == 1) {
        opposed = 0.5 * (mean[0] + mean[2]);
    } else {
        opposed = 0.5 * (mean[0] + mean[1]);
    }
    return opposed * opposed * opposed;
}

fn chroma_candidate(row: u32, col: u32, colour: i32, v: f32) -> bool {
    var clips = array<f32, 3>(P.clips.x, P.clips.y, P.clips.z);
    let clip = clips[colour];
    if (!(v < clip && v > 0.2 * clip)) {
        return false;
    }
    let mdx = min((row / 3u) * P.mw + (col / 3u), P.msize - 1u);
    return dilated[u32(colour) * P.msize + mdx] != 0u;
}

/// Camera-native CFA -> the white-balanced space OPPOSED works in.
@compute @workgroup_size(16, 16)
fn wb_up(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    var gnorm = array<f32, 3>(P.gnorm.x, P.gnorm.y, P.gnorm.z);
    let colour = colour_at(i32(gid.y), i32(gid.x));
    wb[idx] = max(cfa_in[idx], 0.0) * gnorm[colour];
}

/// Per-channel clip mask at superpixel (3x3) resolution. darktable skips the
/// trailing partial superpixel row and column; those cells stay clear.
@compute @workgroup_size(16, 16)
fn clip_mask(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.mw || gid.y >= P.mh) {
        return;
    }
    let cell = gid.y * P.mw + gid.x;
    var hit = array<u32, 3>(0u, 0u, 0u);
    var hits = 0u;
    if (gid.y + 1u < P.mh && gid.x + 1u < P.mw) {
        var clips = array<f32, 3>(P.clips.x, P.clips.y, P.clips.z);
        for (var y = 0u; y < 3u; y = y + 1u) {
            for (var x = 0u; x < 3u; x = x + 1u) {
                let row = 3u * gid.y + y;
                let col = 3u * gid.x + x;
                if (row >= P.h || col >= P.w) {
                    continue;
                }
                let colour = colour_at(i32(row), i32(col));
                if (wb[row * P.w + col] >= clips[colour]) {
                    hit[colour] = 1u;
                    hits = hits + 1u;
                }
            }
        }
    }
    for (var c = 0u; c < 3u; c = c + 1u) {
        mask[c * P.msize + cell] = hit[c];
    }
    if (hits > 0u) {
        atomicAdd(&clipped, hits);
    }
}

/// darktable `_mask_dilated`: octagonal radius-3 element (7x7 minus its four
/// far corners). Border cells keep the undilated value.
fn mask_dilated(base: u32, row: i32, col: i32) -> u32 {
    let mw = i32(P.mw);
    for (var dr = -2; dr <= 2; dr = dr + 1) {
        for (var dc = -3; dc <= 3; dc = dc + 1) {
            if (mask[base + u32((row + dr) * mw + (col + dc))] != 0u) {
                return 1u;
            }
        }
    }
    for (var k = 0; k < 2; k = k + 1) {
        let dr: i32 = select(3, -3, k == 0);
        for (var dc = -2; dc <= 2; dc = dc + 1) {
            if (mask[base + u32((row + dr) * mw + (col + dc))] != 0u) {
                return 1u;
            }
        }
    }
    return 0u;
}

@compute @workgroup_size(16, 16)
fn dilate(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.mw || gid.y >= P.mh) {
        return;
    }
    let cell = gid.y * P.mw + gid.x;
    let safe = gid.x >= 3u && gid.y >= 3u && gid.x + 4u < P.mw && gid.y + 4u < P.mh;
    for (var c = 0u; c < 3u; c = c + 1u) {
        let base = c * P.msize;
        if (safe) {
            dilated[base + cell] = mask_dilated(base, i32(gid.y), i32(gid.x));
        } else {
            dilated[base + cell] = mask[base + cell];
        }
    }
}

/// The expensive half of the chroma estimate — one `refavg` window per
/// qualifying photosite — kept fully parallel. `row_reduce` re-tests the
/// predicate instead of reading a validity plane.
@compute @workgroup_size(16, 16)
fn chroma_delta(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    let colour = colour_at(i32(gid.y), i32(gid.x));
    let v = wb[idx];
    if (chroma_candidate(gid.y, gid.x, colour, v)) {
        delta[idx] = v - refavg(i32(gid.y), i32(gid.x));
    }
}

/// One thread per image row, walking its columns in order: the CPU's per-row
/// accumulation, addition for addition.
@compute @workgroup_size(16, 1)
fn row_reduce(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = gid.x;
    if (row >= P.h) {
        return;
    }
    var sums = array<f32, 3>(0.0, 0.0, 0.0);
    var counts = array<f32, 3>(0.0, 0.0, 0.0);
    for (var col = 0u; col < P.w; col = col + 1u) {
        let idx = row * P.w + col;
        let colour = colour_at(i32(row), i32(col));
        if (chroma_candidate(row, col, colour, wb[idx])) {
            sums[colour] = sums[colour] + delta[idx];
            counts[colour] = counts[colour] + 1.0;
        }
    }
    for (var c = 0u; c < 3u; c = c + 1u) {
        row_acc[row * 6u + c] = sums[c];
        row_acc[row * 6u + 3u + c] = counts[c];
    }
}

/// Rows folded in index order, one lane: the CPU's outer loop.
@compute @workgroup_size(1, 1)
fn chroma_fold() {
    var sums = array<f32, 3>(0.0, 0.0, 0.0);
    var counts = array<f32, 3>(0.0, 0.0, 0.0);
    for (var row = 0u; row < P.h; row = row + 1u) {
        for (var c = 0u; c < 3u; c = c + 1u) {
            sums[c] = sums[c] + row_acc[row * 6u + c];
            counts[c] = counts[c] + row_acc[row * 6u + 3u + c];
        }
    }
    for (var c = 0u; c < 3u; c = c + 1u) {
        var chroma = 0.0;
        if (counts[c] > P.chroma_min_count) {
            chroma = sums[c] / counts[c];
        }
        stats[CHROMA + c] = chroma;
    }
}

/// `MAX(inval, refavg + chrominance[color])` on the clipped photosites, kept in
/// the white-balanced space: `neutral` reads a site's rebuilt neighbours before
/// the plane goes back down.
@compute @workgroup_size(16, 16)
fn rebuild(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    let colour = colour_at(i32(gid.y), i32(gid.x));
    var clips = array<f32, 3>(P.clips.x, P.clips.y, P.clips.z);
    let v = wb[idx];
    var out = v;
    if (v >= clips[colour]) {
        out = max(refavg(i32(gid.y), i32(gid.x)) + stats[CHROMA + u32(colour)], v);
    }
    delta[idx] = out;
}

/// `highlights::neutral_membership`.
fn membership(v: f32, colour: i32) -> f32 {
    var clips = array<f32, 3>(P.clips.x, P.clips.y, P.clips.z);
    if (v >= clips[colour]) {
        return 1.0;
    }
    var floors = array<f32, 3>(
        max(P.clips.y, P.clips.z),
        max(P.clips.x, P.clips.z),
        max(P.clips.x, P.clips.y),
    );
    return clamp(2.0 * v / floors[colour] - 1.0, 0.0, 1.0);
}

/// `highlights::neutralised_cfa_site`, then straight down to camera-native:
/// the division the CPU applies to its result.
@compute @workgroup_size(16, 16)
fn neutral(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    let row = i32(gid.y);
    let col = i32(gid.x);
    let colour = colour_at(row, col);
    var clips = array<f32, 3>(P.clips.x, P.clips.y, P.clips.z);
    var gnorm = array<f32, 3>(P.gnorm.x, P.gnorm.y, P.gnorm.z);
    var out = delta[idx];
    let own = membership(wb[idx], colour);
    if (own > 0.0) {
        var members = array<f32, 3>(0.0, 0.0, 0.0);
        var survivors = array<f32, 3>(0.0, 0.0, 0.0);
        var sums = array<f32, 3>(0.0, 0.0, 0.0);
        var best = array<f32, 3>(0.0, 0.0, 0.0);
        let y1 = min(row + 2, i32(P.h) - 1);
        let x1 = min(col + 2, i32(P.w) - 1);
        for (var yy = max(row - 2, 0); yy <= y1; yy = yy + 1) {
            for (var xx = max(col - 2, 0); xx <= x1; xx = xx + 1) {
                let c = colour_at(yy, xx);
                let at = u32(yy) * P.w + u32(xx);
                let v = wb[at];
                let member = membership(v, c);
                members[c] = members[c] + member;
                sums[c] = sums[c] + member * delta[at];
                if (v < clips[c]) {
                    survivors[c] = survivors[c] + member;
                }
                best[c] = max(best[c], member);
            }
        }
        let evidence = min(min(best[0], best[1]), min(best[2], own));
        if (evidence > 0.0) {
            let surviving = survivors[0] / members[0] + survivors[1] / members[1]
                + survivors[2] / members[2];
            let weight = clamp(2.0 - surviving, 0.0, 1.0) * evidence;
            var mean = array<f32, 3>(
                sums[0] / members[0],
                sums[1] / members[1],
                sums[2] / members[2],
            );
            let luminance = 0.25 * mean[0] + 0.5 * mean[1] + 0.25 * mean[2];
            out = out + weight * (luminance - mean[colour]);
        }
    }
    nat[idx] = out / gnorm[colour];
}

/// Fixed 256-lane tree over `tile`, unrolled so every barrier sits in uniform
/// control flow. `max` is exact and order-free, so the tree and the CPU's rayon
/// reduce land on the same float.
fn reduce_tile_max(lid: u32) -> f32 {
    workgroupBarrier();
    if (lid < 128u) { tile[lid] = max(tile[lid], tile[lid + 128u]); }
    workgroupBarrier();
    if (lid < 64u) { tile[lid] = max(tile[lid], tile[lid + 64u]); }
    workgroupBarrier();
    if (lid < 32u) { tile[lid] = max(tile[lid], tile[lid + 32u]); }
    workgroupBarrier();
    if (lid < 16u) { tile[lid] = max(tile[lid], tile[lid + 16u]); }
    workgroupBarrier();
    if (lid < 8u) { tile[lid] = max(tile[lid], tile[lid + 8u]); }
    workgroupBarrier();
    if (lid < 4u) { tile[lid] = max(tile[lid], tile[lid + 4u]); }
    workgroupBarrier();
    if (lid < 2u) { tile[lid] = max(tile[lid], tile[lid + 2u]); }
    workgroupBarrier();
    if (lid < 1u) { tile[lid] = max(tile[lid], tile[lid + 1u]); }
    workgroupBarrier();
    return tile[0];
}

@compute @workgroup_size(16, 16)
fn headroom_tile(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    var v = 1.0;
    if (gid.x < P.w && gid.y < P.h) {
        v = nat[gid.y * P.w + gid.x];
    }
    tile[lid] = v;
    let m = reduce_tile_max(lid);
    if (lid == 0u) {
        partial[wid.y * P.tiles_x + wid.x] = m;
    }
}

/// With nothing clipped the CPU returns before it ever scales, and `1.0` is
/// what reproduces that.
@compute @workgroup_size(16, 16)
fn headroom_final(@builtin(local_invocation_index) lid: u32) {
    let count = P.tiles_x * P.tiles_y;
    var m = 1.0;
    var i = lid;
    loop {
        if (i >= count) {
            break;
        }
        m = max(m, partial[i]);
        i = i + 256u;
    }
    tile[lid] = m;
    let top = reduce_tile_max(lid);
    if (lid == 0u) {
        stats[HEADROOM] = select(1.0, max(1.0, top), atomicLoad(&clipped) != 0u);
    }
}

/// Nothing clipped means the CPU never wrote the plane: the uploaded values go
/// through untouched, which is what keeps that case byte-identical.
@compute @workgroup_size(16, 16)
fn scale(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    if (atomicLoad(&clipped) == 0u) {
        plane_out[idx] = cfa_in[idx];
        return;
    }
    plane_out[idx] = clean(nat[idx] * (1.0 / stats[HEADROOM]));
}

/// The row the CPU runs on the demosaiced camera-RGB before the colour matrix.
@compute @workgroup_size(16, 16)
fn frame_headroom(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    let headroom = stats[HEADROOM];
    let px = rgba[idx];
    rgba[idx] = vec4<f32>(px.xyz * headroom, px.w);
}
