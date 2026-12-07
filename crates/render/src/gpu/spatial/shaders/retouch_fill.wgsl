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
// Content-aware fill of a Remove spot, on a window around it. Patch-based
// completion after A. Newson, A. Almansa, Y. Gousseau, P. Pérez, Non-Local
// Patch-Based Image Inpainting (IPOL 2017): coarse to fine, a nearest
// neighbour field of 7x7 patches found by PatchMatch (C. Barnes et al. 2009,
// here propagated in jumps so every pixel steps at once), alternating with a
// similarity-weighted vote of the matches (Y. Wexler et al. 2007). The patch
// distance carries two texture features (the local mean of |dx| and |dy|), so
// a smooth guess does not draw smooth sources; the coarsest level starts from
// its edge inwards; the finest copies each pixel from the best patch covering
// it, keeping the grain. Every pixel's randomness is a hash of its position
// and the step: the fill is deterministic.

struct Fill {
    // xy = the level's width and height, z = the patch radius, w = the step
    // (jump length, ring, iteration seed).
    dims: vec4<u32>,
    // xy = the coarser level's size; zw = the frame buffer's size.
    other: vec4<u32>,
    // xy = the window's canvas origin, zw = the frame buffer's canvas origin.
    place: vec4<u32>,
    // xy = the patch (the spot's buffers) in the window, zw = its size.
    spot_rect: vec4<u32>,
    // x = the feature weight, y = the feature box radius, z = seed, w = flags.
    controls: vec4<f32>,
};

@group(0) @binding(0) var<uniform> F: Fill;

const BIG: f32 = 3.0e38;
const NONE: i32 = -1;

fn hash(a: u32, b: u32, c: u32) -> u32 {
    var h = a * 747796405u + b * 2891336453u + c * 277803737u + bitcast<u32>(F.controls.z);
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = (h ^ (h >> 13u)) * 3266489917u;
    return h ^ (h >> 16u);
}

fn level_index(x: i32, y: i32) -> u32 {
    return u32(y) * F.dims.x + u32(x);
}

fn inside(x: i32, y: i32) -> bool {
    return x >= 0 && y >= 0 && x < i32(F.dims.x) && y < i32(F.dims.y);
}

// ---- level 0 from the frame ------------------------------------------------

@group(0) @binding(1) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> patch_mask: array<f32>;
@group(0) @binding(3) var<storage, read_write> colour0: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read_write> hole0: array<f32>;

fn frame_at(x: u32, y: u32) -> vec4<f32> {
    let bx = clamp(i32(x) - i32(F.place.z), 0, i32(F.other.z) - 1);
    let by = clamp(i32(y) - i32(F.place.w), 0, i32(F.other.w) - 1);
    return frame[u32(by) * F.other.z + u32(bx)];
}

// The window's pixels; the hole is the spot's coverage grown by two pixels,
// so the seam's membrane finds filled pixels on its border.
@compute @workgroup_size(16, 16)
fn load(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    colour0[i] = vec4<f32>(frame_at(F.place.x + gid.x, F.place.y + gid.y).xyz, 0.0);
    var hole = 0.0;
    for (var dy = -2; dy <= 2; dy += 1) {
        for (var dx = -2; dx <= 2; dx += 1) {
            let px = i32(gid.x) + dx - i32(F.spot_rect.x);
            let py = i32(gid.y) + dy - i32(F.spot_rect.y);
            if (px >= 0 && py >= 0 && px < i32(F.spot_rect.z) && py < i32(F.spot_rect.w)
                && patch_mask[u32(py) * F.spot_rect.z + u32(px)] > 0.0) {
                hole = 1.0;
            }
        }
    }
    hole0[i] = hole;
}

// ---- texture features --------------------------------------------------------

@group(0) @binding(5) var<storage, read> feature_colour: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> feature_hole: array<f32>;
@group(0) @binding(7) var<storage, read_write> feature_sums: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read_write> features: array<vec2<f32>>;

