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

// Mask edges on the photo's edges: the colour guided filter (He, Sun, Tang,
// TPAMI 2013) of the placement and of the render stage, worked on tiles, the
// placement's band, decision cleanup and smoothstep, the render stage's clamp,
// and the colour edge. Device twins of `operators::masks_edge`.
//
// Tile buffers are f32 planes of the tile's window, up to four per buffer
// (layers): the covariance needs the precision. Whole-image planes in 0..1
// are packed two pixels per u32 as unorm16 (`pack2x16unorm`), a row holding
// `pw` words. Window sums replicate the edge pixel and divide by the full
// window, as the CPU twins do.

struct Params {
    w: u32,
    h: u32,
    radius: u32,
    mode: u32,
    // A tile's interior origin in its window, and the window's width.
    la: u32,
    lb: u32,
    ld: u32,
    // Words per row of a packed plane.
    pw: u32,
    eps: f32,
    lo: f32,
    hi: f32,
    floor: f32,
    // A window or interior's origin in the whole image, the image's width,
    // and the window's height.
    ox: u32,
    oy: u32,
    fw: u32,
    wh: u32,
    // The steepening's tail band.
    t0: f32,
    t1: f32,
    pad0: f32,
    pad1: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> src_a: array<f32>;
@group(0) @binding(2) var<storage, read> src_b: array<f32>;
@group(0) @binding(3) var<storage, read_write> dst_a: array<f32>;
@group(0) @binding(4) var<storage, read_write> dst_b: array<f32>;
@group(0) @binding(5) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read> src_c: array<f32>;
@group(0) @binding(7) var<storage, read> state_in: array<u32>;
@group(0) @binding(8) var<storage, read_write> state_out: array<u32>;
@group(0) @binding(9) var<storage, read> packed_in: array<u32>;
@group(0) @binding(10) var<storage, read_write> packed_out: array<u32>;

const MODEL: u32 = 1u;
const BAND: u32 = 2u;
const DECIDE: u32 = 4u;
const REACHED_IN: u32 = 8u;
const REACHED_OUT: u32 = 16u;

fn layer(index: u32) -> u32 {
    return index * P.w * P.h;
}

fn inside(id: vec3<u32>) -> bool {
    return id.x < P.w && id.y < P.h;
}

// The render stage's guide on a window of the frame: log2 of each channel,
// floored (NaN too).
@compute @workgroup_size(16, 16)
fn log_guide(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let pixel = frame[(id.y + P.oy) * P.fw + id.x + P.ox];
    for (var c = 0u; c < 3u; c = c + 1u) {
        let value = pixel[c];
        dst_a[layer(c) + i] = log2(select(P.floor, value, value > P.floor));
    }
}

// The window of a whole packed plane (packed_in) into dst_a, unpacked.
@compute @workgroup_size(16, 16)
fn unpack_window(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = id.x + P.ox;
    let pair = unpack2x16unorm(packed_in[(id.y + P.oy) * P.pw + x / 2u]);
    dst_a[id.y * P.w + id.x] = pair[x & 1u];
}

// The window of a whole f32 plane (src_a) into dst_a.
@compute @workgroup_size(16, 16)
fn crop(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    dst_a[id.y * P.w + id.x] = src_a[(id.y + P.oy) * P.fw + id.x + P.ox];
}

// Row window mean of src_a layer `la` (times src_b layer `lb` when `mode` is
// 1) into dst_a layer `ld`.
@compute @workgroup_size(16, 16)
fn box_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let r = i32(P.radius);
    let row = id.y * P.w;
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let x = u32(clamp(i32(id.x) + k, 0, i32(P.w) - 1));
        var value = src_a[layer(P.la) + row + x];
        if P.mode == 1u {
            value = value * src_b[layer(P.lb) + row + x];
        }
        sum = sum + value;
    }
    dst_a[layer(P.ld) + row + id.x] = sum / f32(2u * P.radius + 1u);
}

