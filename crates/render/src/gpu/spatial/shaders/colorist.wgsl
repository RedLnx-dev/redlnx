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
// Colorist pointwise math, the twin of `operators/colour/colorist/`: the six
// colours move on the AP1 pixel, Depth and the skin weight read the incoming
// Rec.2020 one. `moves[k]`: xyz the displacement of AP1 vertex k (R, Y, G, C,
// B, M), w its sector half-width in degrees. `values`: saturation factor, Depth
// amount, skin amount. `luminance`: xyz the Rec.2020 luminance read on an AP1
// pixel. `skin_hue`: Oklab centre, half-width at full weight and at zero, in
// degrees. `skin_band`: the C/L band. `levels`: the skin's Oklab L ceiling in
// the pixel's exposure in xy, the C/L of full Depth in z.

struct ColoristParams {
    moves: array<vec4<f32>, 6>,
    values: vec4<f32>,
    luminance: vec4<f32>,
    skin_hue: vec4<f32>,
    skin_band: vec4<f32>,
    levels: vec4<f32>,
};

// range::hue_chroma: hexagonal hue in degrees and max - min.
fn colorist_hue_chroma(c: vec3<f32>) -> vec2<f32> {
    let maximum = max(c.r, max(c.g, c.b));
    let chroma = maximum - min(c.r, min(c.g, c.b));
    if (chroma <= 0.0) {
        return vec2<f32>(0.0);
    }
    var sector: f32;
    if (maximum == c.r) {
        sector = positive_mod((c.g - c.b) / chroma, 6.0);
    } else if (maximum == c.g) {
        sector = (c.b - c.r) / chroma + 2.0;
    } else {
        sector = (c.r - c.g) / chroma + 4.0;
    }
    return vec2<f32>(sector * 60.0, chroma);
}

// range::weight.
fn colorist_weight(hue_chroma: vec2<f32>, centre: f32, half_width: f32) -> f32 {
    let distance = positive_mod(hue_chroma.x - centre, 360.0);
    return hue_chroma.y * max(1.0 - min(distance, 360.0 - distance) / half_width, 0.0);
}

// depth::apply; `full` is the Oklab C/L of full Depth.
fn colorist_depth(moved: vec3<f32>, input: vec3<f32>, depth: f32, full: f32) -> vec3<f32> {
    let lab = linear_rgb_to_oklab(input);
    var content = 0.0;
    if (lab.x > 1e-6) {
        content = min(length(lab.yz) / lab.x / full, 1.0);
    }
    return moved * (1.0 - depth * content * content);
}

// skin::likelihood_lab.
fn colorist_skin_likelihood_lab(
    lab: vec3<f32>,
    hue_window: vec3<f32>,
    band: vec4<f32>,
    ceiling: vec2<f32>,
) -> f32 {
    let chroma = length(lab.yz);
    if (lab.x <= 1e-6 || chroma <= 1e-6) {
        return 0.0;
    }
    let distance = positive_mod(degrees(atan2(lab.z, lab.y)) - hue_window.x + 180.0, 360.0) - 180.0;
    let hue = smoothstep_reference(hue_window.z, hue_window.y, abs(distance));
    let s = chroma / lab.x;
    let light = 1.0 - smoothstep_reference(ceiling.x, ceiling.y, lab.x);
    return hue * smoothstep_reference(band.x, band.y, s) * (1.0 - smoothstep_reference(band.z, band.w, s)) * light;
}

// skin::keep.
fn colorist_skin_keep(skin_amount: f32, skin: f32) -> f32 {
    if (skin_amount < 0.0) {
        return 1.0 + skin_amount * (1.0 - skin);
    }
    return 1.0 - skin_amount * skin;
}

// skin::likelihood.
fn colorist_skin(c: vec3<f32>, params: ColoristParams) -> f32 {
    return colorist_skin_likelihood_lab(
        linear_rgb_to_oklab(c),
        params.skin_hue.xyz,
        params.skin_band,
        params.levels.xy,
    );
}

fn apply_colorist(source: vec4<f32>, params: ColoristParams) -> vec4<f32> {
    let c = source.rgb;
    let ap1 = REC2020_TO_AP1 * c;
    let hue_chroma = colorist_hue_chroma(ap1);
    // A by-value array takes no runtime index; the local copy does.
    var moves = params.moves;
    var moved = ap1;
    for (var k = 0; k < 6; k++) {
        moved += colorist_weight(hue_chroma, 60.0 * f32(k), moves[k].w) * moves[k].xyz;
    }
    let y = dot(moved, params.luminance.xyz);
    moved = vec3<f32>(y) + (moved - vec3<f32>(y)) * params.values.x;
    moved = colorist_depth(AP1_TO_REC2020 * moved, c, params.values.y, params.levels.z);
    let skin = colorist_skin(c, params);
    let keep = colorist_skin_keep(params.values.z, skin);
    return vec4<f32>(bound_push_to_ap1(c, c + keep * (moved - c)), source.a);
}
