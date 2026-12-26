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
//
// What a search leaves is where each cell of the patch copies from. Every
// render, of any size, follows that map (`follow`) and closes the seams between
// the copied pieces and against the photo in the gradient domain (`seam_*`),
// after P. Pérez, M. Gangnet, A. Blake, Poisson Image Editing (2003).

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
    // The copy map: xy = its cells per canvas pixel, zw = its first cell.
    map: vec4<f32>,
    // xy = the copy map's cells, zw unused.
    map_size: vec4<u32>,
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

// Matching and seams work on values the eye reads evenly, finite in slope at
// black; a pixel's grain is always copied from the frame itself.
const TOE: f32 = 0.001;

fn encode(v: vec3<f32>) -> vec3<f32> {
    return sign(v) * (sqrt(abs(v) + vec3<f32>(TOE)) - vec3<f32>(sqrt(TOE)));
}

fn decode(e: vec3<f32>) -> vec3<f32> {
    let root = abs(e) + vec3<f32>(sqrt(TOE));
    return sign(e) * (root * root - vec3<f32>(TOE));
}

// The searched level's cells, each the mean of its `dims.w` square block of the
// window (`other.xy` canvas pixels); the hole is the spot's coverage grown by two
// pixels, so its border copies too.
@compute @workgroup_size(16, 16)
fn load(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.dims.x || gid.y >= F.dims.y) { return; }
    let i = gid.y * F.dims.x + gid.x;
    let block = F.dims.w;
    var sum = vec3<f32>(0.0);
    var count = 0.0;
    for (var by = 0u; by < block; by += 1u) {
        for (var bx = 0u; bx < block; bx += 1u) {
            let at = gid.xy * block + vec2<u32>(bx, by);
            if (at.x >= F.other.x || at.y >= F.other.y) { continue; }
            sum += frame_at(F.place.x + at.x, F.place.y + at.y).xyz;
            count += 1.0;
        }
    }
    colour0[i] = vec4<f32>(encode(sum / max(count, 1.0)), 0.0);
    var hole = 0.0;
    for (var dy = -2; dy < i32(block) + 2; dy += 1) {
        for (var dx = -2; dx < i32(block) + 2; dx += 1) {
            let px = i32(gid.x * block) + dx - i32(F.spot_rect.x);
            let py = i32(gid.y * block) + dy - i32(F.spot_rect.y);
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
    features[i] = vec2<f32>(sums.x / max(sums.z, 1.0), sums.y / max(sums.w, 1.0)) * F.controls.x * 1.0;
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

// A source as far as the window's side counts twice its distance: what is near is
// lit alike and in the same perspective.
// The squared distance per sample of the target patch at `t` and the source
// patch at `s`, colour and features; `known_only` counts only filled target
// pixels (the onion peel). Gives up past `limit`.
fn distance(t: vec2<i32>, s: vec2<i32>, known_only: bool, limit: f32) -> f32 {
    let away = 1.0 + length(vec2<f32>(s - t)) / f32(max(F.dims.x, F.dims.y));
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
    return sum / n * away;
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

// Where each cell of the spot's patch copies from, as an offset in cells;
// MAP_NONE where it copies nothing. The render keeps it (`retouch_fills.rs`).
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

// The finest level's last step: every hole cell copies from the cell of the best
// patch covering it, keeping the grain.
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
    let slot = patch_slot(x, y);
    if (slot >= 0) {
        copy_map[u32(slot)] = select(vec2<i32>(MAP_NONE), best - vec2<i32>(x, y), best.x != NONE);
    }
}

// ---- the map on the canvas --------------------------------------------------------

@group(0) @binding(28) var<storage, read_write> spot_source: array<vec4<f32>>;
@group(0) @binding(29) var<storage, read_write> spot_field: array<vec4<f32>>;
@group(0) @binding(33) var<storage, read_write> placed: array<vec2<i32>>;
@group(0) @binding(34) var<storage, read_write> correction: array<vec4<f32>>;

fn patch_origin() -> vec2<i32> {
    return vec2<i32>(F.place.xy + F.spot_rect.xy);
}

fn in_patch(p: vec2<i32>) -> bool {
    return p.x >= 0 && p.y >= 0 && p.x < i32(F.spot_rect.z) && p.y < i32(F.spot_rect.w);
}

// Whether the patch pixel `p` lies in the hole: the coverage grown by two.
fn in_hole(p: vec2<i32>) -> bool {
    for (var dy = -2; dy <= 2; dy += 1) {
        for (var dx = -2; dx <= 2; dx += 1) {
            let q = p + vec2<i32>(dx, dy);
            if (in_patch(q) && patch_mask[u32(q.y) * F.spot_rect.z + u32(q.x)] > 0.0) { return true; }
        }
    }
    return false;
}

// Whether the canvas pixel `s` can be copied: in the window (`other.xy`), which a
// regional run holds as a full one does, and off the hole.
fn copyable(s: vec2<i32>) -> bool {
    let b = s - vec2<i32>(F.place.xy);
    if (b.x < 0 || b.y < 0 || b.x >= i32(F.other.x) || b.y >= i32(F.other.y)) { return false; }
    return !in_hole(s - patch_origin());
}

// Where every hole pixel of the canvas copies from: the offset of its cell in
// the map, scaled; of the nearest cell that has one it can use, past the map's
// own hole and where a scaled offset lands back in this one.
@compute @workgroup_size(16, 16)
fn follow(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let p = vec2<i32>(gid.xy);
    let slot = gid.y * F.spot_rect.z + gid.x;
    placed[slot] = vec2<i32>(MAP_NONE);
    if (!in_hole(p)) { return; }
    let at = patch_origin() + p;
    let cell = vec2<i32>(floor((vec2<f32>(at) + vec2<f32>(0.5)) * F.map.xy)) - vec2<i32>(F.map.zw);
    for (var ring = 0; ring <= 8; ring += 1) {
        var nearest = 1 << 20u;
        var found = vec2<i32>(MAP_NONE);
        for (var dy = -ring; dy <= ring; dy += 1) {
            for (var dx = -ring; dx <= ring; dx += 1) {
                if (max(abs(dx), abs(dy)) != ring) { continue; }
                let c = cell + vec2<i32>(dx, dy);
                if (c.x < 0 || c.y < 0 || c.x >= i32(F.map_size.x) || c.y >= i32(F.map_size.y)) { continue; }
                let m = given_map[u32(c.y) * F.map_size.x + u32(c.x)];
                let away = dx * dx + dy * dy;
                if (m.x == MAP_NONE || away >= nearest) { continue; }
                let offset = vec2<i32>(round(vec2<f32>(m) / F.map.xy));
                if (!copyable(at + offset)) { continue; }
                nearest = away;
                found = offset;
            }
        }
        if (found.x != MAP_NONE) {
            placed[slot] = found;
            return;
        }
    }
}

fn encoded_at(at: vec2<i32>) -> vec3<f32> {
    return encode(frame_at(u32(max(at.x, 0)), u32(max(at.y, 0))).xyz);
}

// A step against the photo, in encoded values, past which it is not trusted.
const ODD_STEP: f32 = 0.12;

const AROUND: array<vec2<i32>, 4> = array<vec2<i32>, 4>(vec2<i32>(-1, 0), vec2<i32>(1, 0), vec2<i32>(0, -1), vec2<i32>(0, 1));

// What the correction must add between a hole pixel and its neighbours for the
// fill to keep its sources' gradients: against the photo, the step its source
// makes there; where two pieces meet, the mean of the steps each one makes.
// `w` counts the neighbours, zero outside the hole.
@compute @workgroup_size(16, 16)
fn seam_steps(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let p = vec2<i32>(gid.xy);
    let slot = gid.y * F.spot_rect.z + gid.x;
    let at = patch_origin() + p;
    let own = placed[slot];
    correction[slot] = vec4<f32>(0.0);
    if (own.x == MAP_NONE) {
        spot_source[slot] = vec4<f32>(encoded_at(at), 0.0);
        spot_field[slot] = vec4<f32>(0.0);
        return;
    }
    let copied = encoded_at(at + own);
    var steps = vec3<f32>(0.0);
    var count = 0.0;
    for (var k = 0; k < 4; k += 1) {
        let q = p + AROUND[k];
        if (!in_patch(q)) { continue; }
        count += 1.0;
        let other = placed[u32(q.y) * F.spot_rect.z + u32(q.x)];
        let beside = at + AROUND[k];
        if (all(other == own) || !copyable(beside + own)) { continue; }
        let carried = encoded_at(beside + own);
        if (other.x == MAP_NONE) {
            // Where the photo's border still shows what is removed it says
            // nothing of the light the fill must meet.
            let step = encoded_at(beside) - carried;
            let odd = dot(step, step) / (3.0 * ODD_STEP * ODD_STEP);
            let weight = 1.0 / (1.0 + odd * odd);
            steps += step * weight;
            count += weight - 1.0;
        } else if (copyable(at + other)) {
            steps += 0.5 * (encoded_at(beside + other) - carried + encoded_at(at + other) - copied);
        }
    }
    spot_source[slot] = vec4<f32>(copied, 0.0);
    spot_field[slot] = vec4<f32>(steps, count);
}

// One red or black half sweep (`dims.w`) of the correction, over-relaxed by
// `controls.x`; `controls.y` lets it fade away from the seams.
@compute @workgroup_size(16, 16)
fn seam_sweep(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w || ((gid.x + gid.y) & 1u) != F.dims.w) { return; }
    let slot = gid.y * F.spot_rect.z + gid.x;
    let steps = spot_field[slot];
    if (steps.w == 0.0) { return; }
    var sum = steps.xyz;
    for (var k = 0; k < 4; k += 1) {
        let q = vec2<i32>(gid.xy) + AROUND[k];
        if (in_patch(q)) { sum += correction[u32(q.y) * F.spot_rect.z + u32(q.x)].xyz; }
    }
    let current = correction[slot].xyz;
    let wanted = sum / (steps.w + F.controls.y);
    correction[slot] = vec4<f32>(current + F.controls.x * (wanted - current), 0.0);
}

@group(0) @binding(35) var<storage, read_write> coverage: array<f32>;
@group(0) @binding(36) var<storage, read> soft_coverage: array<f32>;

// How far the fill is from the photo, in encoded values, for its edge to stay as
// soft as asked, and to be kept narrow.
const EDGE_ALIKE: f32 = 0.03;
const EDGE_APART: f32 = 0.09;

// The spot's coverage: the soft one where the fill looks like the photo, the
// narrow one where it does not, or what is removed would show through it. They
// are compared on the mean of 5x5 pixels `controls.x` apart, past the grain.
@compute @workgroup_size(16, 16)
fn soften_edge(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let slot = gid.y * F.spot_rect.z + gid.x;
    if (coverage[slot] <= 0.0) { return; }
    let apart = i32(F.controls.x);
    var change = vec3<f32>(0.0);
    for (var dy = -2; dy <= 2; dy += 1) {
        for (var dx = -2; dx <= 2; dx += 1) {
            let q = vec2<i32>(gid.xy) + vec2<i32>(dx, dy) * apart;
            if (!in_patch(q)) { continue; }
            let i = u32(q.y) * F.spot_rect.z + u32(q.x);
            if (spot_field[i].w == 0.0) { continue; }
            change += spot_source[i].xyz + correction[i].xyz - encoded_at(patch_origin() + q);
        }
    }
    let unlike = smoothstep(EDGE_ALIKE, EDGE_APART, length(change) / (25.0 * sqrt(3.0)));
    coverage[slot] = mix(soft_coverage[slot], coverage[slot], unlike);
}

// The spot's source is the fill, corrected; its field is spent.
@compute @workgroup_size(16, 16)
fn finish(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= F.spot_rect.z || gid.y >= F.spot_rect.w) { return; }
    let slot = gid.y * F.spot_rect.z + gid.x;
    let at = vec2<u32>(patch_origin()) + gid.xy;
    var source = frame_at(at.x, at.y);
    if (spot_field[slot].w > 0.0) {
        let copied = spot_source[slot].xyz;
        let filled = max(copied + correction[slot].xyz, min(copied, vec3<f32>(0.0)));
        source = vec4<f32>(decode(filled), source.w);
    }
    spot_source[slot] = source;
    spot_field[slot] = vec4<f32>(0.0);
}