fn luma(c: vec4<f32>) -> f32 {
    return (c.x + c.y + c.z) / 3.0;
}

// |dx| and |dy| between known pixels, summed along the row over the box,
// with how many were defined.
@compute @workgroup_size(16, 16)
fn feature_rows(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let radius = i32(F.controls.y);
    var sums = vec4<f32>(0.0);
    for (var dx = -radius; dx <= radius; dx += 1) {
        let x = i32(gid.x) + dx;
        let y = i32(gid.y);
        if (!inside(x, y)) { continue; }
        let i = level_index(x, y);
        if (feature_hole[i] > 0.0) { continue; }
        if (inside(x + 1, y) && feature_hole[i + 1u] <= 0.0) {
            sums.x += abs(luma(feature_colour[i + 1u]) - luma(feature_colour[i]));
            sums.z += 1.0;
        }
        if (inside(x, y + 1) && feature_hole[i + F.dims.x] <= 0.0) {
            sums.y += abs(luma(feature_colour[i + F.dims.x]) - luma(feature_colour[i]));
            sums.w += 1.0;
        }
    }
    feature_sums[gid.y * F.dims.x + gid.x] = sums;
}

// The column pass of the box: the mean of each derivative where defined,
// scaled by the feature weight; zero in the hole, which the fill completes.
@compute @workgroup_size(16, 16)
fn feature_columns(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    if (feature_hole[i] > 0.0) {
        features[i] = vec2<f32>(0.0);
        return;
    }
    let radius = i32(F.controls.y);
    var sums = vec4<f32>(0.0);
    for (var dy = -radius; dy <= radius; dy += 1) {
        let y = i32(gid.y) + dy;
        if (!inside(i32(gid.x), y)) { continue; }
        sums += feature_sums[level_index(i32(gid.x), y)];
    }
    features[i] = vec2<f32>(sums.x / max(sums.z, 1.0), sums.y / max(sums.w, 1.0)) * F.controls.x;
}

// ---- the next coarser level -------------------------------------------------

@group(0) @binding(9) var<storage, read> fine_colour: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read> fine_features: array<vec2<f32>>;
@group(0) @binding(11) var<storage, read> fine_hole: array<f32>;
@group(0) @binding(12) var<storage, read_write> coarse_colour: array<vec4<f32>>;
@group(0) @binding(13) var<storage, read_write> coarse_features: array<vec2<f32>>;
@group(0) @binding(14) var<storage, read_write> coarse_hole: array<f32>;

// Colour from a 3x3 Gaussian over the known pixels, features by nearest
// sample (a blur would erase them), a hole where any of the four is one.
// `dims` is the coarse level, `other.xy` the fine one.
@compute @workgroup_size(16, 16)
fn downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let fw = i32(F.other.x);
    let fh = i32(F.other.y);
    let fx = i32(gid.x) * 2;
    let fy = i32(gid.y) * 2;
    var hole = 0.0;
    for (var dy = 0; dy < 2; dy += 1) {
        for (var dx = 0; dx < 2; dx += 1) {
            let x = fx + dx;
            let y = fy + dy;
            if (x < fw && y < fh && fine_hole[u32(y * fw + x)] > 0.0) { hole = 1.0; }
        }
    }
    var colour = vec4<f32>(0.0);
    var weight = 0.0;
    let k = array<f32, 3>(0.6412, 0.8007, 0.6412);
    for (var dy = -1; dy <= 1; dy += 1) {
        for (var dx = -1; dx <= 1; dx += 1) {
            let x = fx + dx;
            let y = fy + dy;
            if (x < 0 || y < 0 || x >= fw || y >= fh) { continue; }
            let i = u32(y * fw + x);
            if (fine_hole[i] > 0.0) { continue; }
            let w = k[dx + 1] * k[dy + 1];
            colour += fine_colour[i] * w;
            weight += w;
        }
    }
    let i = gid.y * F.dims.x + gid.x;
    coarse_colour[i] = select(vec4<f32>(0.0), colour / weight, weight > 0.0);
    coarse_features[i] = fine_features[u32(min(fy, fh - 1) * fw + min(fx, fw - 1))];
    coarse_hole[i] = hole;
}

