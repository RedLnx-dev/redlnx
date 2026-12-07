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
// The frame statistics of detail::starved_chroma, on the device: the admission
// (starved fraction, chroma noise sigma, the strength they engage) and the MAD
// the shrink threshold is set from. Each median is the element of rank len/2,
// the one `select_nth_unstable` picks: a radix select over the bit patterns of
// the non-negative f32 values, whose order is their numeric order, on the high
// 16 bits and then the low 16. Nothing is read back: the shrink reads the
// strength and the threshold from these buffers.

struct Params {
    w: u32,
    h: u32,
    cols: u32,
    rows: u32,
    len: u32,
    offset: u32,
    slot: u32,
    row: u32,
    luma_r: f32,
    luma_g: f32,
    luma_b: f32,
    luma_floor: f32,
    ramp_lo: f32,
    ramp_hi: f32,
    cb_scale: f32,
    cr_scale: f32,
    laplacian_to_sigma: f32,
    noise_floor: f32,
    noise_full: f32,
    min_fraction: f32,
    mad_to_sigma: f32,
    shrink_k: f32,
    stride: u32,
    pad0: u32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> values: array<f32>;
@group(0) @binding(3) var<storage, read_write> counters: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> hist: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read> bins: array<u32>;
@group(0) @binding(6) var<storage, read_write> state: array<u32>;

// Words of the admission buffer, mirrored in ops/starved_chroma.rs: two select
// slots [prefix, rank left, median bits, count] for Cb and Cr, then the counts
// and the decision. The threshold buffer is one slot, then the threshold.
const SLOT_CB: u32 = 0u;
const SLOT_CR: u32 = 4u;
const PROBED: u32 = 8u;
const STARVED: u32 = 9u;
const STRENGTH: u32 = 10u;
const ENGAGED: u32 = 11u;
const FRACTION: u32 = 12u;
const SIGMA: u32 = 13u;
const THRESHOLD: u32 = 4u;
const NONE: u32 = 0xffffffffu;

fn luma(c: vec3<f32>) -> f32 {
    return P.luma_r * c.x + P.luma_g * c.y + P.luma_b * c.z;
}

// `1 - min/max` through the smoothstep, exactly starved_chroma::starvation_ramp.
fn starvation_ramp(px: vec3<f32>) -> f32 {
    let mx = max(px.x, max(px.y, px.z));
    if (!(mx > 0.0) || !(mx < 3.40282347e+38)) {
        return 0.0;
    }
    let mn = max(min(px.x, min(px.y, px.z)), 0.0);
    let starvation = 1.0 - mn / mx;
    let u = clamp((starvation - P.ramp_lo) / (P.ramp_hi - P.ramp_lo), 0.0, 1.0);
    return u * u * (3.0 - 2.0 * u);
}

fn texel(x: u32, y: u32) -> vec3<f32> {
    return frame[y * P.w + x].xyz;
}

// The CPU's 3x3 Laplacian, taps summed in its order. Every tap weight is a
// power of two, so each product is exact.
fn laplacian(x: u32, y: u32) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    acc = acc + texel(x - 1u, y - 1u);
    acc = acc + -2.0 * texel(x, y - 1u);
    acc = acc + texel(x + 1u, y - 1u);
    acc = acc + -2.0 * texel(x - 1u, y);
    acc = acc + 4.0 * texel(x, y);
    acc = acc + -2.0 * texel(x + 1u, y);
    acc = acc + texel(x - 1u, y + 1u);
    acc = acc + -2.0 * texel(x, y + 1u);
    acc = acc + texel(x + 1u, y + 1u);
    return acc;
}

// One probe of starved_chroma::probe_samples' lattice: counts the probed and
// the starved pixels, and writes the starved one's |dCb| at `i` and |dCr| at
// `len + i`, -1 (left out of the medians) for every other.
@compute @workgroup_size(16, 16)
fn admit_probe(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= P.cols || id.y >= P.rows) {
        return;
    }
    let i = id.y * P.cols + id.x;
    let x = 1u + id.x * P.stride;
    let y = 1u + id.y * P.stride;
    var d_cb = -1.0;
    var d_cr = -1.0;
    let px = texel(x, y);
    if (luma(px) >= P.luma_floor) {
        atomicAdd(&counters[PROBED], 1u);
        if (starvation_ramp(px) >= 1.0) {
            atomicAdd(&counters[STARVED], 1u);
            let lap = laplacian(x, y);
            let y_lap = luma(lap);
            d_cb = abs((lap.z - y_lap) / P.cb_scale);
            d_cr = abs((lap.x - y_lap) / P.cr_scale);
        }
    }
    values[i] = d_cb;
    values[P.len + i] = d_cr;
}

