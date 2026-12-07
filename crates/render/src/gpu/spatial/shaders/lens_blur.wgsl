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

// Relative defocus mirrors operators/lens_blur/depth.rs pass for pass, including
// focused-edge protection: `reduce` and `far_gather` build the far field on cells
// of `dims.w` px, `gather` runs the near gather and mixes in the far field.
// Uniform blur preparation/composition surrounds the shared Gaussian kernel.
struct Params {
    dims: vec4<u32>,
    grid: vec4<u32>,
    controls: vec4<f32>,
    focus_range: vec4<f32>,
    normals: array<vec4<f32>, 6>,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> output: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> depth: array<f32>;
@group(0) @binding(4) var<storage, read_write> planes: array<f32>;
@group(0) @binding(5) var<storage, read_write> cells: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> cell_radius: array<f32>;
@group(0) @binding(7) var<storage, read_write> far: array<vec4<f32>>;

const NEAR_REACH: f32 = 16.0;

fn boost(rgb: vec3<f32>) -> vec3<f32> {
    // Calibrated Rec.709 luma, bit-identical to the CPU arm's `color::REC709_LUMA`
    // in operators/lens_blur.rs, not the working-space Rec.2020 weights
    // (0.2627/0.6780/0.0593): switching them moves pixels.
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return rgb * (1.0 + p.controls.w * 2.0 * max(luma - p.controls.z, 0.0) / max(1.0 - p.controls.z, 0.001));
}
fn radius_at(i: u32) -> f32 {
    return p.controls.x * max(abs(depth[i] - p.controls.y) - p.focus_range.x, 0.0);
}
// Coverage of a tap by the aperture, as `Aperture::weight`: Euclidean distance
// for the circle, the farthest edge plane for a polygon.
fn aperture_weight(dx: i32, dy: i32, support: f32) -> f32 {
    var distance = sqrt(f32(dx * dx + dy * dy));
    if p.dims.z > 0u {
        var farthest = -3.4e38;
        for (var k = 0u; k < p.dims.z; k++) {
            let pair = p.normals[k / 2u];
            let normal = select(pair.xy, pair.zw, (k & 1u) == 1u);
            farthest = max(farthest, f32(dx) * normal.x + f32(dy) * normal.y);
        }
        distance = farthest + support * (1.0 - p.focus_range.y);
    }
    return clamp(support - distance, 0.0, 1.0);
}
fn far_share(radius: f32) -> f32 {
    let t = clamp((radius - NEAR_REACH * 0.5) / (NEAR_REACH * 0.5), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
// Far field at the centre of frame pixel `xy` with defocus `radius`, as
// `FarField::sample`: bilinear weights times coverage times radius similarity;
// `w` is the confidence of the sample.
fn far_sample(xy: vec2<u32>, radius: f32) -> vec4<f32> {
    let cell = p.dims.w;
    let first = p.grid.zw / cell;
    let u = (vec2<f32>(xy + p.grid.zw) + 0.5) / f32(cell) - 0.5 - vec2<f32>(first);
    let lower = floor(u);
    let fraction = u - lower;
    let tolerance = max(radius * 0.5, NEAR_REACH * 0.5);
    var sum = vec3<f32>(0.0);
    var total = 0.0;
    for (var a = 0u; a < 2u; a++) {
        for (var b = 0u; b < 2u; b++) {
            let cy = u32(clamp(lower.y + f32(a), 0.0, f32(p.grid.y) - 1.0));
            let cx = u32(clamp(lower.x + f32(b), 0.0, f32(p.grid.x) - 1.0));
            let wy = select(1.0 - fraction.y, fraction.y, a == 1u);
            let wx = select(1.0 - fraction.x, fraction.x, b == 1u);
            let index = cy * p.grid.x + cx;
            let value = far[index];
            let distance = abs(cell_radius[index] * f32(cell) - radius);
            let similarity = clamp(1.0 - distance / tolerance, 0.0, 1.0);
            let weight = wx * wy * value.w * similarity;
            sum += value.xyz * weight;
            total += weight;
        }
    }
    if total <= 0.0 { return vec4<f32>(0.0); }
    return vec4<f32>(sum / total, min(total * 2.0, 1.0));
}
@compute @workgroup_size(16, 16)
fn reduce(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= p.grid.xy) { return; }
    let cell = p.dims.w;
    let start = (gid.xy + p.grid.zw / cell) * cell;
    let lo = vec2<u32>(max(vec2<i32>(start) - vec2<i32>(p.grid.zw), vec2<i32>(0)));
    let hi = min(start + cell - p.grid.zw, p.dims.xy);
    var sum = vec3<f32>(0.0);
    var radius = 0.0;
    var members = 0.0;
    for (var y = lo.y; y < hi.y; y++) {
        for (var x = lo.x; x < hi.x; x++) {
            let j = y * p.dims.x + x;
            let r = radius_at(j);
            if r <= NEAR_REACH * 0.5 { continue; }
            sum += boost(source[j].xyz);
            radius += r;
            members += 1.0;
        }
    }
    let c = gid.y * p.grid.x + gid.x;
    if members == 0.0 {
        cells[c] = vec4<f32>(0.0);
        cell_radius[c] = 0.0;
        return;
    }
    let area = hi - lo;
    cells[c] = vec4<f32>(sum / members, members / f32(area.x * area.y));
    cell_radius[c] = radius / members / f32(cell);
}
@compute @workgroup_size(16, 16)
fn far_gather(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= p.grid.xy) { return; }
    let c = gid.y * p.grid.x + gid.x;
    if cells[c].w == 0.0 {
        far[c] = vec4<f32>(0.0);
        return;
    }
    let radius = cell_radius[c];
    let search = i32(floor(radius * p.focus_range.z));
    var sum = vec3<f32>(0.0);
    var count = 0.0;
    for (var dy = -search; dy <= search; dy++) {
        for (var dx = -search; dx <= search; dx++) {
            let xy = clamp(vec2<i32>(gid.xy) + vec2<i32>(dx, dy), vec2<i32>(0), vec2<i32>(p.grid.xy) - vec2<i32>(1));
            let j = u32(xy.y) * p.grid.x + u32(xy.x);
            let weight = aperture_weight(dx, dy, min(radius, cell_radius[j])) * cells[j].w;
            if weight == 0.0 { continue; }
            sum += cells[j].xyz * weight;
            count += weight;
        }
    }
    far[c] = vec4<f32>(sum / count, cells[c].w);
}
@compute @workgroup_size(16, 16)
fn gather(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= p.dims.xy) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let radius = radius_at(i);
    if radius < 1.0 { output[i] = source[i]; return; }
    var far_value = vec3<f32>(0.0);
    var share = 0.0;
    if p.dims.w > 1u && far_share(radius) > 0.0 {
        let sample = far_sample(gid.xy, radius);
        far_value = sample.xyz;
        share = far_share(radius) * sample.w;
    }
    var blurred = vec3<f32>(0.0);
    if share < 1.0 {
        // The near gather stands in where the cells hold no like defocus.
        let near = min(radius, NEAR_REACH);
        let search = i32(floor(near * p.focus_range.z));
        var sum = vec3<f32>(0.0);
        var count = 0.0;
        for (var dy = -search; dy <= search; dy++) {
            for (var dx = -search; dx <= search; dx++) {
                let xy = clamp(vec2<i32>(gid.xy) + vec2<i32>(dx, dy), vec2<i32>(0), vec2<i32>(p.dims.xy) - vec2<i32>(1));
                let j = u32(xy.y) * p.dims.x + u32(xy.x);
                // A one-pixel aperture edge keeps subpixel depth resampling continuous.
                let weight = aperture_weight(dx, dy, min(near, radius_at(j)));
                if weight == 0.0 { continue; }
                sum += boost(source[j].xyz) * weight;
                count += weight;
            }
        }
        blurred = sum / count * (1.0 - share);
    }
    if share > 0.0 { blurred += far_value * share; }
    let blend = clamp(radius - 1.0, 0.0, 1.0);
    output[i] = vec4<f32>(source[i].xyz + (blurred - source[i].xyz) * blend, source[i].w);
}
@compute @workgroup_size(16, 16)
fn prepare(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= p.dims.xy) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let rgb = boost(source[i].xyz);
    planes[i] = rgb.x; planes[n + i] = rgb.y; planes[2u * n + i] = rgb.z;
}
@compute @workgroup_size(16, 16)
fn compose(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= p.dims.xy) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    output[i] = vec4<f32>(planes[i], planes[n + i], planes[2u * n + i], output[i].w);
}
