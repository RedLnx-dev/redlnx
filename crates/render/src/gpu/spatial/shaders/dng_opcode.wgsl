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
// Mirrors the DNG List3 CPU oracle, including its headroom and warp clamp.
struct Params {
    src: vec4<u32>, dst: vec4<u32>, bounds: vec4<u32>, planes: vec4<u32>,
    map: vec4<u32>, grid: vec4<f32>, geometry: vec4<f32>,
    coefficients: array<vec4<f32>, 6>,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> image: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> gains: array<f32>;

fn gain_at(x: u32, y: u32, plane: u32) -> f32 {
    return gains[(y * p.map.x + x) * p.map.z + plane];
}

@compute @workgroup_size(16, 16)
fn gain_map(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.src.x || id.y >= p.src.y) { return; }
    let native = vec2<u32>(floor((vec2<f32>(id.xy) + vec2<f32>(0.5)) * vec2<f32>(p.src.zw) / vec2<f32>(p.src.xy)));
    if (native.x < p.bounds.x || native.y < p.bounds.y || native.x >= p.bounds.z || native.y >= p.bounds.w) { return; }
    if ((native.x - p.bounds.x) % p.planes.w != 0u || (native.y - p.bounds.y) % p.planes.z != 0u) { return; }
    let pos = clamp(((vec2<f32>(id.xy) + vec2<f32>(0.5)) / vec2<f32>(p.src.xy) - p.grid.zw) / p.grid.xy,
        vec2<f32>(0.0), vec2<f32>(p.map.xy - vec2<u32>(1u)));
    let lo = vec2<u32>(floor(pos));
    let hi = min(lo + vec2<u32>(1u), p.map.xy - vec2<u32>(1u));
    let t = pos - vec2<f32>(lo);
    var pixel = image[id.y * p.src.x + id.x];
    for (var c = 0u; c < 3u; c++) {
        if (c < p.planes.x || c - p.planes.x >= p.planes.y) { continue; }
        let plane = min(c - p.planes.x, p.map.z - 1u);
        let top = gain_at(lo.x, lo.y, plane) * (1.0 - t.x) + gain_at(hi.x, lo.y, plane) * t.x;
        let bottom = gain_at(lo.x, hi.y, plane) * (1.0 - t.x) + gain_at(hi.x, hi.y, plane) * t.x;
        pixel[c] = max(pixel[c] * (top * (1.0 - t.y) + bottom * t.y), 0.0);
    }
    image[id.y * p.src.x + id.x] = pixel;
}

@compute @workgroup_size(16, 16)
fn fix_vignette(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.src.x || id.y >= p.src.y) { return; }
    let delta = vec2<f32>(id.xy) + vec2<f32>(0.5) - p.geometry.xy;
    let r2 = min(dot(delta, delta) / (p.geometry.z * p.geometry.z), 1.0);
    var power = r2;
    var gain = 1.0;
    for (var i = 0u; i < 5u; i++) {
        gain += p.coefficients[i / 4u][i % 4u] * power;
        power *= r2;
    }
    let index = id.y * p.src.x + id.x;
    image[index] = vec4<f32>(max(image[index].rgb * gain, vec3<f32>(0.0)), 1.0);
}

fn sample_channel(pos: vec2<f32>, plane: u32) -> f32 {
    let xy = clamp(pos, vec2<f32>(0.0), vec2<f32>(p.src.xy - vec2<u32>(1u)));
    let lo = vec2<u32>(floor(xy));
    let hi = min(lo + vec2<u32>(1u), p.src.xy - vec2<u32>(1u));
    let t = xy - vec2<f32>(lo);
    let top = source[lo.y * p.src.x + lo.x][plane] * (1.0 - t.x) + source[lo.y * p.src.x + hi.x][plane] * t.x;
    let bottom = source[hi.y * p.src.x + lo.x][plane] * (1.0 - t.x) + source[hi.y * p.src.x + hi.x][plane] * t.x;
    return clamp(top * (1.0 - t.y) + bottom * t.y, 0.0, 1.0);
}

@compute @workgroup_size(16, 16)
fn warp_rectilinear(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= p.dst.x || id.y >= p.dst.y) { return; }
    let delta = (vec2<f32>(id.xy + p.dst.zw) - p.geometry.xy) / p.geometry.z;
    let r2 = min(dot(delta, delta), 1.0);
    let r4 = r2 * r2;
    var pixel = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    for (var c = 0u; c < 3u; c++) {
        let k = p.coefficients[2u * c];
        let t = p.coefficients[2u * c + 1u].xy;
        let radial = k.x + k.y * r2 + k.z * r4 + k.w * r4 * r2;
        let tx = 2.0 * t.x * delta.x * delta.y + t.y * (r2 + 2.0 * delta.x * delta.x);
        let ty = 2.0 * t.y * delta.x * delta.y + t.x * (r2 + 2.0 * delta.y * delta.y);
        pixel[c] = sample_channel(p.geometry.xy + (delta * radial + vec2<f32>(tx, ty)) * p.geometry.z, c);
    }
    image[id.y * p.dst.x + id.x] = pixel;
}