// ---- the level's patches ------------------------------------------------------

@group(0) @binding(15) var<storage, read_write> colour: array<vec4<f32>>;
@group(0) @binding(16) var<storage, read_write> feature: array<vec2<f32>>;
@group(0) @binding(17) var<storage, read> hole: array<f32>;
// x: a valid source (the whole patch known), y: a target (its patch meets the
// hole), z: filled (known, or reached by the onion peel).
@group(0) @binding(18) var<storage, read_write> role: array<vec4<u32>>;
@group(0) @binding(19) var<storage, read_write> nnf: array<vec2<i32>>;
@group(0) @binding(20) var<storage, read_write> cost: array<f32>;
@group(0) @binding(21) var<storage, read_write> nnf_out: array<vec2<i32>>;
@group(0) @binding(22) var<storage, read_write> cost_out: array<f32>;

fn r() -> i32 { return i32(F.dims.z); }

@compute @workgroup_size(16, 16)
fn roles(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    var valid = 1u;
    var is_target = 0u;
    for (var dy = -r(); dy <= r(); dy += 1) {
        for (var dx = -r(); dx <= r(); dx += 1) {
            if (!inside(x + dx, y + dy)) { valid = 0u; continue; }
            if (hole[level_index(x + dx, y + dy)] > 0.0) { valid = 0u; is_target = 1u; }
        }
    }
    let i = level_index(x, y);
    role[i] = vec4<u32>(valid, is_target, select(1u, 0u, hole[i] > 0.0), 0u);
    nnf[i] = vec2<i32>(NONE);
    cost[i] = BIG;
}

fn valid_source(s: vec2<i32>) -> bool {
    return inside(s.x, s.y) && role[level_index(s.x, s.y)].x == 1u;
}

// The squared distance per sample of the target patch at `t` and the source
// patch at `s`, colour and features; `known_only` counts only filled target
// pixels (the onion peel). Gives up past `limit`.
fn distance(t: vec2<i32>, s: vec2<i32>, known_only: bool, limit: f32) -> f32 {
    var sum = 0.0;
    var n = 0.0;
    for (var dy = -r(); dy <= r(); dy += 1) {
        for (var dx = -r(); dx <= r(); dx += 1) {
            let tx = t.x + dx;
            let ty = t.y + dy;
            if (!inside(tx, ty)) { continue; }
            let ti = level_index(tx, ty);
            if (known_only && role[ti].z == 0u) { continue; }
            let si = level_index(s.x + dx, s.y + dy);
            let dc = colour[ti].xyz - colour[si].xyz;
            let df = feature[ti] - feature[si];
            sum += dot(dc, dc) + dot(df, df);
            n += 5.0;
        }
        // At most 245 samples: past this the mean can only be above `limit`.
        if (sum > limit * 245.0) { return BIG; }
    }
    if (n == 0.0) { return BIG; }
    return sum / n;
}

