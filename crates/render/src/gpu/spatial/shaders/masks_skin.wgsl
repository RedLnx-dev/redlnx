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
// Device-resident upper medians drive the conservative skin-cloud rotation
// and the skin match toward a sampled target.
// Policy constants arrive through the operator-local uniform block.

struct SkinParams {
    dims: vec4<u32>,
    axis: vec4<f32>,
    admission: vec4<f32>,
    refusal: vec4<f32>,
    cloud: vec4<f32>,
    // Skin match: w the gain bound (the target's medians ride in goal_skin).
    goal: vec4<f32>,
    // Skin match: hue, chroma, lightness shares, full-membership chroma.
    shares: vec4<f32>,
    // Sample grid: step in pixels, columns, rows (Skin Tone: every pixel).
    grid: vec4<u32>,
}

@group(0) @binding(0) var<uniform> p: SkinParams;
@group(0) @binding(1) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> weights: array<f32>;
@group(0) @binding(3) var<storage, read_write> selection: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> stats: array<f32>;
@group(0) @binding(5) var<storage, read_write> tally: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read> goal_skin: array<f32>;

fn finite_scalar(value: f32) -> bool {
    return value == value && abs(value) <= 3.402823e38;
}

fn finite_vec3(value: vec3<f32>) -> bool {
    return all(value == value) && all(abs(value) <= vec3<f32>(3.402823e38));
}

// Exact selection of the upper medians: the samples' keys (f32 bits in an
// order-preserving u32) are counted one digit at a time, from the top, into
// per-channel histograms; each pass narrows to the digit holding the median's
// rank. Four passes fix the median's whole key, so its value is the sorted
// samples' element at count / 2. `selection` holds the three histograms, then
// each channel's fixed key prefix and remaining rank.
const SELECT_PREFIX: u32 = 768u;
const SELECT_RANK: u32 = 771u;

var<workgroup> local_bins: array<atomic<u32>, 768>;

fn to_key(value: f32) -> u32 {
    let bits = bitcast<u32>(value);
    if (bits & 0x80000000u) != 0u {
        return ~bits;
    }
    return bits | 0x80000000u;
}

fn from_key(key: u32) -> f32 {
    if (key & 0x80000000u) != 0u {
        return bitcast<f32>(key & 0x7fffffffu);
    }
    return bitcast<f32>(~key);
}

// The sample at grid `index`: (hue°, lightness, chroma) of an admitted skin
// pixel, 1e30 elsewhere. `tally` counts the pixels the mask selects.
fn skin_sample(index: u32, count_selected: bool) -> vec3<f32> {
    let pixel = (index / p.grid.y) * p.grid.x * p.dims.x + (index % p.grid.y) * p.grid.x;
    let weight = weights[pixel];
    let rgb = frame[pixel].rgb;
    if !(finite_scalar(weight) && finite_vec3(rgb) && weight >= p.admission.x) {
        return vec3<f32>(1e30);
    }
    if count_selected {
        atomicAdd(&tally[1], 1u);
    }
    let lab = linear_rgb_to_oklab(rgb);
    let chroma = length(lab.yz);
    if !(finite_vec3(lab) && finite_scalar(chroma) && chroma >= p.admission.y) {
        return vec3<f32>(1e30);
    }
    let cosine = clamp(dot(lab.yz, p.axis.xy) / chroma, -1.0, 1.0);
    if cosine < p.axis.z {
        return vec3<f32>(1e30);
    }
    return vec3<f32>(atan2_f32(lab.z, lab.y) * 57.295779513, lab.x, chroma);
}

// One pass of the selection: the digit at p.grid.w of every sample key whose
// higher bytes match the channel's prefix, counted per workgroup first.
@compute @workgroup_size(16, 16)
fn histogram(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    for (var bin = lane; bin < 768u; bin += 256u) {
        atomicStore(&local_bins[bin], 0u);
    }
    workgroupBarrier();
    let shift = p.grid.w;
    let index = id.y * p.dims.x + id.x;
    if id.x < p.dims.x && index < p.dims.z {
        let sample = skin_sample(index, shift == 24u);
        if sample.x < 1e29 {
            for (var channel = 0u; channel < 3u; channel++) {
                let key = to_key(sample[channel]);
                if shift == 24u
                    || (key >> (shift + 8u))
                        == (atomicLoad(&selection[SELECT_PREFIX + channel]) >> (shift + 8u)) {
                    atomicAdd(&local_bins[channel * 256u + ((key >> shift) & 255u)], 1u);
                }
            }
        }
    }
    workgroupBarrier();
    for (var bin = lane; bin < 768u; bin += 256u) {
        let counted = atomicLoad(&local_bins[bin]);
        if counted != 0u {
            atomicAdd(&selection[bin], counted);
        }
    }
}

