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
// Terminal soft proof -> CM -> OETF -> dither pass for UNORM offscreen and surface targets.
// The transparent pass clear remains outside the physical viewer clip.

struct DisplayParams {
    frame_w: u32,
    frame_h: u32,
    dither_mode: u32,
    cm_present: u32,
    surface_w: u32,
    surface_h: u32,
    img_x: i32,
    img_y: i32,
    img_w: u32,
    img_h: u32,
    m00: f32, m01: f32, m02: f32,
    m10: f32, m11: f32, m12: f32,
    m20: f32, m21: f32, m22: f32,
    overlay: u32,
    // Rotation cosine and sine, then the histogram's linear thresholds: above
    // `scope_readout::BLACK_CODE`, and code 255.
    rotation: vec4<f32>,
    backdrop: vec4<f32>,
    source_quad: array<vec4<f32>, 4>,
    // x marks clipped highlights, y clipped shadows, z applies the soft proof,
    // w is the width of a mark's stripe.
    clipping: vec4<u32>,
}

// A mark is striped in two tones: one colour alone disappears on a subject of
// that colour, and red and blue are not told apart by every eye. The highlights
// carry a dark stripe, the shadows a light one that leans the other way.
const CLIPPED_HIGHLIGHT = vec3<f32>(0.9, 0.16, 0.2);
const CLIPPED_HIGHLIGHT_STRIPE = vec3<f32>(0.15, 0.02, 0.03);
const CLIPPED_SHADOW = vec3<f32>(0.16, 0.42, 0.95);
const CLIPPED_SHADOW_STRIPE = vec3<f32>(0.66, 0.8, 1.0);
const OUT_OF_GAMUT = vec3<f32>(0.84, 0.25, 0.75);
const OUT_OF_GAMUT_STRIPE = vec3<f32>(0.18, 0.05, 0.16);

@group(0) @binding(0) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(1) var<uniform> params: DisplayParams;
// Encoded frame RGB to encoded proofed RGB; alpha past 1 is out of gamut.
@group(0) @binding(2) var proof_table: texture_3d<f32>;
@group(0) @binding(3) var proof_sampler: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var corners = array<vec2<f32>, 3>(
        vec2(-1.0, -1.0),
        vec2(3.0, -1.0),
        vec2(-1.0, 3.0),
    );
    var out: VsOut;
    out.position = vec4(corners[vi], 0.0, 1.0);
    return out;
}

fn ign(x: i32, y: i32) -> f32 {
    let gradient = fract(0.06711056 * f32(x) + 0.00583715 * f32(y));
    return fract(52.9829189 * gradient);
}

fn dither_noise(mode: u32, px: vec2<u32>) -> f32 {
    switch mode {
        case 1u: {
            return ign(i32(px.x), i32(px.y));
        }
        case 2u: {
            // A module-scope const array cannot be dynamically indexed; a
            // function-local one can. Values are digit-for-digit the output of
            // dither::bayer_table — the pattern-identity gate pins both sides.
            var bayer8 = array<f32, 64>(
                 0.0078125, 0.0234375, 0.0390625, 0.0546875, 0.0703125, 0.0859375, 0.1015625, 0.1171875,
                 0.1484375, 0.1328125, 0.1796875, 0.1640625, 0.2109375, 0.1953125, 0.2421875, 0.2265625,
                 0.2890625, 0.3046875, 0.2578125, 0.2734375, 0.3515625, 0.3671875, 0.3203125, 0.3359375,
                 0.4296875, 0.4140625, 0.3984375, 0.3828125, 0.4921875, 0.4765625, 0.4609375, 0.4453125,
                 0.5703125, 0.5859375, 0.6015625, 0.6171875, 0.5078125, 0.5234375, 0.5390625, 0.5546875,
                 0.7109375, 0.6953125, 0.7421875, 0.7265625, 0.6484375, 0.6328125, 0.6796875, 0.6640625,
                 0.8515625, 0.8671875, 0.8203125, 0.8359375, 0.7890625, 0.8046875, 0.7578125, 0.7734375,
                 0.9921875, 0.9765625, 0.9609375, 0.9453125, 0.9296875, 0.9140625, 0.8984375, 0.8828125,
            );
            return bayer8[(px.y % 8u) * 8u + (px.x % 8u)];
        }
        default: {
            return 0.5;
        }
    }
}

fn srgb_eotf3(code: vec3<f32>) -> vec3<f32> {
    return select(code / 12.92, pow((code + 0.055) / 1.055, vec3(2.4)), code > vec3(0.04045));
}

fn striped(p: vec2<f32>, lean: f32, tone: vec3<f32>, stripe: vec3<f32>) -> vec4<f32> {
    let along = fract((p.x + lean * p.y) / f32(2u * params.clipping.w));
    return vec4(select(stripe, tone, along < 0.5), 1.0);
}

