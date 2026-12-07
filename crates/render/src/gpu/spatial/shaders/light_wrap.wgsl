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

struct Params { dims: vec4<u32>, amount: vec4<f32> };
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage,read_write> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> weights: array<f32>;
@group(0) @binding(3) var<storage,read_write> light: array<f32>;
@compute @workgroup_size(16,16)
fn prepare(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y*p.dims.x+gid.x;
    let n = p.dims.x*p.dims.y;
    let outside = 1.0-clamp(weights[i],0.0,1.0);
    for (var c = 0u; c < 3u; c++) { light[c*n+i] = max(frame[i][c],0.0)*outside; }
    light[3u*n+i] = outside;
}
@compute @workgroup_size(16,16)
fn compose(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dims.x || gid.y >= p.dims.y) { return; }
    let i = gid.y*p.dims.x+gid.x;
    let n = p.dims.x*p.dims.y;
    let edge = clamp(weights[i],0.0,1.0)*p.amount.x;
    var out = frame[i];
    for (var c = 0u; c < 3u; c++) {
        out[c] += max(light[c*n+i]-max(out[c],0.0)*light[3u*n+i],0.0)*edge;
    }
    frame[i] = out;
}