// After a histogram pass: the digit holding each channel's remaining rank
// joins its prefix, and the histograms clear for the next pass. The first
// pass also records the sample count and the median's rank.
@compute @workgroup_size(1)
fn select_digit(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id != vec3<u32>(0u)) {
        return;
    }
    let shift = p.grid.w;
    if shift == 24u {
        var count = 0u;
        for (var bin = 0u; bin < 256u; bin++) {
            count += atomicLoad(&selection[bin]);
        }
        atomicStore(&tally[0], count);
        for (var channel = 0u; channel < 3u; channel++) {
            atomicStore(&selection[SELECT_PREFIX + channel], 0u);
            atomicStore(&selection[SELECT_RANK + channel], count / 2u);
        }
    }
    for (var channel = 0u; channel < 3u; channel++) {
        var rank = atomicLoad(&selection[SELECT_RANK + channel]);
        var digit = 0u;
        var found = false;
        for (var bin = 0u; bin < 256u; bin++) {
            let counted = atomicExchange(&selection[channel * 256u + bin], 0u);
            if !found {
                if rank < counted {
                    digit = bin;
                    found = true;
                } else {
                    rank -= counted;
                }
            }
        }
        atomicStore(&selection[SELECT_RANK + channel], rank);
        atomicOr(&selection[SELECT_PREFIX + channel], digit << shift);
    }
}

// The upper medians (hue°, lightness, chroma) the selection fixed.
fn medians() -> vec3<f32> {
    return vec3<f32>(
        from_key(atomicLoad(&selection[SELECT_PREFIX])),
        from_key(atomicLoad(&selection[SELECT_PREFIX + 1u])),
        from_key(atomicLoad(&selection[SELECT_PREFIX + 2u])),
    );
}

@compute @workgroup_size(1)
fn statistics_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id != vec3<u32>(0u)) {
        return;
    }
    stats[0] = 0.0;
    let count = atomicLoad(&tally[0]);
    let selected = atomicLoad(&tally[1]);
    if count < u32(p.admission.w) || f32(count) / f32(max(selected, 1u)) < p.admission.z {
        return;
    }
    let median = medians();
    let hue = median.x;
    let chroma = median.z;
    let line = p.cloud.z;
    let deviation = hue - line;
    if chroma > p.refusal.x || abs(deviation) > p.refusal.y {
        return;
    }
    if abs(deviation) <= p.refusal.w + p.cloud.w {
        return;
    }
    let excess = sign(deviation) * max(abs(deviation) - p.refusal.w, 0.0);
    let rotation = clamp(
        -excess * clamp(p.axis.w / 100.0, 0.0, 1.0),
        -p.refusal.z,
        p.refusal.z
    );
    stats[0] = rotation * 0.01745329252;
    let hue_radians = hue * 0.01745329252;
    stats[1] = cos(hue_radians);
    stats[2] = sin(hue_radians);
}

@compute @workgroup_size(16, 16)
fn rotate_skin(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    let index = id.y * p.dims.x + id.x;
    let weight = weights[index];
    let rgb = frame[index].rgb;
    if !finite_scalar(weight) || !finite_vec3(rgb) || weight <= 0.0001 || stats[0] == 0.0 {
        return;
    }
    let lab = linear_rgb_to_oklab(rgb);
    let chroma = length(lab.yz);
    if !finite_vec3(lab) || !finite_scalar(chroma) || chroma < p.admission.y {
        return;
    }
    let normalized = lab.yz / chroma;
    let axis_cosine = clamp(dot(normalized, p.axis.xy), -1.0, 1.0);
    if axis_cosine < p.axis.z {
        return;
    }
    let cloud_cosine = clamp(dot(normalized, vec2<f32>(stats[1], stats[2])), -1.0, 1.0);
    let membership = smoothstep_reference(p.cloud.y, p.cloud.x, cloud_cosine);
    if membership <= 0.0 {
        return;
    }
    let angle = stats[0] * membership * clamp(weight, 0.0, 1.0);
    let sine = sin(angle);
    let cosine = cos(angle);
    frame[index] = vec4<f32>(
        oklab_to_linear_rgb(vec3<f32>(
            lab.x,
            lab.y * cosine - lab.z * sine,
            lab.y * sine + lab.z * cosine
        )),
        frame[index].a
    );
}

