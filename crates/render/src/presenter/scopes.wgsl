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
// Scope reduction over the display-linear terminal before monitor colour management.
// Shared inverse-transfer thresholds define exact CPU/GPU 8-bit classification.
// Histogram atomics are workgroup-local; waveform and vectorscope preserve spatial bins.

struct ScopeParams {
    frame_w: u32,
    frame_h: u32,
    columns: u32,
    demand: u32,
    total_threads: u32,
    groups_x: u32,
    pad0: u32,
    pad1: u32,
}

@group(0) @binding(0) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> params: ScopeParams;
@group(0) @binding(2) var<storage, read_write> histogram: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read_write> waveform: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> vectorscope: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read> thresholds: array<f32>;

const BINS: u32 = 256u;
const VECTORSCOPE_SIZE: u32 = 128u;
const WANT_HISTOGRAM: u32 = 1u;
const WANT_WAVEFORM: u32 = 2u;
const WANT_VECTORSCOPE: u32 = 4u;

var<workgroup> local_histogram: array<atomic<u32>, 1024>;

fn code_for(value: f32) -> u32 {
    let bounded = clamp(value, 0.0, 1.0);
    var lo = 0u;
    var hi = 255u;
    while (lo < hi) {
        let mid = (lo + hi) / 2u;
        if (bounded >= thresholds[mid]) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

fn luma_code(code: vec3<u32>) -> u32 {
    return (2126u * code.r + 7152u * code.g + 722u * code.b + 5000u) / 10000u;
}

fn chroma_cell(num: i32, denominator: i32) -> u32 {
    let span = i32(VECTORSCOPE_SIZE - 1u);
    let scaled = span * (2 * num + denominator) + denominator;
    if (scaled <= 0) {
        return 0u;
    }
    return min(u32(scaled / (2 * denominator)), VECTORSCOPE_SIZE - 1u);
}

// `scope_readout::BLACK_CODE`.
const BLACK_CODE: u32 = 10u;

fn absorb(index: u32) -> bool {
    let rgb = frame[index].rgb;
    let code = vec3<u32>(code_for(rgb.r), code_for(rgb.g), code_for(rgb.b));
    let luma = luma_code(code);

    if ((params.demand & WANT_HISTOGRAM) != 0u && (params.demand & WANT_WAVEFORM) == 0u) {
        atomicAdd(&local_histogram[code.r], 1u);
        atomicAdd(&local_histogram[BINS + code.g], 1u);
        atomicAdd(&local_histogram[2u * BINS + code.b], 1u);
        atomicAdd(&local_histogram[3u * BINS + luma], 1u);
    }

    if ((params.demand & WANT_WAVEFORM) != 0u) {
        let x = index % params.frame_w;
        var column = x * params.columns / params.frame_w;
        if (x + 1u == params.frame_w) {
            column = params.columns - 1u;
        }
        let plane = params.columns * BINS;
        let base = column * BINS;
        atomicAdd(&waveform[base + code.r], 1u);
        atomicAdd(&waveform[plane + base + code.g], 1u);
        atomicAdd(&waveform[2u * plane + base + code.b], 1u);
        atomicAdd(&waveform[3u * plane + base + luma], 1u);
    }

    if ((params.demand & WANT_VECTORSCOPE) != 0u) {
        let r = i32(code.r);
        let g = i32(code.g);
        let b = i32(code.b);
        let cb = -2126 * r - 7152 * g + 9278 * b;
        let cr = 7874 * r - 7152 * g - 722 * b;
        let cell = chroma_cell(-cr, 15748 * 255) * VECTORSCOPE_SIZE
            + chroma_cell(cb, 18556 * 255);
        atomicAdd(&vectorscope[cell], 1u);
    }
    return all(code <= vec3(BLACK_CODE));
}

@compute @workgroup_size(64)
fn bin(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) local: u32,
) {
    var bucket = local;
    while (bucket < 1024u) {
        atomicStore(&local_histogram[bucket], 0u);
        bucket += 64u;
    }
    workgroupBarrier();

    let group_index = group.y * params.groups_x + group.x;
    var index = group_index * 64u + local;
    let total = params.frame_w * params.frame_h;
    var black = 0u;
    while (index < total) {
        black += select(0u, 1u, absorb(index));
        index += params.total_threads;
    }
    // Counted outside the four planes, which the waveform can replace.
    if ((params.demand & WANT_HISTOGRAM) != 0u && black > 0u) {
        atomicAdd(&histogram[4u * BINS], black);
    }
    workgroupBarrier();

    if ((params.demand & WANT_HISTOGRAM) != 0u && (params.demand & WANT_WAVEFORM) == 0u) {
        bucket = local;
        while (bucket < 1024u) {
            let count = atomicLoad(&local_histogram[bucket]);
            if (count != 0u) {
                atomicAdd(&histogram[bucket], count);
            }
            bucket += 64u;
        }
    }
}

@compute @workgroup_size(64)
fn histogram_from_waveform(@builtin(global_invocation_id) gid: vec3<u32>) {
    let bucket = gid.x;
    if (bucket >= 1024u || (params.demand & WANT_HISTOGRAM) == 0u) {
        return;
    }
    let channel = bucket / BINS;
    let bin_index = bucket % BINS;
    let plane = params.columns * BINS;
    var total = 0u;
    var column = 0u;
    while (column < params.columns) {
        total += atomicLoad(&waveform[channel * plane + column * BINS + bin_index]);
        column += 1u;
    }
    atomicStore(&histogram[bucket], total);
}
