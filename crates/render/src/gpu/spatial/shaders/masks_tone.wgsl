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
// The histogram selects an exact CPU-baked gain row; EV and frame remain resident.
struct MaskParams {
    dims:vec4<u32>,a:vec4<f32>,b:vec4<f32>,c:vec4<f32>,d:vec4<f32>
}
@group(0) @binding(0) var<uniform> p:MaskParams;
@group(0) @binding(1) var<storage,read_write> frame:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> ev:array<f32>;
@group(0) @binding(3) var<storage,read_write> bins:array<atomic<u32>>;
@group(0) @binding(4) var<storage,read> gains:array<f32>;
@group(0) @binding(5) var<storage,read> anchors:array<f32>;
@group(0) @binding(6) var<storage,read_write> selected:array<u32>;
// Histogram bin -> baked row. The anchor saturates at both ends of the bin
// sweep, so most bins share a row; the CPU owns that mapping because the CPU
// owns the anchor formula, and re-deriving the clamp here would be the second
// copy of it.
@group(0) @binding(7) var<storage,read> bin_rows:array<u32>;
@compute @workgroup_size(16,16) fn histogram(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let bin=min(u32(max((ev[i]-MIN_EV)*(f32(p.dims.w)/(MAX_EV-MIN_EV)),0.0)),p.dims.w-1u);
    atomicAdd(&bins[bin],1u);
}
@compute @workgroup_size(16,16) fn apply_tone(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let row=bin_rows[selected[0]];
    let anchor=anchors[row];
    let f=(ev[i]-MIN_EV)/(MAX_EV-MIN_EV)*f32(p.dims.z-1u);
    let index=min(u32(f),p.dims.z-2u);
    let fraction=f-f32(index);
    let offset=row*p.dims.z+index;
    var gain=gains[offset]+fraction*(gains[offset+1u]-gains[offset]);
    if p.a.x < -LEVER_EPS {
        let band_ev=min(ev[i]+anchor,MAX_EV);
        let headroom=highlight_headroom_ev(frame[i].rgb,band_ev,p.a.y,anchor);
        gain*=highlights_minus_gain(band_ev,headroom,p.a.x)/highlights_minus_gain(band_ev,band_ev,p.a.x);
    }
    frame[i]=vec4<f32>(frame[i].rgb*gain,frame[i].a);
}
@compute @workgroup_size(1) fn select_anchor(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id!=vec3<u32>(0u)){
        return;
    }
    let destination=u32(p.a.z*f32(p.dims.x*p.dims.y));
    var seen=0u;
    var row=p.dims.w-1u;
    for(var j=0u;j<p.dims.w;j++){
        seen+=atomicLoad(&bins[j]);
        if seen>=destination{
            row=j;
            break;
        }
    }
    selected[0]=row;
}
