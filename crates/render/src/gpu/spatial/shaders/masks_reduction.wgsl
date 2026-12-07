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
// Each logical output sums a bounded contiguous block, recursively reduced to one scalar.
struct Params{
    dims:vec4<u32>,a:vec4<f32>,b:vec4<f32>,c:vec4<f32>,d:vec4<f32>
}
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read> a:array<f32>;
@group(0) @binding(3) var<storage,read_write> out:array<f32>;
@compute @workgroup_size(16,16) fn edge(@builtin(global_invocation_id) id:vec3<u32>){
    if id.y!=0u || id.x*256u>=p.dims.x{
        return;
    }
    var sum=0.0;
    for(var i=id.x*256u;i<min((id.x+1u)*256u,p.dims.x);i++){
        sum+=a[i];
    }
    out[id.x]=sum;
}
@compute @workgroup_size(16,16) fn sum(@builtin(global_invocation_id) id:vec3<u32>){
    if id.y!=0u || id.x*256u>=p.dims.x{
        return;
    }
    var total=0.0;
    for(var i=id.x*256u;i<min((id.x+1u)*256u,p.dims.x);i++){
        total+=a[i];
    }
    if p.dims.y!=0u {
        total=1.0/max(total/p.a.y*p.a.x,0.000001);
    }
    out[id.x]=total;
}
