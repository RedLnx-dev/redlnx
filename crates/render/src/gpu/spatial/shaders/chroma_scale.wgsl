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
// Pointwise translation of chroma_lever::scale_map. Zone weights and clamps
// mirror the CPU reference; so does the chroma-contrast axis, whose pivot,
// budget and slope arrive as uniforms computed from the Rust constants rather
// than transcribed here — one source for the numbers.
//
// The two halves have different inputs on purpose. The zone terms read the EV
// plane; the axis reads the resident RGB and derives M through the shared CAM
// forward. When only one half is live the other's buffer is a stub and is never
// indexed, so a frame driving the axis alone does not pay for EIGF.

struct Params {
    width: u32,
    height: u32,
    zone_active: u32,
    axis_active: u32,
    zone_count: u32,
    anchor: f32,
    delta_budget: f32,
    gamma_minus_one: f32,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> ev_map: array<f32>;
@group(0) @binding(2) var<storage, read_write> scales: array<f32>;
@group(0) @binding(3) var<storage, read> rgba: array<vec4<f32>>;
// One vec4 per custom zone: (center_ev, half_width_ev, transition_ev, chroma).
@group(0) @binding(4) var<storage, read> zones: array<vec4<f32>>;

fn ramp(lo: f32, hi: f32, value: f32) -> f32 {
    let t = clamp((value - lo) / (hi - lo), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// Mirrors chroma_lever::zone_weight: plateau `[c ± w]`, ramp of width `t`.
fn zone_weight(c: f32, w: f32, t: f32, ev: f32) -> f32 {
    let low = c - w;
    let high = c + w;
    if (t > 0.0) {
        return ramp(low - t, low, ev) * (1.0 - ramp(high, high + t, ev));
    }
    return select(0.0, 1.0, ev >= low && ev <= high);
}

@compute @workgroup_size(16, 16)
fn chroma_scale(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.width || gid.y >= P.height) {
        return;
    }
    let i = gid.y * P.width + gid.x;
    var scale = 1.0;
    if (P.zone_active != 0u) {
        let ev = ev_map[i];
        var total = 0.0;
        var weighted = 0.0;
        for (var z = 0u; z < P.zone_count; z = z + 1u) {
            let zone = zones[z];
            let weight = zone_weight(zone.x, zone.y, zone.z, ev);
            total += weight;
            weighted += weight * zone.w;
        }
        scale = 1.0 + 0.45 * (weighted / max(total, 1.0));
    }
    if (P.axis_active != 0u) {
        // Anchored at the achromatic end: the distance is zero only at M = 0, so
        // a grey pixel is untouched and there is no log2(0) to guard against.
        let m = max(linear_rec2020_to_jmh(rgba[i].xyz).y, 0.0);
        let distance = log2(1.0 + m / P.anchor);
        scale = scale * exp2(P.gamma_minus_one * P.delta_budget * tanh(distance / P.delta_budget));
    }
    scales[i] = clamp(scale, 0.25, 3.0);
}