fn value_index(id: vec3<u32>) -> u32 {
    if (id.x >= P.row) {
        return NONE;
    }
    let i = id.y * P.row + id.x;
    if (i >= P.len) {
        return NONE;
    }
    return P.offset + i;
}

// Histogram of the high 16 bits of the values the median takes: the
// non-negative ones (NaN and the -1 sentinel fail the test).
@compute @workgroup_size(16, 16)
fn hist_hi(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = value_index(id);
    if (i == NONE) {
        return;
    }
    let v = values[i];
    if (v >= 0.0) {
        atomicAdd(&hist[bitcast<u32>(v) >> 16u], 1u);
    }
}

// Histogram of the low 16 bits of the values in the high bin select_hi chose.
@compute @workgroup_size(16, 16)
fn hist_lo(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = value_index(id);
    if (i == NONE) {
        return;
    }
    let v = values[i];
    if (v >= 0.0) {
        let bits = bitcast<u32>(v);
        if ((bits >> 16u) == state[P.slot]) {
            atomicAdd(&hist[bits & 0xffffu], 1u);
        }
    }
}

var<workgroup> partial: array<u32, 256>;

// Each of the 256 threads of the one workgroup sums 256 of the 65536 bins.
fn chunk_sums(t: u32) {
    var sum = 0u;
    for (var b = 0u; b < 256u; b++) {
        sum += bins[t * 256u + b];
    }
    partial[t] = sum;
}

// The bin holding the element of rank `rank` and the rank left inside it.
fn locate(rank: u32) -> vec2<u32> {
    var left = rank;
    var c = 0u;
    loop {
        if (left < partial[c]) {
            break;
        }
        left -= partial[c];
        c++;
    }
    var b = c * 256u;
    loop {
        if (left < bins[b]) {
            break;
        }
        left -= bins[b];
        b++;
    }
    return vec2<u32>(b, left);
}

@compute @workgroup_size(16, 16)
fn select_hi(@builtin(local_invocation_index) t: u32) {
    chunk_sums(t);
    workgroupBarrier();
    if (t != 0u) {
        return;
    }
    var count = 0u;
    for (var c = 0u; c < 256u; c++) {
        count += partial[c];
    }
    state[P.slot + 3u] = count;
    if (count == 0u) {
        state[P.slot] = NONE;
        return;
    }
    let found = locate(count / 2u);
    state[P.slot] = found.x;
    state[P.slot + 1u] = found.y;
}

// The median's bits; an empty set's median is 0, as the CPU's.
@compute @workgroup_size(16, 16)
fn select_lo(@builtin(local_invocation_index) t: u32) {
    chunk_sums(t);
    workgroupBarrier();
    if (t != 0u) {
        return;
    }
    if (state[P.slot] == NONE) {
        state[P.slot + 2u] = 0u;
        return;
    }
    let found = locate(state[P.slot + 1u]);
    state[P.slot + 2u] = (state[P.slot] << 16u) | found.x;
}

// starved_chroma::probe_samples' decision: the strength the shrink applies, 0
// when the frame is refused.
@compute @workgroup_size(1)
fn admit_finish() {
    var strength = 0.0;
    var engaged = 0u;
    let probed = state[PROBED];
    if (probed > 0u) {
        let fraction = f32(state[STARVED]) / f32(probed);
        let median = max(bitcast<f32>(state[SLOT_CB + 2u]), bitcast<f32>(state[SLOT_CR + 2u]));
        let sigma = median * P.laplacian_to_sigma;
        let u = clamp((sigma - P.noise_floor) / (P.noise_full - P.noise_floor), 0.0, 1.0);
        let s = u * u * (3.0 - 2.0 * u);
        if (fraction >= P.min_fraction && s > 0.0) {
            strength = s;
            engaged = 1u;
        }
        state[FRACTION] = bitcast<u32>(fraction);
        state[SIGMA] = bitcast<u32>(sigma);
    }
    state[STRENGTH] = bitcast<u32>(strength);
    state[ENGAGED] = engaged;
}

// The shrink threshold: SHRINK_K times the MAD's sigma, in the CPU's order.
@compute @workgroup_size(1)
fn mad_finish() {
    state[THRESHOLD] = bitcast<u32>(P.shrink_k * (P.mad_to_sigma * bitcast<f32>(state[2u])));
}