// Column window mean of src_a layer `la` into dst_a layer `ld`.
@compute @workgroup_size(16, 16)
fn box_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let r = i32(P.radius);
    var sum = 0.0;
    for (var k = -r; k <= r; k = k + 1) {
        let y = u32(clamp(i32(id.y) + k, 0, i32(P.h) - 1));
        sum = sum + src_a[layer(P.la) + y * P.w + id.x];
    }
    dst_a[layer(P.ld) + id.y * P.w + id.x] = sum / f32(2u * P.radius + 1u);
}

// The regularised colour covariance from the means (src_a 0-2) and the
// product means (dst_a rr rg rb, dst_b gg gb bb), inverted in place.
@compute @workgroup_size(16, 16)
fn inverse(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let m = vec3<f32>(src_a[i], src_a[layer(1u) + i], src_a[layer(2u) + i]);
    let rr = dst_a[i] - m.x * m.x + P.eps;
    let rg = dst_a[layer(1u) + i] - m.x * m.y;
    let rb = dst_a[layer(2u) + i] - m.x * m.z;
    let gg = dst_b[i] - m.y * m.y + P.eps;
    let gb = dst_b[layer(1u) + i] - m.y * m.z;
    let bb = dst_b[layer(2u) + i] - m.z * m.z + P.eps;
    let c00 = gg * bb - gb * gb;
    let c01 = rb * gb - rg * bb;
    let c02 = rg * gb - rb * gg;
    let det = rr * c00 + rg * c01 + rb * c02;
    var inv = array<f32, 6>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    if abs(det) > 1.0e-30 {
        inv = array<f32, 6>(
            c00 / det,
            c01 / det,
            c02 / det,
            (rr * bb - rb * rb) / det,
            (rb * rg - rr * gb) / det,
            (rr * gg - rg * rg) / det,
        );
    }
    dst_a[i] = inv[0];
    dst_a[layer(1u) + i] = inv[1];
    dst_a[layer(2u) + i] = inv[2];
    dst_b[i] = inv[3];
    dst_b[layer(1u) + i] = inv[4];
    dst_b[layer(2u) + i] = inv[5];
}

// The linear coefficients from the means (src_a), the inverse (src_b rr rg
// rb, src_c gg gb bb) and the plane's means (dst_a: guide x plane 0-2, plane
// 3), written in place as a (0-2) and b (3).
@compute @workgroup_size(16, 16)
fn coefficients(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let m = vec3<f32>(src_a[i], src_a[layer(1u) + i], src_a[layer(2u) + i]);
    let mean_p = dst_a[layer(3u) + i];
    let v = vec3<f32>(
        dst_a[i] - m.x * mean_p,
        dst_a[layer(1u) + i] - m.y * mean_p,
        dst_a[layer(2u) + i] - m.z * mean_p,
    );
    let rr = src_b[i];
    let rg = src_b[layer(1u) + i];
    let rb = src_b[layer(2u) + i];
    let gg = src_c[i];
    let gb = src_c[layer(1u) + i];
    let bb = src_c[layer(2u) + i];
    let a = vec3<f32>(
        rr * v.x + rg * v.y + rb * v.z,
        rg * v.x + gg * v.y + gb * v.z,
        rb * v.x + gb * v.y + bb * v.z,
    );
    dst_a[i] = a.x;
    dst_a[layer(1u) + i] = a.y;
    dst_a[layer(2u) + i] = a.z;
    dst_a[layer(3u) + i] = mean_p - dot(a, m);
}

// mean_a . guide + mean_b (guide src_a, means src_b) into dst_a; `mode` 1
// clamps it to src_c's low (0) and high (1) layers.
@compute @workgroup_size(16, 16)
fn combine(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let guide = vec3<f32>(src_a[i], src_a[layer(1u) + i], src_a[layer(2u) + i]);
    let a = vec3<f32>(src_b[i], src_b[layer(1u) + i], src_b[layer(2u) + i]);
    var q = dot(a, guide) + src_b[layer(3u) + i];
    if P.mode == 1u {
        q = clamp(q, src_c[i], src_c[layer(1u) + i]);
    }
    dst_a[i] = q;
}