// One ring of the onion peel at the coarsest level: every unfilled hole pixel
// next to a filled one takes the centre of the source patch that best matches
// its filled pixels, searched over every valid source.
@compute @workgroup_size(16, 16)
fn peel(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    nnf_out[i] = vec2<i32>(NONE);
    if (role[i].z == 1u) { return; }
    var front = false;
    for (var dy = -1; dy <= 1; dy += 1) {
        for (var dx = -1; dx <= 1; dx += 1) {
            if (inside(x + dx, y + dy) && role[level_index(x + dx, y + dy)].z == 1u) { front = true; }
        }
    }
    if (!front) { return; }
    let t = vec2<i32>(x, y);
    var best = vec2<i32>(NONE);
    var best_cost = BIG;
    if (F.controls.w < 0.5) {
        for (var sy = 0; sy < i32(F.dims.y); sy += 1) {
            for (var sx = 0; sx < i32(F.dims.x); sx += 1) {
                if (role[level_index(sx, sy)].x != 1u) { continue; }
                let d = distance(t, vec2<i32>(sx, sy), true, best_cost);
                if (d < best_cost) {
                    best_cost = d;
                    best = vec2<i32>(sx, sy);
                }
            }
        }
    } else {
        // A level too large to search whole (a thread walks every source):
        // where the filled neighbours took theirs, shifted, then sources at
        // random; the matching that follows refines them.
        for (var dy = -1; dy <= 1; dy += 1) {
            for (var dx = -1; dx <= 1; dx += 1) {
                if (!inside(x + dx, y + dy)) { continue; }
                let m = nnf[level_index(x + dx, y + dy)];
                let candidate = m - vec2<i32>(dx, dy);
                if (m.x == NONE || !valid_source(candidate)) { continue; }
                let d = distance(t, candidate, true, best_cost);
                if (d < best_cost) {
                    best_cost = d;
                    best = candidate;
                }
            }
        }
        for (var k = 0u; k < 128u; k += 1u) {
            let candidate = random_source(x, y, k + 2u);
            if (candidate.x == NONE) { continue; }
            let d = distance(t, candidate, true, best_cost);
            if (d < best_cost) {
                best_cost = d;
                best = candidate;
            }
        }
    }
    nnf_out[i] = best;
}

// The ring found by `peel` takes its sources' pixels and counts as filled.
@compute @workgroup_size(16, 16)
fn peel_commit(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    let s = nnf_out[i];
    if (s.x == NONE) { return; }
    let si = level_index(s.x, s.y);
    colour[i] = colour[si];
    feature[i] = feature[si];
    role[i].z = 1u;
    nnf[i] = s;
}

// A valid source picked by hashing, for a target without a match.
fn random_source(x: i32, y: i32, salt: u32) -> vec2<i32> {
    for (var k = 0u; k < 32u; k += 1u) {
        let h = hash(u32(x) + 7919u * salt, u32(y), k + F.dims.w * 131u);
        let s = vec2<i32>(i32(h % F.dims.x), i32((h / F.dims.x) % F.dims.y));
        if (valid_source(s)) { return s; }
    }
    return vec2<i32>(NONE);
}

// Every target without a valid match gets a random one, and its cost.
@compute @workgroup_size(16, 16)
fn seed_field(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    if (role[i].y == 0u) { return; }
    var s = nnf[i];
    if (!valid_source(s)) { s = random_source(x, y, 1u); }
    nnf[i] = s;
    cost[i] = select(BIG, distance(vec2<i32>(x, y), s, false, BIG), s.x != NONE);
}

// The coarser level's field, its displacements doubled, for this level's
// targets; a match that falls off a valid source is replaced at random.
@group(0) @binding(23) var<storage, read> coarse_nnf: array<vec2<i32>>;

@compute @workgroup_size(16, 16)
fn upsample_field(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    if (role[i].y == 0u) { return; }
    let cx = min(x / 2, i32(F.other.x) - 1);
    let cy = min(y / 2, i32(F.other.y) - 1);
    let c = coarse_nnf[u32(cy) * F.other.x + u32(cx)];
    var s = vec2<i32>(NONE);
    if (c.x != NONE) {
        let offset = c - vec2<i32>(cx, cy);
        let candidate = vec2<i32>(x, y) + offset * 2;
        if (valid_source(candidate)) { s = candidate; }
    }
    nnf[i] = s;
}

