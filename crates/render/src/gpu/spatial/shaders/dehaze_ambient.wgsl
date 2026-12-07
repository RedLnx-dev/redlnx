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
// The positive dehaze ambient reduced on the device from the probe lattice,
// exactly as `dehaze::ambient_from_probes` reduces it on the host: the dark
// channel's quantile, the brightness quantile of the probes at or above it
// (both the k-th smallest value, found by an 8-bit radix select on order-
// preserving keys), and the in-order sums of the selected probes over the same
// fixed blocks. Only the block sums and the dark quantile leave the device.

// The shared `PassParams` layout.
struct Params {
    n: u32,
    pass_index: u32,
    // 0 = the dark channel's quantile, 1 = the brightness quantile.
    target_quantile: u32,
    // The dark quantile's rank, resolved by the host.
    dark_rank: u32,
    blocks: u32,
    block: u32,
    pad0: u32,
    pad1: u32,
    bright_q: f32,
    f1: f32,
    f2: f32,
    f3: f32,
};

// 0/1 = prefix and remaining rank of the dark select, 2/3 = of the bright
// select, 4 = 1 when no probe reaches the dark quantile.
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> probes: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> hist: array<atomic<u32>, 256>;
@group(0) @binding(3) var<storage, read_write> state: array<u32, 8>;
@group(0) @binding(4) var<storage, read_write> partials: array<vec4<f32>>;
// The frame's per-channel peak `channel_min` measured (non-negative f32 bits).
@group(0) @binding(5) var<storage, read> peak: array<u32, 3>;

// Order-preserving map of f32 onto u32: negatives reversed below positives.
fn key(value: f32) -> u32 {
    let bits = bitcast<u32>(value);
    if ((bits & 0x80000000u) != 0u) {
        return ~bits;
    }
    return bits | 0x80000000u;
}

fn unkey(k: u32) -> f32 {
    if ((k & 0x80000000u) != 0u) {
        return bitcast<f32>(k & 0x7fffffffu);
    }
    return bitcast<f32>(~k);
}

// The host's `p[0] + p[1] + p[2]`, in its order.
fn brightness(p: vec4<f32>) -> f32 {
    return (p.x + p.y) + p.z;
}

@compute @workgroup_size(256)
fn clear_histogram(@builtin(local_invocation_index) i: u32) {
    atomicStore(&hist[i], 0u);
    if (i == 0u && P.target_quantile == 0u && P.pass_index == 0u) {
        state[0] = 0u;
        state[1] = P.dark_rank;
        state[2] = 0u;
        state[3] = 0u;
        state[4] = 0u;
    }
}

@compute @workgroup_size(256)
fn histogram(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= P.n) {
        return;
    }
    let p = probes[i];
    var k = key(p.w);
    var prefix = state[0];
    if (P.target_quantile == 1u) {
        // The dark select is complete: its prefix is the quantile's key.
        if (!(p.w >= unkey(state[0]))) {
            return;
        }
        k = key(brightness(p));
        prefix = state[2];
    }
    if (P.pass_index > 0u && (k >> (32u - 8u * P.pass_index)) != prefix) {
        return;
    }
    atomicAdd(&hist[(k >> (24u - 8u * P.pass_index)) & 255u], 1u);
}

@compute @workgroup_size(1)
fn select_bin() {
    let base = select(0u, 2u, P.target_quantile == 1u);
    var rank = state[base + 1u];
    if (P.target_quantile == 1u && P.pass_index == 0u) {
        // Every probe at or above the dark quantile lands in one bin of the
        // first pass: their count sets the bright rank, as the host's
        // `quantile_inplace` does (round half away from zero).
        var count = 0u;
        for (var b = 0u; b < 256u; b++) {
            count += atomicLoad(&hist[b]);
        }
        if (count == 0u) {
            state[4] = 1u;
            return;
        }
        let x = f32(count - 1u) * clamp(P.bright_q, 0.0, 1.0);
        let whole = floor(x);
        rank = u32(whole);
        if (x - whole >= 0.5) {
            rank += 1u;
        }
        rank = min(rank, count - 1u);
    }
    if (state[4] == 1u) {
        return;
    }
    var bin = 255u;
    for (var b = 0u; b < 256u; b++) {
        let count = atomicLoad(&hist[b]);
        if (rank < count) {
            bin = b;
            break;
        }
        rank -= count;
    }
    state[base] = (state[base] << 8u) | bin;
    state[base + 1u] = rank;
}

// One invocation per fixed block, summing its selected probes in order; the
// host folds the blocks in order. The slot after the last block carries the
// dark quantile and the frame's peak.
@compute @workgroup_size(64)
fn block_sums(@builtin(global_invocation_id) gid: vec3<u32>) {
    let b = gid.x;
    let haze = unkey(state[0]);
    if (b == 0u) {
        partials[P.blocks] = vec4<f32>(
            haze,
            bitcast<f32>(peak[0]),
            bitcast<f32>(peak[1]),
            bitcast<f32>(peak[2]),
        );
    }
    if (b >= P.blocks) {
        return;
    }
    let bright = select(unkey(state[2]), 0.0, state[4] == 1u);
    var sum = vec3<f32>(0.0);
    var count = 0u;
    let end = min((b + 1u) * P.block, P.n);
    for (var j = b * P.block; j < end; j++) {
        let p = probes[j];
        if (p.w >= haze && brightness(p) >= bright) {
            sum = vec3<f32>(sum.x + p.x, sum.y + p.y, sum.z + p.z);
            count += 1u;
        }
    }
    partials[b] = vec4<f32>(sum, bitcast<f32>(count));
}