// Row minimum (`mode` bit 0 clear) or maximum of src_a layer `la` into
// dst_a layer `ld`; `mode` bit 1 thresholds the source at 0.5 first.
@compute @workgroup_size(16, 16)
fn extreme_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let r = i32(P.radius);
    let row = id.y * P.w;
    let maximum = (P.mode & 1u) != 0u;
    var best = select(3.4e38, -3.4e38, maximum);
    for (var k = -r; k <= r; k = k + 1) {
        let x = u32(clamp(i32(id.x) + k, 0, i32(P.w) - 1));
        var value = src_a[layer(P.la) + row + x];
        if (P.mode & 2u) != 0u {
            value = select(0.0, 1.0, value >= 0.5);
        }
        best = select(min(best, value), max(best, value), maximum);
    }
    dst_a[layer(P.ld) + row + id.x] = best;
}

// Column minimum or maximum (`mode` bit 0) of src_a layer `la` into dst_a
// layer `ld`.
@compute @workgroup_size(16, 16)
fn extreme_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let r = i32(P.radius);
    let maximum = (P.mode & 1u) != 0u;
    var best = select(3.4e38, -3.4e38, maximum);
    for (var k = -r; k <= r; k = k + 1) {
        let y = u32(clamp(i32(id.y) + k, 0, i32(P.h) - 1));
        let value = src_a[layer(P.la) + y * P.w + id.x];
        best = select(min(best, value), max(best, value), maximum);
    }
    dst_a[layer(P.ld) + id.y * P.w + id.x] = best;
}

// The render stage's edge (src_a) steepened where it already crosses fast,
// into dst_a: a slope above `hi` per pixel takes the smoothstep over
// `eps`..`floor` (the two floats reused as its band), one below `lo` keeps
// its width, a blend between; a weight farther than `t0`..`t1` from 0.5 takes
// it whatever its slope.
@compute @workgroup_size(16, 16)
fn steepen(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    let last = vec2<i32>(i32(P.w) - 1, i32(P.h) - 1);
    let at = id.y * P.w + id.x;
    let left = src_a[id.y * P.w + u32(clamp(x - 1, 0, last.x))];
    let right = src_a[id.y * P.w + u32(clamp(x + 1, 0, last.x))];
    let up = src_a[u32(clamp(y - 1, 0, last.y)) * P.w + id.x];
    let down = src_a[u32(clamp(y + 1, 0, last.y)) * P.w + id.x];
    let slope = length(vec2<f32>(right - left, down - up) * 0.5);
    let value = src_a[at];
    let blend = max(smoothstep(P.lo, P.hi, slope), smoothstep(P.t0, P.t1, abs(value - 0.5)));
    dst_a[at] = value + blend * (smoothstep(P.eps, P.floor, value) - value);
}

