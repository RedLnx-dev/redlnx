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
// The display-referred curve stack on the device: the profile baseline and the
// user's R/G/B point curves (per-channel tables) and the tone curve (parametric
// then master, applied hue-preserving). Only the application is here: every
// table is baked by the CPU operator that owns it
// (`curve::display_curve_tables`), so this kernel carries no curve math.
//
// Index and interpolation are copied from the reference loops, including the
// `min(idx, n-1)` that makes the last bin read `lut[n]`: the tables hold n+1
// entries for exactly that reason.

struct Params {
    w: u32,
    h: u32,
    n: u32,
    preserve_headroom: u32,
    remap: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> lut: array<f32>;

fn sample_baked(base: u32, v: f32) -> f32 {
    let f = min(v, 1.0) * f32(P.n);
    let idx = min(u32(f), P.n - 1u);
    let frac = f - f32(idx);
    let at = base + idx;
    return lut[at] + frac * (lut[at + 1u] - lut[at]);
}

@compute @workgroup_size(16, 16)
fn primary_remap(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) { return; }
    let i = gid.y * P.w + gid.x;
    let pixel = rgba[i];
    let rgb = vec3<f32>(dot(P.remap[0].xyz, pixel.xyz),
        dot(P.remap[1].xyz, pixel.xyz), dot(P.remap[2].xyz, pixel.xyz));
    rgba[i] = vec4<f32>(rgb, pixel.w);
}

/// `point_curves::apply`: one baked table per channel, `n + 1` entries each,
/// laid out R then G then B. `preserve_headroom` scales a >1 value by the
/// curve's gain at white instead of clamping it to white's output.
@compute @workgroup_size(16, 16)
fn channel_lut(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    var px = rgba[idx];
    let stride = P.n + 1u;
    var out = px;
    for (var c = 0u; c < 3u; c = c + 1u) {
        let v = max(px[c], 0.0);
        let base = c * stride;
        if (P.preserve_headroom != 0u && v > 1.0) {
            out[c] = v * lut[base + P.n];
        } else {
            out[c] = sample_baked(base, v);
        }
    }
    rgba[idx] = out;
}

/// `point_curves::apply_tone_table`: encode, tone and decode tables of `n + 1`
/// entries each. The largest and smallest channels follow the tone curve on the
/// encoded axis, the middle one keeps its place between them; ties order as the
/// reference does.
@compute @workgroup_size(16, 16)
fn tone_lut(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.w || gid.y >= P.h) {
        return;
    }
    let idx = gid.y * P.w + gid.x;
    let px = rgba[idx];
    let r = px.x;
    let g = px.y;
    let b = px.z;
    var order = vec3<u32>(2u, 1u, 0u);
    if (r >= g) {
        if (g >= b) { order = vec3<u32>(0u, 1u, 2u); }
        else if (r >= b) { order = vec3<u32>(0u, 2u, 1u); }
        else { order = vec3<u32>(2u, 0u, 1u); }
    } else if (r >= b) { order = vec3<u32>(1u, 0u, 2u); }
    else if (g >= b) { order = vec3<u32>(1u, 2u, 0u); }
    let stride = P.n + 1u;
    let v_hi = clamp(px[order.x], 0.0, 1.0);
    let v_mid = clamp(px[order.y], 0.0, 1.0);
    let v_lo = clamp(px[order.z], 0.0, 1.0);
    let e_hi = sample_baked(0u, v_hi);
    let e_mid = sample_baked(0u, v_mid);
    let e_lo = sample_baked(0u, v_lo);
    let t_hi = sample_baked(stride, v_hi);
    let t_lo = sample_baked(stride, v_lo);
    var t_mid = t_lo;
    if (e_hi > e_lo) {
        t_mid = t_lo + (t_hi - t_lo) * ((e_mid - e_lo) / (e_hi - e_lo));
    }
    // Selects, not `out[order.x] = ...`: FXC (DX12) rejects a vector component
    // written through a runtime index.
    let lanes = vec4<u32>(0u, 1u, 2u, 3u);
    var out = px;
    out = select(out, vec4<f32>(sample_baked(2u * stride, clamp(t_hi, 0.0, 1.0))), lanes == vec4<u32>(order.x));
    out = select(out, vec4<f32>(sample_baked(2u * stride, clamp(t_mid, 0.0, 1.0))), lanes == vec4<u32>(order.y));
    out = select(out, vec4<f32>(sample_baked(2u * stride, clamp(t_lo, 0.0, 1.0))), lanes == vec4<u32>(order.z));
    rgba[idx] = out;
}
