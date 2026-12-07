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

// Pro-Mist, Dark Orton and Crisp on the exposure-shifted encoded image; the
// recipes live in `operators/effect/diffusion.rs`. Needs effect_recipe.wgsl.

struct Params {
    dims: vec4<u32>,
    controls: vec4<f32>,
    luma_amount: vec4<f32>,
    // [ev_gain, 1 / ev_gain, linear_gain, mist_threshold]
    exposure: vec4<f32>,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> soft: array<f32>;
@group(0) @binding(3) var<storage, read_write> near: array<f32>;
@group(0) @binding(4) var<storage, read_write> far: array<f32>;

// diffusion::CRISP_MID_PIVOT
const CRISP_MID_PIVOT: f32 = 0.46;

fn highlight(encoded: vec3<f32>) -> vec3<f32> {
    let y = max(dot(encoded, p.luma_amount.xyz), 0.0);
    let gate = max(y - p.exposure.w, 0.0) / max(y, 1e-6);
    return max(vec3<f32>(y) + (encoded - vec3<f32>(y)) * p.controls.w, vec3<f32>(0.0)) * gate;
}

// diffusion::edge_safe
fn edge_safe(delta: f32, knee: f32) -> f32 {
    let r = delta / knee;
    return delta / (1.0 + r * r);
}

@compute @workgroup_size(16,16)
fn prepare_soft(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let e = recipe_encode(frame[i].xyz) * p.exposure.x;
    for (var c = 0u; c < 3u; c++) { soft[c*n+i] = e[c]; }
}
@compute @workgroup_size(16,16)
fn prepare_mist(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let e = recipe_encode(frame[i].xyz) * p.exposure.x;
    let light = highlight(e);
    for (var c = 0u; c < 3u; c++) {
        soft[c*n+i] = e[c];
        near[c*n+i] = light[c];
        far[c*n+i] = light[c];
    }
}
@compute @workgroup_size(16,16)
fn prepare_crisp(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let e = recipe_encode(frame[i].xyz) * p.exposure.x;
    for (var c = 0u; c < 3u; c++) {
        soft[c*n+i] = e[c];
        near[c*n+i] = e[c];
    }
}
@compute @workgroup_size(16,16)
fn compose_crisp(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let original = frame[i];
    let e = recipe_encode(original.xyz) * p.exposure.x;
    let soft_rgb = vec3<f32>(soft[i], soft[n+i], soft[2u*n+i]);
    let fine_rgb = vec3<f32>(near[i], near[n+i], near[2u*n+i]);
    let y = max(dot(e, p.luma_amount.xyz), 0.0);
    let soft_y = max(dot(soft_rgb, p.luma_amount.xyz), 0.0);
    let fine_y = max(dot(fine_rgb, p.luma_amount.xyz), 0.0);
    let pop_broad = edge_safe(y - soft_y, 0.16) * 0.85 * p.controls.x;
    let mid_offset = y - CRISP_MID_PIVOT;
    let mid_t = clamp(mid_offset / (1.0 - CRISP_MID_PIVOT), -1.0, 1.0);
    let mid_curve = mid_offset * (1.0 - mid_t * mid_t) * 0.22 * p.controls.x;
    let pop_fine = edge_safe(y - fine_y, 0.10) * 1.45 * p.controls.y;
    let guard = (y / (y + 0.04)) / (1.0 + max(y - 0.90, 0.0) * 4.0);
    let delta = p.luma_amount.w * guard * (pop_broad + mid_curve + pop_fine);
    var ratio = 1.0;
    if (y > 1e-4) {
        ratio = max(y + delta, 0.0) / y;
    }
    frame[i] = vec4<f32>(recipe_decode(e * ratio * p.exposure.y), original.w);
}
@compute @workgroup_size(16,16)
fn compose_dark(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let original = frame[i];
    let e = recipe_encode(original.xyz) * p.exposure.x;
    let blurred = vec3<f32>(soft[i],soft[n+i],soft[2u*n+i]);
    let y = max(dot(original.xyz,p.luma_amount.xyz),0.0) * p.exposure.z;
    let by = dot(blurred,p.luma_amount.xyz);
    let protect = p.controls.y * y / (y+0.5);
    let opacity = p.luma_amount.w * (1.0-protect);
    let layer = pow(max(vec3<f32>(by)+(blurred-vec3<f32>(by))*p.controls.z, vec3<f32>(0.0)), vec3<f32>(1.0+p.controls.x));
    let multiplied = recipe_multiply(e, layer);
    frame[i] = vec4<f32>(recipe_decode((e+(multiplied-e)*opacity)*p.exposure.y),original.w);
}
@compute @workgroup_size(16,16)
fn compose_mist(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y * p.dims.x + gid.x;
    let n = p.dims.x * p.dims.y;
    let original = frame[i];
    let e = recipe_encode(original.xyz) * p.exposure.x;
    let y = max(dot(original.xyz,p.luma_amount.xyz),0.0) * p.exposure.z;
    let guard = 1.0-p.controls.y*(0.18/(y+0.18));
    let own = highlight(e);
    let far_weight = 0.3+p.controls.x;
    var diffused = e;
    var glow = vec3<f32>(0.0);
    for (var c = 0u; c < 3u; c++) {
        let j = c*n+i;
        diffused[c] = e[c] + (soft[j]-e[c])*p.controls.z*guard;
        let spill = 0.7*near[j]+far_weight*far[j]-(0.7+far_weight)*own[c];
        glow[c] = recipe_light_layer(max(spill, 0.0))*guard;
    }
    let mist = recipe_screen(diffused, glow);
    frame[i] = vec4<f32>(recipe_decode((e+(mist-e)*p.luma_amount.w)*p.exposure.y),original.w);
}