// One PatchMatch step: the matches `F.dims.w` pixels away in the four
// directions, shifted back, then a random search in windows halving from
// the level's size around the best.
@compute @workgroup_size(16, 16)
fn match_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    nnf_out[i] = nnf[i];
    cost_out[i] = cost[i];
    if (role[i].y == 0u) { return; }
    let t = vec2<i32>(x, y);
    var best = nnf[i];
    var best_cost = cost[i];
    let jump = i32(F.dims.w);
    let around = array<vec2<i32>, 4>(vec2<i32>(-jump, 0), vec2<i32>(jump, 0), vec2<i32>(0, -jump), vec2<i32>(0, jump));
    for (var k = 0; k < 4; k += 1) {
        let q = t + around[k];
        if (!inside(q.x, q.y)) { continue; }
        let m = nnf[level_index(q.x, q.y)];
        if (m.x == NONE) { continue; }
        let candidate = m - around[k];
        if (!valid_source(candidate) || all(candidate == best)) { continue; }
        let d = distance(t, candidate, false, best_cost);
        if (d < best_cost) {
            best_cost = d;
            best = candidate;
        }
    }
    var radius = i32(max(F.dims.x, F.dims.y));
    var tries = 0u;
    loop {
        if (radius < 1) { break; }
        let h = hash(u32(x), u32(y), tries * 977u + F.dims.w * 31u + u32(F.controls.w));
        let centre = select(t, best, best.x != NONE);
        let candidate = centre + vec2<i32>(i32(h % u32(2 * radius + 1)) - radius, i32((h >> 16u) % u32(2 * radius + 1)) - radius);
        if (valid_source(candidate) && !all(candidate == best)) {
            let d = distance(t, candidate, false, best_cost);
            if (d < best_cost) {
                best_cost = d;
                best = candidate;
            }
        }
        radius = radius / 2;
        tries += 1u;
    }
    nnf_out[i] = best;
    cost_out[i] = best_cost;
}

// The costs of the current matches, after the hole changed.
@compute @workgroup_size(16, 16)
fn refresh_costs(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    if (role[i].y == 0u) { return; }
    let s = nnf[i];
    cost[i] = select(BIG, distance(vec2<i32>(i32(gid.x), i32(gid.y)), s, false, BIG), s.x != NONE);
}

// Every hole pixel, re-estimated from the matches of the patches covering it:
// a similarity-weighted vote (weights from each cost against the mean cost
// of those patches; equal with flag 1). Sources are known pixels, so the vote
// writes the hole in place.
@compute @workgroup_size(16, 16)
fn vote(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    if (hole[i] <= 0.0) { return; }
    let mode = u32(F.controls.w);
    var mean = 0.0;
    var count = 0.0;
    for (var dy = -r(); dy <= r(); dy += 1) {
        for (var dx = -r(); dx <= r(); dx += 1) {
            let tx = x + dx;
            let ty = y + dy;
            if (!inside(tx, ty)) { continue; }
            let ti = level_index(tx, ty);
            let m = nnf[ti];
            if (m.x == NONE || cost[ti] >= BIG) { continue; }
            mean += cost[ti];
            count += 1.0;
        }
    }
    if (count == 0.0) { return; }
    let sigma2 = max(mean / count, 1.0e-6);
    var c = vec4<f32>(0.0);
    var f = vec2<f32>(0.0);
    var wsum = 0.0;
    for (var dy = -r(); dy <= r(); dy += 1) {
        for (var dx = -r(); dx <= r(); dx += 1) {
            let tx = x + dx;
            let ty = y + dy;
            if (!inside(tx, ty)) { continue; }
            let ti = level_index(tx, ty);
            let m = nnf[ti];
            if (m.x == NONE || cost[ti] >= BIG) { continue; }
            let s = m - vec2<i32>(dx, dy);
            let w = select(exp(-cost[ti] / (2.0 * sigma2)), 1.0, mode == 1u);
            let si = level_index(s.x, s.y);
            c += colour[si] * w;
            f += feature[si] * w;
            wsum += w;
        }
    }
    if (wsum <= 0.0) { return; }
    colour[i] = c / wsum;
    feature[i] = f / wsum;
}