// A whole `w` x `h` f32 plane (src_a) packed into packed_out; one thread per
// word.
@compute @workgroup_size(16, 16)
fn pack(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.pw || id.y >= P.h {
        return;
    }
    let x = 2u * id.x;
    let row = id.y * P.w;
    var pair = vec2<f32>(src_a[row + x], 0.0);
    if x + 1u < P.w {
        pair.y = src_a[row + x + 1u];
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// A tile's interior (`w` x `h`, at `la`,`lb` of its window of width `ld` in
// src_a) packed into packed_out at `ox`,`oy`; `ox` and `w` are even but at
// the image's right edge, so a word never spans two tiles.
@compute @workgroup_size(16, 16)
fn scatter(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.w || id.y >= P.h {
        return;
    }
    let row = (id.y + P.lb) * P.ld + P.la;
    var pair = vec2<f32>(src_a[row + x], 0.0);
    if x + 1u < P.w {
        pair.y = src_a[row + x + 1u];
    }
    packed_out[(id.y + P.oy) * P.pw + (P.ox + x) / 2u] = pack2x16unorm(pair);
}

// The placement's state off the tiles, from the whole model plane (src_a):
// no band, the model's decision, both sides' seeds.
@compute @workgroup_size(16, 16)
fn state_init(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    if src_a[i] >= 0.5 {
        state_out[i] = MODEL | DECIDE | REACHED_IN;
    } else {
        state_out[i] = REACHED_OUT;
    }
}

// The placement on a tile's interior (`w` x `h` at `la`,`lb` of its window of
// width `ld` and height `wh`): the filtered plane (src_a) packed at `ox`,`oy`
// of the whole image (`fw` wide), and each pixel's state from it, the model
// window (src_b) and its band extremes (src_c: grown 0, shrunk 1).
@compute @workgroup_size(16, 16)
fn place_tile(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.w || id.y >= P.h {
        return;
    }
    let stride = P.ld * P.wh;
    let row = (id.y + P.lb) * P.ld + P.la;
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k >= P.w {
            continue;
        }
        let i = row + x + k;
        let q = unpack2x16unorm(pack2x16unorm(vec2<f32>(src_a[i], 0.0))).x;
        pair[k] = q;
        let model = src_b[i] >= 0.5;
        let band = src_c[i] != src_c[stride + i];
        let decided = select(model, q >= 0.5, band);
        var state = select(0u, MODEL, model) | select(0u, BAND, band) | select(0u, DECIDE, decided);
        if model && decided {
            state = state | REACHED_IN;
        }
        if !model && !decided {
            state = state | REACHED_OUT;
        }
        state_out[(id.y + P.oy) * P.fw + P.ox + x + k] = state;
    }
    packed_out[(id.y + P.oy) * P.pw + (P.ox + x) / 2u] = pack2x16unorm(pair);
}

// One 3x3 step of each side's reach, confined to that side of the decision.
@compute @workgroup_size(16, 16)
fn reach_step(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    var state = state_in[i];
    var near = 0u;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let x = i32(id.x) + dx;
            let y = i32(id.y) + dy;
            if x >= 0 && y >= 0 && x < i32(P.w) && y < i32(P.h) {
                near = near | state_in[u32(y) * P.w + u32(x)];
            }
        }
    }
    let decided = (state & DECIDE) != 0u;
    if decided && (near & REACHED_IN) != 0u {
        state = state | REACHED_IN;
    }
    if !decided && (near & REACHED_OUT) != 0u {
        state = state | REACHED_OUT;
    }
    state_out[i] = state;
}

