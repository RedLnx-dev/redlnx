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
// Shared scalar colour math for resident pointwise kernels.

fn positive_mod(value: f32, divisor: f32) -> f32 {
    return value - floor(value / divisor) * divisor;
}

fn smoothstep_reference(lo: f32, hi: f32, value: f32) -> f32 {
    let t = clamp((value - lo) / (hi - lo), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn cbrt_fast(value: f32) -> f32 {
    if (value == 0.0) {
        return 0.0;
    }
    let magnitude = abs(value);
    var estimate = bitcast<f32>(0x54a2fa8cu - bitcast<u32>(magnitude) / 3u);
    estimate = estimate * (4.0 - magnitude * estimate * estimate * estimate) / 3.0;
    estimate = estimate * (4.0 - magnitude * estimate * estimate * estimate) / 3.0;
    let root = magnitude * estimate * estimate;
    return select(-root, root, value >= 0.0);
}

fn linear_rgb_to_oklab(rgb: vec3<f32>) -> vec3<f32> {
    let l = 0.61668843 * rgb.r + 0.36015907 * rgb.g + 0.02304332 * rgb.b;
    let m = 0.2651402 * rgb.r + 0.63585645 * rgb.g + 0.099030256 * rgb.b;
    let s = 0.10015063 * rgb.r + 0.20400432 * rgb.g + 0.6963246 * rgb.b;
    let lr = cbrt_fast(l);
    let mr = cbrt_fast(m);
    let sr = cbrt_fast(s);
    return vec3<f32>(
        0.21045426 * lr + 0.7936178 * mr - 0.004072047 * sr,
        1.9779985 * lr - 2.4285922 * mr + 0.4505937 * sr,
        0.025904037 * lr + 0.78277177 * mr - 0.80867577 * sr,
    );
}

fn oklab_to_linear_rgb(lab: vec3<f32>) -> vec3<f32> {
    let lr = lab.x + 0.39633778 * lab.y + 0.21580376 * lab.z;
    let mr = lab.x - 0.105561346 * lab.y - 0.06385417 * lab.z;
    let sr = lab.x - 0.08948418 * lab.y - 1.2914855 * lab.z;
    let l = lr * lr * lr;
    let m = mr * mr * mr;
    let s = sr * sr * sr;
    return vec3<f32>(
        2.1401408 * l - 1.2463561 * m + 0.106431715 * s,
        -0.8848326 * l + 2.1631732 * m - 0.2783617 * s,
        -0.0485790 * l - 0.4544911 * m + 1.5023565 * s,
    );
}

// color::LIN_REC2020_TO_AP1 (Bradford D65 -> D60), column form.
const REC2020_TO_AP1: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.97489498, 0.0021795628, 0.0047972397),
    vec3<f32>(0.019599109, 0.99553547, 0.024532017),
    vec3<f32>(0.0055059134, 0.0022849683, 0.97067074),
);

// color::AP1_TO_LIN_REC2020, its inverse, column form.
const AP1_TO_REC2020: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(1.0258247, -0.0022343695, -0.0050133515),
    vec3<f32>(-0.020053191, 1.0045865, -0.025290072),
    vec3<f32>(-0.0057715568, -0.0023521324, 1.0303034),
);

// vibrance_saturation::bound_to_ap1: the pushed chroma soft-clipped toward the Oklab
// chroma at which the colour leaves AP1 (Rec.2020 -> AP1 through Bradford), knee at 80%
// of it and never below the input chroma.
fn bound_to_ap1(lightness: f32, hue: vec2<f32>, chroma: f32, pushed: f32) -> f32 {
    return ap1_knee(ap1_chroma(lightness, hue, pushed * 1.25), chroma, pushed);
}

// vibrance_saturation::ap1_chroma: the Oklab chroma at which the colour leaves AP1,
// searched up to `search`; a colour still inside at `search` is `search` itself.
fn ap1_chroma(lightness: f32, hue: vec2<f32>, search: f32) -> f32 {
    if (all(REC2020_TO_AP1 * oklab_to_linear_rgb(vec3<f32>(lightness, hue * search)) >= vec3<f32>(0.0))) {
        return search;
    }
    var lo = 0.0;
    var hi = search;
    for (var i = 0; i < 14; i++) {
        let mid = 0.5 * (lo + hi);
        let ap1 = REC2020_TO_AP1 * oklab_to_linear_rgb(vec3<f32>(lightness, hue * mid));
        if (all(ap1 >= vec3<f32>(0.0))) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    return lo;
}

// vibrance_saturation::bound_push_to_ap1: a push from `origin` to `target_rgb` eased
// toward the point where its line leaves AP1, ap1_knee measured along the push. The
// exit is read past `target_rgb` too, so a push ending just inside AP1 is eased like
// one ending just outside.
fn bound_push_to_ap1(origin: vec3<f32>, target_rgb: vec3<f32>) -> vec3<f32> {
    let start = REC2020_TO_AP1 * origin;
    let end = REC2020_TO_AP1 * target_rgb;
    var crossing = 2.0;
    for (var c = 0; c < 3; c++) {
        if (start[c] >= 0.0 && end[c] < start[c]) {
            crossing = min(crossing, max(start[c] / (start[c] - end[c]) - 1.0 / 16384.0, 0.0));
        }
    }
    if (crossing * 0.8 >= 1.0) {
        return target_rgb;
    }
    return origin + (target_rgb - origin) * ap1_knee(crossing, 0.0, 1.0);
}

// vibrance_saturation::ap1_knee: `pushed` eased toward `boundary`, knee at 80% of it
// and never below `before`.
fn ap1_knee(boundary: f32, before: f32, pushed: f32) -> f32 {
    let soft = max(boundary * 0.8, before);
    let hard = max(boundary, before);
    let norm = hard - soft;
    if (pushed > soft && norm > 0.0) {
        return soft + (1.0 - exp(-(pushed - soft) / norm)) * norm;
    }
    return min(pushed, max(hard, soft));
}

// vibrance_saturation::bound_ab_to_ap1: a colour another tool pushed, its Oklab chroma
// bounded as bound_to_ap1 at its own lightness and hue; `before` is its chroma ahead of
// the push, a floor that stops at AP1 at the new lightness and hue. A colour the bound
// leaves alone comes back unchanged.
fn bound_ab_to_ap1(lab: vec3<f32>, before: f32) -> vec3<f32> {
    let chroma = length(lab.yz);
    if (chroma <= 1e-6) {
        return lab;
    }
    let boundary = ap1_chroma(lab.x, lab.yz / chroma, chroma * 1.25);
    let bounded = ap1_knee(boundary, min(before, boundary), chroma);
    if (bounded >= chroma) {
        return lab;
    }
    return vec3<f32>(lab.x, lab.yz * (bounded / chroma));
}
