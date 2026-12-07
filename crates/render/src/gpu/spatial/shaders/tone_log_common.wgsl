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
// Highlight headroom math shared by global and masked tone gain.

const PI: f32 = 3.14159265358979323846;
const MIN_EV: f32 = -8.0;
const MAX_EV: f32 = 2.5;
const LEVER_EPS: f32 = 1e-4;
const F32_MAX: f32 = 3.4028235e38;
const H_TAIL_ON: f32 = 0.75;
const H_TAIL_FULL: f32 = 1.5;
const H_TAIL_WEIGHT: f32 = 0.88;
const H_CHANNEL_TAIL_ON: f32 = 0.0;
const H_CHANNEL_TAIL_FULL: f32 = 2.5;
const H_SHOULDER_PIVOT_EV: f32 = 0.0;
const H_SHOULDER_KNEE_EV: f32 = 0.5;
const H_SHOULDER_STRENGTH: f32 = 0.75;

fn smoothstep_up(e: f32, lo: f32, hi: f32) -> f32 {
    let t = clamp((e - lo) / (hi - lo), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn raised_cos_down(e: f32, flat: f32, end: f32) -> f32 {
    if (e <= flat) {
        return 1.0;
    }
    if (e >= end) {
        return 0.0;
    }
    let t = (e - flat) / (end - flat);
    return 0.5 * (1.0 + cos(PI * t));
}

fn highlights_minus_band_weight(ev: f32) -> f32 {
    let rise = pow(smoothstep_up(ev, H_MINUS_BAND[0], H_MINUS_BAND[1]), H_MINUS_BAND[4]);
    let fall = pow(raised_cos_down(ev, H_MINUS_BAND[2], H_MINUS_BAND[3]), H_MINUS_BAND[5]);
    return rise * fall;
}

fn highlights_minus_weight(band_ev: f32, headroom_ev: f32) -> f32 {
    let base = highlights_minus_band_weight(band_ev);
    var tail = smoothstep_up(band_ev, H_TAIL_ON, H_TAIL_FULL);
    if (headroom_ev > band_ev) {
        tail = max(tail, smoothstep_up(headroom_ev, H_CHANNEL_TAIL_ON, H_CHANNEL_TAIL_FULL));
    }
    return base + (1.0 - base) * H_TAIL_WEIGHT * tail;
}

fn highlights_minus_shoulder_delta_ev(output_key_ev: f32, value: f32) -> f32 {
    let x = max(output_key_ev - H_SHOULDER_PIVOT_EV, 0.0);
    if (x == 0.0) {
        return 0.0;
    }
    let strength = H_SHOULDER_STRENGTH * value * value;
    var integrated: f32;
    if (x >= H_SHOULDER_KNEE_EV) {
        integrated = x - 0.5 * H_SHOULDER_KNEE_EV;
    } else {
        let t = x / H_SHOULDER_KNEE_EV;
        integrated = H_SHOULDER_KNEE_EV * (t * t * t - 0.5 * t * t * t * t);
    }
    return -strength * integrated;
}

fn highlights_minus_gain(band_ev: f32, headroom_ev: f32, value: f32) -> f32 {
    let strength = H_MINUS_BAND[6] * value + H_MINUS_BAND[7] * value * value;
    let gain = 1.0 + strength * highlights_minus_weight(band_ev, headroom_ev);
    return gain * exp2(highlights_minus_shoulder_delta_ev(headroom_ev + log2(gain), value));
}

/// Largest positive channel of the working-space pixel; no output matrix is applied.
/// NaN fails both comparisons and infinity fails the finite bound, so neither
/// enters the key.
fn highlight_recovery_key(rgb: vec3<f32>) -> f32 {
    var key = 0.0;
    if (rgb.x > key && rgb.x <= F32_MAX) { key = rgb.x; }
    if (rgb.y > key && rgb.y <= F32_MAX) { key = rgb.y; }
    if (rgb.z > key && rgb.z <= F32_MAX) { key = rgb.z; }
    return key;
}

fn highlight_headroom_ev(rgb: vec3<f32>, band_ev: f32, exposure_ev: f32, anchor: f32) -> f32 {
    let key = highlight_recovery_key(rgb);
    if (key <= 0.0) {
        return band_ev;
    }
    return max(log2(key) + exposure_ev + anchor, band_ev);
}
