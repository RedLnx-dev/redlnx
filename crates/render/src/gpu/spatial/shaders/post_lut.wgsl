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
// Post-develop 3D-LUT lookup on the display-linear seam. The cube is a storage
// buffer and the interpolation is written out by hand: a sampled 3D texture
// would interpolate with vendor-defined fixed-point weights, and the reference
// is `operators::lut3d::apply`'s f32 tetrahedral, the same six tetrahedra in the
// same order. `blend.y` = 1 marks a cube authored on sRGB-encoded values.

struct PostLutParams {
    dims: vec4<u32>,
    domain_min: vec4<f32>,
    inv_range: vec4<f32>,
    blend: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: PostLutParams;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> cube: array<vec4<f32>>;

fn lerp3(a: vec3<f32>, b: vec3<f32>, t: f32) -> vec3<f32> {
    return a + (b - a) * t;
}

fn srgb_encode(value: f32) -> f32 {
    let clamped = clamp(value, 0.0, 1.0);
    if (clamped <= 0.0031308) {
        return 12.92 * clamped;
    }
    return 1.055 * pow(clamped, 1.0 / 2.4) - 0.055;
}

fn srgb_decode(value: f32) -> f32 {
    if (value <= 0.04045) {
        return value / 12.92;
    }
    return pow((value + 0.055) / 1.055, 2.4);
}

@compute @workgroup_size(16, 16)
fn post_lut(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.dims.x || gid.y >= P.dims.y) {
        return;
    }
    let index = gid.y * P.dims.x + gid.x;
    let pixel = pixels[index];
    let rgb = pixel.rgb;
    let encoded = P.blend.y > 0.5;
    var input = rgb;
    if (encoded) {
        input = vec3<f32>(srgb_encode(rgb.r), srgb_encode(rgb.g), srgb_encode(rgb.b));
    }

    let size = P.dims.z;
    let last = f32(size - 1u);
    let coord = clamp((input - P.domain_min.rgb) * P.inv_range.rgb, vec3<f32>(0.0), vec3<f32>(1.0))
        * last;
    // Lower corner clamped to size-2 so the +1 neighbour stays in range; a
    // top-edge input then lands with fraction 1.0 on the upper corner.
    let low = min(vec3<u32>(floor(coord)), vec3<u32>(size - 2u));
    let frac = coord - vec3<f32>(low);

    let stride_g = size;
    let stride_b = size * size;
    let base = low.r + low.g * stride_g + low.b * stride_b;
    let c000 = cube[base].rgb;
    let c111 = cube[base + stride_b + stride_g + 1u].rgb;
    let dr = frac.r;
    let dg = frac.g;
    let db = frac.b;
    var c1: vec3<f32>;
    var c2: vec3<f32>;
    var w: vec4<f32>;
    if (dr > dg) {
        if (dg > db) {
            c1 = cube[base + 1u].rgb;
            c2 = cube[base + stride_g + 1u].rgb;
            w = vec4<f32>(1.0 - dr, dr - dg, dg - db, db);
        } else if (dr > db) {
            c1 = cube[base + 1u].rgb;
            c2 = cube[base + stride_b + 1u].rgb;
            w = vec4<f32>(1.0 - dr, dr - db, db - dg, dg);
        } else {
            c1 = cube[base + stride_b].rgb;
            c2 = cube[base + stride_b + 1u].rgb;
            w = vec4<f32>(1.0 - db, db - dr, dr - dg, dg);
        }
    } else if (db > dg) {
        c1 = cube[base + stride_b].rgb;
        c2 = cube[base + stride_b + stride_g].rgb;
        w = vec4<f32>(1.0 - db, db - dg, dg - dr, dr);
    } else if (db > dr) {
        c1 = cube[base + stride_g].rgb;
        c2 = cube[base + stride_b + stride_g].rgb;
        w = vec4<f32>(1.0 - dg, dg - db, db - dr, dr);
    } else {
        c1 = cube[base + stride_g].rgb;
        c2 = cube[base + stride_g + 1u].rgb;
        w = vec4<f32>(1.0 - dg, dg - dr, dr - db, db);
    }
    var mapped = w.x * c000 + w.y * c1 + w.z * c2 + w.w * c111;

    // The weight blends in the cube's own domain, as the host does.
    let weight = P.blend.x;
    if (weight < 1.0) {
        mapped = lerp3(input, mapped, weight);
    }
    if (encoded) {
        mapped = vec3<f32>(srgb_decode(mapped.r), srgb_decode(mapped.g), srgb_decode(mapped.b));
    }
    pixels[index] = vec4<f32>(mapped, pixel.a);
}