// The placed plane, packed: the model plane (src_a) off the band; on it, the
// smoothstep of the filtered plane (packed_in) where its side survived the
// cleanup, else that side. One thread per word.
@compute @workgroup_size(16, 16)
fn compose(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.pw || id.y >= P.h {
        return;
    }
    let filtered = unpack2x16unorm(packed_in[id.y * P.pw + id.x]);
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        let x = 2u * id.x + k;
        if x >= P.w {
            continue;
        }
        let i = id.y * P.w + x;
        let state = state_in[i];
        if (state & BAND) == 0u {
            pair[k] = src_a[i];
            continue;
        }
        let q = filtered[k];
        let clean = (state & REACHED_IN) != 0u
            || ((state & REACHED_OUT) == 0u && (state & MODEL) != 0u);
        if clean == (q >= 0.5) {
            let t = clamp((q - P.lo) / (P.hi - P.lo), 0.0, 1.0);
            pair[k] = t * t * (3.0 - 2.0 * t);
        } else {
            pair[k] = select(0.0, 1.0, clean);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// A packed selection plane unpacked with density (`lo`) and invert (`mode`
// 1), clamped.
@compute @workgroup_size(16, 16)
fn finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let pair = unpack2x16unorm(packed_in[id.y * P.pw + id.x / 2u]);
    var weight = clamp(pair[id.x & 1u] * P.lo, 0.0, 1.0);
    if P.mode == 1u {
        weight = 1.0 - weight;
    }
    dst_a[id.y * P.w + id.x] = weight;
}

// The colour edge's guide on a window of the frame: each channel
// display-encoded as `color::srgb_encode`.
fn srgb_encode(value: f32) -> f32 {
    let c = clamp(value, 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
}

@compute @workgroup_size(16, 16)
fn colour_guide(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let pixel = frame[(id.y + P.oy) * P.fw + id.x + P.ox];
    for (var c = 0u; c < 3u; c = c + 1u) {
        dst_a[layer(c) + i] = srgb_encode(pixel[c]);
    }
}

// Per column of the selection window (src_a), each pixel's distance to the
// nearest pixel inside (dst_a layer 0) and outside (layer 1) the 0.5 contour
// within `radius`, `radius` + 1 past it.
@compute @workgroup_size(16, 16)
fn contour_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let own = src_a[i] >= 0.5;
    var found = f32(P.radius + 1u);
    for (var d = 1u; d <= P.radius; d = d + 1u) {
        let above = id.y >= d && (src_a[(id.y - d) * P.w + id.x] >= 0.5) != own;
        let below = id.y + d < P.h && (src_a[(id.y + d) * P.w + id.x] >= 0.5) != own;
        if above || below {
            found = f32(d);
            break;
        }
    }
    dst_a[i] = select(found, 0.0, own);
    dst_a[layer(1u) + i] = select(0.0, found, own);
}

// Each pixel's distance to the nearest pixel on the other side of the
// selection (src_a), from the column distances (src_b), into dst_a.
@compute @workgroup_size(16, 16)
fn contour_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let other = select(0u, 1u, src_a[id.y * P.w + id.x] >= 0.5);
    let far = f32(P.radius + 1u);
    var best = far * far;
    let r = i32(P.radius);
    for (var dx = -r; dx <= r; dx = dx + 1) {
        let x = i32(id.x) + dx;
        if x < 0 || x >= i32(P.w) {
            continue;
        }
        let g = src_b[layer(other) + id.y * P.w + u32(x)];
        best = min(best, f32(dx * dx) + g * g);
    }
    dst_a[id.y * P.w + id.x] = sqrt(best);
}

// The colour edge's window sum terms into dst_a's ten layers, from the guide
// (src_a), the selection (src_b) and the contour distance (src_c) past which,
// `radius`, a pixel is sure: inside and outside indicators, their colours,
// their squared norms.
@compute @workgroup_size(16, 16)
fn colour_prep(@builtin(global_invocation_id) id: vec3<u32>) {
    if !inside(id) {
        return;
    }
    let i = id.y * P.w + id.x;
    let sure = src_c[i] > f32(P.radius);
    let selected = src_b[i] >= 0.5;
    let fg = select(0.0, 1.0, sure && selected);
    let bg = select(0.0, 1.0, sure && !selected);
    let r = src_a[i];
    let g = src_a[layer(1u) + i];
    let b = src_a[layer(2u) + i];
    let norm = r * r + g * g + b * b;
    dst_a[i] = fg;
    dst_a[layer(1u) + i] = bg;
    dst_a[layer(2u) + i] = r * fg;
    dst_a[layer(3u) + i] = g * fg;
    dst_a[layer(4u) + i] = b * fg;
    dst_a[layer(5u) + i] = r * bg;
    dst_a[layer(6u) + i] = g * bg;
    dst_a[layer(7u) + i] = b * bg;
    dst_a[layer(8u) + i] = norm * fg;
    dst_a[layer(9u) + i] = norm * bg;
}

