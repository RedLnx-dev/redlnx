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

struct SampleParams {
    sample_radius: vec4<f32>, // picked Oklab colour, sphere radius
    edit: vec4<f32>, // hue sin/cos, saturation, cube-root brightness
    variance: vec4<f32>, // scale around the picked colour, active, shape (0 sphere, 1 bars)
    hue_bars: vec4<f32>, // radians from the picked hue
    chroma_bars: vec4<f32>, // absolute Oklab chroma
    lightness_bars: vec4<f32>, // absolute Oklab lightness
    axes: vec4<f32>, // hue, chroma, lightness scales after the variance, active
}

struct Params {
    dims: vec4<u32>, // width, height, sample count
}

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> candidate: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> samples: array<SampleParams>;
@group(0) @binding(4) var<storage, read> parent_weights: array<f32>;
@group(0) @binding(5) var<storage, read_write> output_weights: array<f32>;

fn finite3(value: vec3<f32>) -> bool {
    return all(value == value) && all(abs(value) <= vec3<f32>(3.402823e38));
}

// Mirrors HUE_CONFIDENCE, rise, band and PointColorSelection::membership in
// operators/colour/native_point_color.rs.
const HUE_CONFIDENCE: f32 = 0.02;
const TAU: f32 = 6.2831855;

fn rise(edge0: f32, edge1: f32, value: f32) -> f32 {
    if edge1 <= edge0 {
        return select(0.0, 1.0, value >= edge1);
    }
    return smoothstep_reference(edge0, edge1, value);
}

fn band(value: f32, bar: vec4<f32>) -> f32 {
    return rise(bar.x, bar.y, value) * (1.0 - rise(bar.z, bar.w, value));
}

fn membership(sample: SampleParams, lab: vec3<f32>) -> f32 {
    let source = sample.sample_radius.xyz;
    if sample.variance.z == 0.0 {
        let radius = sample.sample_radius.w;
        return 1.0 - smoothstep_reference(0.55 * radius, radius, length(lab - source));
    }
    let pixel_chroma = length(lab.yz);
    let source_chroma = length(source.yz);
    let confidence = smoothstep_reference(0.0, HUE_CONFIDENCE, min(pixel_chroma, source_chroma));
    var hue_weight = 1.0;
    if confidence > 0.0 {
        var offset = atan2(lab.z, lab.y) - atan2(source.z, source.y);
        offset = offset - TAU * round(offset / TAU);
        hue_weight = 1.0 - confidence * (1.0 - band(offset, sample.hue_bars));
    }
    return hue_weight * band(pixel_chroma, sample.chroma_bars) * band(lab.x, sample.lightness_bars);
}

@compute @workgroup_size(16, 16)
fn native_point_color_weights(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    let index = id.y * p.dims.x + id.x;
    let rgb = source[index].rgb;
    if !finite3(rgb) {
        output_weights[index] = 0.0;
        return;
    }
    output_weights[index] = clamp(parent_weights[index], 0.0, 1.0)
        * membership(samples[0], linear_rgb_to_oklab(rgb));
}

struct Edited {
    rgb: vec3<f32>,
    changed: bool,
}

// Mirrors scale_axes in operators/colour/native_point_color.rs: the distance
// from `centre` scaled on hue (the shorter turn), chroma and lightness alone.
fn scale_axes(lab: vec3<f32>, centre: vec3<f32>, scales: vec3<f32>) -> vec3<f32> {
    let centre_hue = atan2(centre.z, centre.y);
    let centre_chroma = length(centre.yz);
    var turn = atan2(lab.z, lab.y) - centre_hue;
    turn = turn - TAU * round(turn / TAU);
    let angle = centre_hue + scales.x * turn;
    let radius = max(centre_chroma + scales.y * (length(lab.yz) - centre_chroma), 0.0);
    return vec3<f32>(
        centre.x + scales.z * (lab.x - centre.x),
        radius * cos(angle),
        radius * sin(angle),
    );
}

// Ordered sample edits of one pixel: membership read on `source_lab`, edits
// applied to the evolving candidate.
fn apply_samples(source_lab: vec3<f32>, candidate_rgb: vec3<f32>) -> Edited {
    var lab = vec3<f32>(0.0);
    var changed = false;
    for (var sample_index = 0u; sample_index < p.dims.z; sample_index++) {
        let sample = samples[sample_index];
        if sample.variance.y == 0.0 {
            continue;
        }
        let weight = membership(sample, source_lab);
        if weight <= 0.0 {
            continue;
        }
        if !changed {
            lab = linear_rgb_to_oklab(candidate_rgb);
            changed = true;
        }
        var relative = sample.sample_radius.xyz
            + sample.variance.x * (lab - sample.sample_radius.xyz);
        if sample.axes.w != 0.0 {
            relative = scale_axes(relative, sample.sample_radius.xyz, sample.axes.xyz);
        }
        let lightness = relative.x * sample.edit.w;
        let chroma = relative.yz * (sample.edit.w * sample.edit.z);
        let edited = vec3<f32>(
            lightness,
            chroma.x * sample.edit.y - chroma.y * sample.edit.x,
            chroma.x * sample.edit.x + chroma.y * sample.edit.y,
        );
        lab = mix(lab, edited, weight);
    }
    if changed {
        return Edited(oklab_to_linear_rgb(lab), true);
    }
    return Edited(candidate_rgb, false);
}

// Inside a mask: membership on the frozen pre-mask source.
@compute @workgroup_size(16, 16)
fn native_point_color(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    let index = id.y * p.dims.x + id.x;
    let source_rgb = source[index].rgb;
    let candidate_rgb = candidate[index].rgb;
    if !finite3(source_rgb) || !finite3(candidate_rgb) {
        return;
    }
    let edited = apply_samples(linear_rgb_to_oklab(source_rgb), candidate_rgb);
    if edited.changed {
        candidate[index] = vec4<f32>(edited.rgb, candidate[index].a);
    }
}

// The frame-wide row: each pixel is its own source, read before any edit.
@compute @workgroup_size(16, 16)
fn native_point_color_inplace(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.dims.x || id.y >= p.dims.y {
        return;
    }
    let index = id.y * p.dims.x + id.x;
    let rgb = candidate[index].rgb;
    if !finite3(rgb) {
        return;
    }
    let edited = apply_samples(linear_rgb_to_oklab(rgb), rgb);
    if edited.changed {
        candidate[index] = vec4<f32>(edited.rgb, candidate[index].a);
    }
}
