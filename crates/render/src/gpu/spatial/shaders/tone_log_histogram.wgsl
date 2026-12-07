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
// Frame-top histogram of the tone-log anchor, counted on the device over the
// resident EV plane. The bins are exactly the ones `tone_log::frame_top_ev`
// counts on the host — same origin, scale and clamp, with a negative or NaN
// coordinate in bin 0 like Rust's saturating `as usize` — so only the counts
// cross the bus and the host resolves the same quantile from them.

struct Params {
    w: u32,
    h: u32,
    dw: u32,
    dh: u32,
    s: u32,
    radius: u32,
    pad0: u32,
    pad1: u32,
    f0: f32,
    f1: f32,
    f2: f32,
    f3: f32,
};

// w = values in the plane, dw = bins, f0 = MIN_EV, f1 = bins / EV span.
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> ev: array<f32>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>>;

const GROUP: u32 = 256u;
const MAX_BINS: u32 = 1024u;

var<workgroup> local_counts: array<atomic<u32>, MAX_BINS>;

@compute @workgroup_size(256)
fn ev_histogram(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
    @builtin(num_workgroups) groups: vec3<u32>,
) {
    for (var bin = lid; bin < P.dw; bin = bin + GROUP) {
        atomicStore(&local_counts[bin], 0u);
    }
    workgroupBarrier();
    let stride = groups.x * GROUP;
    for (var i = gid.x; i < P.w; i = i + stride) {
        let x = (ev[i] - P.f0) * P.f1;
        var bin = 0u;
        if (x > 0.0) {
            bin = min(u32(x), P.dw - 1u);
        }
        atomicAdd(&local_counts[bin], 1u);
    }
    workgroupBarrier();
    for (var bin = lid; bin < P.dw; bin = bin + GROUP) {
        let count = atomicLoad(&local_counts[bin]);
        if (count > 0u) {
            atomicAdd(&counts[bin], count);
        }
    }
}
