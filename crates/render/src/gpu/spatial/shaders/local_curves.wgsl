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
// Mirror of `operators::curve::local::apply`: same ordered mask compositor,
// same single spend of the partial weight, same refine-saturation mix. The
// expressions are written in the CPU arm's association so the two do not drift
// beyond the shared parity tolerance.
struct Params { dims:vec4<u32>, luma_refine:vec4<f32> }
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read_write> output:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> base:array<vec4<f32>>;
@group(0) @binding(3) var<storage,read> curved:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> weights:array<f32>;
@group(0) @binding(5) var<storage,read_write> plane:array<f32>;

// A selection plane as a four-channel frame, the layout a host upload of
// (w, w, w) writes, so the geometry kernels carry it as they carry the frame.
@compute @workgroup_size(16,16)
fn widen(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y { return; }
    let i=id.y*p.dims.x+id.x;
    output[i]=vec4<f32>(vec3<f32>(weights[i]),1.0);
}

// The first channel of a widened plane, back to one weight per pixel.
@compute @workgroup_size(16,16)
fn narrow(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y { return; }
    let i=id.y*p.dims.x+id.x;
    plane[i]=base[i].x;
}

@compute @workgroup_size(16,16)
fn composite(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y { return; }
    let i=id.y*p.dims.x+id.x;
    let w=clamp(weights[i],0.0,1.0);
    let original=base[i].rgb;
    if w<=0.0 {
        return;
    }
    // dims.z carries the curve flag: a neutral layer leaves the candidate bit
    // identical to the source, so it occludes lower layers without moving a
    // pixel of its own.
    var candidate=original;
    if p.dims.z!=0u {
        let curve=curved[i].rgb;
        var refined=curve;
        if p.luma_refine.w<1.0 {
            let delta=dot(curve,p.luma_refine.xyz)-dot(original,p.luma_refine.xyz);
            let preserved=original+vec3<f32>(delta);
            refined=preserved+p.luma_refine.w*(curve-preserved);
        }
        if w==1.0 { candidate=refined; }
        else { candidate=original+w*(refined-original); }
    }
    output[i]=vec4<f32>(candidate+(1.0-w)*(output[i].rgb-original),1.0);
}