// The independent upper medians of the admitted skin as (admitted, lightness,
// chroma, hue°); admitted is 0 where the CPU analysis refuses: too few skin
// samples, or creative light.
fn admitted_medians() -> vec4<f32> {
    let count = atomicLoad(&tally[0]);
    let selected = atomicLoad(&tally[1]);
    if count < u32(p.admission.w) || f32(count) / f32(max(selected, 1u)) < p.admission.z {
        return vec4<f32>(0.0);
    }
    let median = medians();
    if median.y <= 0.0 || median.z > p.refusal.x || abs(median.x - p.cloud.z) > p.refusal.y {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(1.0, median.y, median.z, median.x);
}

// The skin match's target: stats = [admitted, lightness, chroma, hue°].
@compute @workgroup_size(1)
fn target_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id != vec3<u32>(0u)) {
        return;
    }
    let target_skin = admitted_medians();
    stats[0] = target_skin.x;
    stats[1] = target_skin.y;
    stats[2] = target_skin.z;
    stats[3] = target_skin.w;
}

// The skin match's plan from the skin's medians and the target's (binding 6,
// written by target_finish): stats = [engaged, turn, lightness log-gain,
// chroma log-gain, median hue cos, sin, median chroma over median lightness].
@compute @workgroup_size(1)
fn match_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id != vec3<u32>(0u)) {
        return;
    }
    stats[0] = 0.0;
    let skin = admitted_medians();
    if skin.x == 0.0 || goal_skin[0] == 0.0 {
        return;
    }
    let lightness = skin.y;
    let chroma = skin.z;
    let hue = skin.w;
    let bound = p.goal.w;
    let turn = p.shares.x * ((goal_skin[3] - hue) * 0.01745329252);
    let log_lightness = p.shares.z * log(clamp(goal_skin[1] / lightness, 1.0 / bound, bound));
    let log_chroma = p.shares.y * log(clamp(goal_skin[2] / chroma, 1.0 / bound, bound));
    if turn == 0.0 && log_lightness == 0.0 && log_chroma == 0.0 {
        return;
    }
    stats[0] = 1.0;
    stats[1] = turn;
    stats[2] = log_lightness;
    stats[3] = log_chroma;
    let hue_radians = hue * 0.01745329252;
    stats[4] = cos(hue_radians);
    stats[5] = sin(hue_radians);
    stats[6] = chroma / lightness;
}

// p.cloud: membership cosines (full, none), then the saturation edges as
// shares of the skin's own (none, full).
@compute @workgroup_size(16, 16)
fn match_skin(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    let index = id.y * p.dims.x + id.x;
    let weight = weights[index];
    let rgb = frame[index].rgb;
    if !finite_scalar(weight) || !finite_vec3(rgb) || weight <= 0.0001 || stats[0] == 0.0 {
        return;
    }
    let lab = linear_rgb_to_oklab(rgb);
    let chroma = length(lab.yz);
    if !finite_vec3(lab) || !finite_scalar(chroma) || chroma <= p.admission.y || lab.x <= 0.0 {
        return;
    }
    let cloud_cosine = clamp(dot(lab.yz, vec2<f32>(stats[4], stats[5])) / chroma, -1.0, 1.0);
    let membership = smoothstep_reference(p.cloud.y, p.cloud.x, cloud_cosine)
        * smoothstep_reference(p.admission.y, p.shares.w, chroma)
        * smoothstep_reference(p.cloud.z * stats[6], p.cloud.w * stats[6], chroma / lab.x);
    if membership <= 0.0 {
        return;
    }
    let share = membership * clamp(weight, 0.0, 1.0);
    let angle = stats[1] * share;
    let sine = sin(angle);
    let cosine = cos(angle);
    let gain = exp(stats[3] * share);
    frame[index] = vec4<f32>(
        oklab_to_linear_rgb(vec3<f32>(
            lab.x * exp(stats[2] * share),
            (lab.y * cosine - lab.z * sine) * gain,
            (lab.y * sine + lab.z * cosine) * gain
        )),
        frame[index].a
    );
}

// atan2 to f32 precision (Cephes atanf): FXC (DX12) lowers the atan2
// intrinsic to an approximation about 1e-4 rad off, which moved hues across
// thresholds the CPU and Vulkan agree on.
fn atan_f32(t: f32) -> f32 {
    let a = abs(t);
    var x = a;
    var base = 0.0;
    if (a > 2.414213562) {
        base = 1.570796327;
        x = -1.0 / a;
    } else if (a > 0.414213562) {
        base = 0.785398163;
        x = (a - 1.0) / (a + 1.0);
    }
    let z = x * x;
    let r = (((8.05374449538e-2 * z - 1.38776856032e-1) * z + 1.99777106478e-1) * z
        - 3.33329491539e-1) * z * x + x;
    return sign(t) * (base + r);
}

fn atan2_f32(y: f32, x: f32) -> f32 {
    if (x == 0.0) {
        return sign(y) * 1.570796327;
    }
    let r = atan_f32(y / x);
    if (x > 0.0) {
        return r;
    }
    if (y >= 0.0) {
        return r + 3.141592654;
    }
    return r - 3.141592654;
}