// Bilinear on texel centres, in linear light: the resident tier is rarely the
// size it is drawn at, and a nearest read blocks it up when enlarged and
// aliases it when reduced. At 1:1 it reads the texel itself.
fn sample_frame(u: f32, v: f32) -> vec3<f32> {
    let w = params.frame_w;
    let h = params.frame_h;
    let fx = clamp(u * f32(w) - 0.5, 0.0, f32(w - 1u));
    let fy = clamp(v * f32(h) - 0.5, 0.0, f32(h - 1u));
    let x0 = u32(fx);
    let y0 = u32(fy);
    let x1 = min(x0 + 1u, w - 1u);
    let y1 = min(y0 + 1u, h - 1u);
    let t = vec2(fx - f32(x0), fy - f32(y0));
    let top = mix(frame[y0 * w + x0].rgb, frame[y0 * w + x1].rgb, t.x);
    let bottom = mix(frame[y1 * w + x0].rgb, frame[y1 * w + x1].rgb, t.x);
    return mix(top, bottom, t.y);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.position.xy;
    let origin = vec2(f32(params.img_x), f32(params.img_y));
    let size = vec2(f32(params.img_w), f32(params.img_h));
    let centre = origin + size * 0.5;
    let delta = p - centre;
    // Inverse-map the surface pixel into the resident frame. Positive angles
    // match CSS rotate in the viewer's y-down coordinate system.
    let sample_p = centre + vec2(
        params.rotation.x * delta.x + params.rotation.y * delta.y,
        -params.rotation.y * delta.x + params.rotation.x * delta.y,
    );
    if (sample_p.x < origin.x || sample_p.y < origin.y
        || sample_p.x >= origin.x + size.x
        || sample_p.y >= origin.y + size.y) {
        if (params.overlay == 1u) {
            discard;
        }
        return params.backdrop;
    }
    let u = (sample_p.x - origin.x) / size.x;
    let v = (sample_p.y - origin.y) / size.y;
    let x = min(u32(u * f32(params.frame_w)), params.frame_w - 1u);
    let y = min(u32(v * f32(params.frame_h)), params.frame_h - 1u);
    if (params.source_quad[0].z != 0.0) {
        let point = vec2(f32(x) / f32(max(params.frame_w - 1u, 1u)), f32(y) / f32(max(params.frame_h - 1u, 1u)));
        for (var i = 0u; i < 4u; i += 1u) {
            let a = params.source_quad[i].xy;
            let edge = params.source_quad[(i + 1u) % 4u].xy - a;
            let delta = point - a;
            if (edge.x * delta.y - edge.y * delta.x < -0.000001) {
                return params.backdrop;
            }
        }
    }
    var rgb = sample_frame(u, v);
    // The same 8-bit codes the histogram counts, before the monitor's matrix:
    // a highlight with any channel at 255, a shadow with all three at the tone
    // curve's black (`scope_readout::BLACK_CODE`).
    if (any(params.clipping.xy != vec2(0u))) {
        if (params.clipping.x == 1u && any(rgb >= params.rotation.www)) {
            return striped(p, 1.0, CLIPPED_HIGHLIGHT, CLIPPED_HIGHLIGHT_STRIPE);
        }
        if (params.clipping.y == 1u && all(rgb < params.rotation.zzz)) {
            return striped(p, -1.0, CLIPPED_SHADOW, CLIPPED_SHADOW_STRIPE);
        }
    }
    if (params.clipping.z == 1u) {
        let side = f32(textureDimensions(proof_table).x);
        let at = (srgb_oetf3(rgb) * (side - 1.0) + 0.5) / side;
        let proof = textureSampleLevel(proof_table, proof_sampler, at, 0.0);
        if (proof.a > 1.0) {
            return striped(p, 1.0, OUT_OF_GAMUT, OUT_OF_GAMUT_STRIPE);
        }
        rgb = srgb_eotf3(proof.rgb);
    }
    if (params.cm_present == 1u) {
        rgb = cm_apply(
            rgb,
            vec3(params.m00, params.m01, params.m02),
            vec3(params.m10, params.m11, params.m12),
            vec3(params.m20, params.m21, params.m22),
        );
    }
    let enc = srgb_oetf3(rgb);
    // Dither per surface pixel: on frame texels it is enlarged with the frame
    // into visible grain.
    let offset = dither_noise(params.dither_mode, vec2<u32>(p)) - 0.5;
    let dn = enc * 255.0 + offset;
    let quantized = floor(clamp(dn, vec3(0.0), vec3(255.0)) + 0.5) / 255.0;
    return vec4(quantized, 1.0);
}
