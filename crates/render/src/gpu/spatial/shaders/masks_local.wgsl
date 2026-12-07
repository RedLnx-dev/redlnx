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
// Relative point edits precede compute-then-blend, matching the CPU mask consumer.
struct Params {
    dims:vec4<u32>,a:vec4<f32>,b:vec4<f32>,c:vec4<f32>,d:vec4<f32>
}
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read_write> frame:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> weights:array<f32>;
@group(0) @binding(3) var<storage,read> scratch:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> base:array<vec4<f32>>;
@compute @workgroup_size(16,16) fn point(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let w=weights[i];
    if w<=0.0001{
        return;
    }
    var rgb=frame[i].rgb;
    if abs(p.a.x)>0.001 || abs(p.a.y)>0.5 {
        let l=dot(rgb,vec3<f32>(0.2627,0.6780,0.0593));
        if l>0.000001 {
            var x=l*exp2(p.a.x);
            let contrast=p.a.y/100.0;
            if contrast!=0.0 && x>0.0 && x!=0.18 {
                let stops=log2(x/0.18);
                var displacement=stops;
                if stops>1.0 {
                    displacement=1.0+0.35*tanh((stops-1.0)/0.35);
                }
                x=0.18*exp2(stops+(exp2(0.62*contrast)-1.0)*displacement);
            }
            rgb*=1.0+(x/l-1.0)*w;
        }
    }
    // Temp and Tint: the CPU consumer's balance matrix, rows in b..d.
    if p.a.z>0.5 {
        let destination=vec3<f32>(dot(p.b.xyz,rgb),dot(p.c.xyz,rgb),dot(p.d.xyz,rgb));
        rgb+=(destination-rgb)*w;
    }
    frame[i]=vec4<f32>(rgb,frame[i].a);
}
@compute @workgroup_size(16,16) fn blend(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let w=weights[i];
    if w<=0.0001{
        return;
    }
    let weight=clamp(w,0.0,1.0);
    frame[i]=vec4<f32>(frame[i].rgb*(1.0-weight)+scratch[i].rgb*weight,frame[i].a);
}
@compute @workgroup_size(16,16) fn layer(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let lower=1.0-clamp(weights[i],0.0,1.0);
    frame[i]=vec4<f32>(scratch[i].rgb+lower*(frame[i].rgb-base[i].rgb),frame[i].a);
}
// `layer` while the accumulator is still the base: the base term is read from
// the accumulator, bit for bit the base it was copied to.
@compute @workgroup_size(16,16) fn layer_over_itself(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let lower=1.0-clamp(weights[i],0.0,1.0);
    let below=frame[i];
    let base_rgb=frame[i].rgb;
    frame[i]=vec4<f32>(scratch[i].rgb+lower*(below.rgb-base_rgb),below.a);
}