// Window sums of radius `radius` along each row of src_a's first `mode`
// layers into dst_a, zero past the row's ends, as a running sum: one thread
// per row (id.x) and layer (id.y).
@compute @workgroup_size(16, 16)
fn run_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.h || id.y >= P.mode {
        return;
    }
    let base = layer(id.y) + id.x * P.w;
    let r = P.radius;
    var sum = 0.0;
    for (var k = 0u; k <= min(r, P.w - 1u); k = k + 1u) {
        sum = sum + src_a[base + k];
    }
    for (var x = 0u; x < P.w; x = x + 1u) {
        dst_a[base + x] = sum;
        if x + r + 1u < P.w {
            sum = sum + src_a[base + x + r + 1u];
        }
        if x >= r {
            sum = sum - src_a[base + x - r];
        }
    }
}

// The same along each column (id.x).
@compute @workgroup_size(16, 16)
fn run_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.w || id.y >= P.mode {
        return;
    }
    let base = layer(id.y) + id.x;
    let r = P.radius;
    var sum = 0.0;
    for (var k = 0u; k <= min(r, P.h - 1u); k = k + 1u) {
        sum = sum + src_a[base + k * P.w];
    }
    for (var y = 0u; y < P.h; y = y + 1u) {
        dst_a[base + y * P.w] = sum;
        if y + r + 1u < P.h {
            sum = sum + src_a[base + (y + r + 1u) * P.w];
        }
        if y >= r {
            sum = sum - src_a[base + (y - r) * P.w];
        }
    }
}

fn ramp(x: f32, low: f32, high: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn dot3(u: vec3<f32>, v: vec3<f32>) -> f32 {
    return u.x * v.x + u.y * v.y + u.z * v.z;
}

// One pixel's colour edge, `masks_edge::colour_weight`: window index `i`,
// layer stride `stride`.
fn colour_weight(i: u32, stride: u32) -> f32 {
    let selection = src_b[i];
    let contour = src_c[i];
    let edge = f32(P.radius);
    let fg = dst_a[i];
    let bg = dst_a[stride + i];
    if contour > edge || fg <= 0.0 || bg <= 0.0 {
        return selection;
    }
    let f = vec3<f32>(
        dst_a[2u * stride + i] / fg,
        dst_a[3u * stride + i] / fg,
        dst_a[4u * stride + i] / fg,
    );
    let b = vec3<f32>(
        dst_a[5u * stride + i] / bg,
        dst_a[6u * stride + i] / bg,
        dst_a[7u * stride + i] / bg,
    );
    let variance = 0.5
        * (dst_a[8u * stride + i] / fg - dot3(f, f) + dst_a[9u * stride + i] / bg - dot3(b, b));
    let fb = f - b;
    let guide = vec3<f32>(src_a[i], src_a[stride + i], src_a[2u * stride + i]);
    let separation = dot3(fb, fb);
    let alpha = clamp(dot3(guide - b, fb) / (separation + P.eps), 0.0, 1.0);
    let snr = sqrt(separation) / (sqrt(max(variance, 0.0)) + P.floor);
    let confidence = ramp(snr, P.lo, P.hi) * ramp(edge + 1.0 - contour, 0.0, P.t0);
    return confidence * alpha + (1.0 - confidence) * selection;
}

// The colour edge on a tile's interior (`w` x `h` at `la`,`lb` of its window
// of width `ld` and height `wh`) from the guide (src_a), the selection
// (src_b), the contour distance (src_c) and the window sums (dst_a), packed
// at `ox`,`oy`: `radius` the band, `lo`..`hi` the confidence ramp, `t0` the
// seam ramp, `floor` the noise floor, `eps` the separation guard.
@compute @workgroup_size(16, 16)
fn colour_tile(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.w || id.y >= P.h {
        return;
    }
    let stride = P.ld * P.wh;
    let row = (id.y + P.lb) * P.ld + P.la;
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.w {
            pair[k] = colour_weight(row + x + k, stride);
        }
    }
    packed_out[(id.y + P.oy) * P.pw + (P.ox + x) / 2u] = pack2x16unorm(pair);
}