// The coarser level's filled hole, nearest-sampled, as this level's start.
@group(0) @binding(24) var<storage, read> coarse_fill: array<vec4<f32>>;
@group(0) @binding(25) var<storage, read> coarse_feature: array<vec2<f32>>;

@compute @workgroup_size(16, 16)
fn upsample_fill(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    if (hole[i] <= 0.0) { return; }
    let ci = min(gid.y / 2u, F.other.y - 1u) * F.other.x + min(gid.x / 2u, F.other.x - 1u);
    colour[i] = coarse_fill[ci];
    feature[i] = coarse_feature[ci];
}

// ---- the copy map -----------------------------------------------------------------

// Where each pixel of the spot's patch copies from, as an offset in the
// level's pixels; MAP_NONE where it copies nothing. The render keeps it
// (`retouch_fills.rs`) and starts from it the next time.
const MAP_NONE: i32 = -32768;
@group(0) @binding(31) var<storage, read_write> copy_map: array<vec2<i32>>;
@group(0) @binding(32) var<storage, read> given_map: array<vec2<i32>>;

// The patch slot of a level-0 pixel, -1 outside the patch.
fn patch_slot(x: i32, y: i32) -> i32 {
    let px = x - i32(F.spot_rect.x);
    let py = y - i32(F.spot_rect.y);
    if (px < 0 || py < 0 || px >= i32(F.spot_rect.z) || py >= i32(F.spot_rect.w)) { return -1; }
    return py * i32(F.spot_rect.z) + px;
}

// The finest level's last step: every hole pixel takes the pixel of the best
// patch covering it, keeping the grain, and the patch's copy map records it.
@compute @workgroup_size(16, 16)
fn copy_best(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let i = level_index(x, y);
    var best = vec2<i32>(NONE);
    if (hole[i] > 0.0) {
        var best_cost = BIG;
        for (var dy = -r(); dy <= r(); dy += 1) {
            for (var dx = -r(); dx <= r(); dx += 1) {
                let tx = x + dx;
                let ty = y + dy;
                if (!inside(tx, ty)) { continue; }
                let ti = level_index(tx, ty);
                let m = nnf[ti];
                if (m.x == NONE || cost[ti] >= BIG) { continue; }
                if (cost[ti] < best_cost) {
                    best_cost = cost[ti];
                    best = m - vec2<i32>(dx, dy);
                }
            }
        }
    }
    if (best.x != NONE) {
        let si = level_index(best.x, best.y);
        colour[i] = colour[si];
        feature[i] = feature[si];
    }
    let slot = patch_slot(x, y);
    if (slot >= 0) {
        copy_map[u32(slot)] = select(vec2<i32>(MAP_NONE), best - vec2<i32>(x, y), best.x != NONE);
    }
}

// A search that starts from another canvas's fill (`given_map`, scaled to
// this level): the hole takes the pixels it names and every target patch the
// source it names, where those are known; the rest start at random.
@compute @workgroup_size(16, 16)
fn seed_from_map(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let x = i32(gid.x);
    let y = i32(gid.y);
    let slot = patch_slot(x, y);
    if (slot < 0) { return; }
    var m = given_map[u32(slot)];
    if (m.x == MAP_NONE) {
        // Past the other canvas's hole, which grew by its own two pixels:
        // the nearest offset it holds, within three of these.
        var nearest = 99;
        for (var dy = -3; dy <= 3; dy += 1) {
            for (var dx = -3; dx <= 3; dx += 1) {
                let n = patch_slot(x + dx, y + dy);
                if (n < 0) { continue; }
                let c = given_map[u32(n)];
                if (c.x == MAP_NONE || abs(dx) + abs(dy) >= nearest) { continue; }
                nearest = abs(dx) + abs(dy);
                m = c;
            }
        }
        if (m.x == MAP_NONE) { return; }
    }
    let s = vec2<i32>(x, y) + m;
    let i = level_index(x, y);
    if (hole[i] > 0.0 && inside(s.x, s.y) && hole[level_index(s.x, s.y)] <= 0.0) {
        let si = level_index(s.x, s.y);
        colour[i] = colour[si];
        feature[i] = feature[si];
    }
    if (role[i].y == 1u && valid_source(s)) { nnf[i] = s; }
}

// ---- back to the spot -----------------------------------------------------------

@group(0) @binding(26) var<storage, read> filled: array<vec4<f32>>;
@group(0) @binding(27) var<storage, read> filled_hole: array<f32>;
@group(0) @binding(28) var<storage, read_write> spot_source: array<vec4<f32>>;
@group(0) @binding(29) var<storage, read_write> spot_field: array<vec4<f32>>;
@group(0) @binding(30) var<storage, read_write> spot_seam: array<f32>;

// The spot's source is the fill (the frame outside the grown hole), its field
// the frame against it, and the seam's membrane unknown on the coverage grown
// by one pixel: the filled ring beyond is its border.
@compute @workgroup_size(16, 16)
fn emit(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let wx = F.spot_rect.x + gid.x;
    let wy = F.spot_rect.y + gid.y;
    let wi = wy * F.dims.x + wx;
    let current = frame_at(F.place.x + wx, F.place.y + wy);
    let source = select(current, vec4<f32>(filled[wi].xyz, current.w), filled_hole[wi] > 0.0);
    let pi = gid.y * F.spot_rect.z + gid.x;
    spot_source[pi] = source;
    spot_field[pi] = current - source;
    var seam = 0.0;
    for (var dy = -1; dy <= 1; dy += 1) {
        for (var dx = -1; dx <= 1; dx += 1) {
            let px = i32(gid.x) + dx;
            let py = i32(gid.y) + dy;
            if (px >= 0 && py >= 0 && px < i32(F.spot_rect.z) && py < i32(F.spot_rect.w)
                && patch_mask[u32(py) * F.spot_rect.z + u32(px)] > 0.0) {
                seam = 1.0;
            }
        }
    }
    spot_seam[pi] = seam;
}

// A fill copied again on the canvas it was found on: `emit` with the source
// read from the frame through `given_map`, the hole grown by two pixels as
// `load` grows it, with no search and no window buffers.
@compute @workgroup_size(16, 16)
fn emit_map(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let wx = F.spot_rect.x + gid.x;
    let wy = F.spot_rect.y + gid.y;
    let current = frame_at(F.place.x + wx, F.place.y + wy);
    var hole = false;
    var seam = 0.0;
    for (var dy = -2; dy <= 2; dy += 1) {
        for (var dx = -2; dx <= 2; dx += 1) {
            let px = i32(gid.x) + dx;
            let py = i32(gid.y) + dy;
            if (px >= 0 && py >= 0 && px < i32(F.spot_rect.z) && py < i32(F.spot_rect.w)
                && patch_mask[u32(py) * F.spot_rect.z + u32(px)] > 0.0) {
                hole = true;
                if (abs(dx) <= 1 && abs(dy) <= 1) { seam = 1.0; }
            }
        }
    }
    let pi = gid.y * F.spot_rect.z + gid.x;
    let m = given_map[pi];
    var source = current;
    if (hole && m.x != MAP_NONE) {
        let sx = i32(F.place.x + wx) + m.x;
        let sy = i32(F.place.y + wy) + m.y;
        source = vec4<f32>(frame_at(u32(max(sx, 0)), u32(max(sy, 0))).xyz, current.w);
    }
    spot_source[pi] = source;
    spot_field[pi] = current - source;
    spot_seam[pi] = seam;
}
