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
// darktable diffuse.c (GPL-3.0-or-later), sharpen demosaicing / AA filter.
// The channel-independent PDE matches operators/detail/demosaic_sharpen.rs.
struct Params {
    w:u32, h:u32, dw:u32, dh:u32, s:u32, radius:u32, pad0:u32, pad1:u32,
    f0:f32, f1:f32, f2:f32, f3:f32
}
@group(0) @binding(0) var<uniform> P:Params;
@group(0) @binding(1) var<storage,read> src:array<f32>;
@group(0) @binding(2) var<storage,read> aux:array<f32>;
@group(0) @binding(4) var<storage,read_write> dst:array<f32>;
@group(0) @binding(6) var<storage,read_write> rgba:array<vec4<f32>>;
@compute @workgroup_size(16,16,1)
fn extract(@builtin(global_invocation_id) id:vec3<u32>) {
    if(id.x>=P.w || id.y>=P.h) {return;}
    let i=id.y*P.w+id.x;dst[i]=rgba[i][P.dw];
}
@compute @workgroup_size(16,16,1)
fn store_channel(@builtin(global_invocation_id) id:vec3<u32>) {
    if(id.x>=P.w || id.y>=P.h) {return;}
    let i=id.y*P.w+id.x;rgba[i][P.dw]=src[i];
}
fn index(x:u32,y:u32,c:u32)->u32 { return y*P.w+x; }
@compute @workgroup_size(16,16,1)
fn blur(@builtin(global_invocation_id) id:vec3<u32>) {
    if(id.x>=P.w || id.y>=P.h) {return;}
    let taps=array<f32,5>(0.0625,0.25,0.375,0.25,0.0625);
    var value=0.0;
    for(var k=0u;k<5u;k++) {
        let offset=(i32(k)-2)*i32(P.s);
        var x=i32(id.x);var y=i32(id.y);
        if(P.radius==0u){x+=offset;}else{y+=offset;}
        x=clamp(x,0,i32(P.w)-1);y=clamp(y,0,i32(P.h)-1);
        value+=taps[k]*src[index(u32(x),u32(y),id.z)];
    }
    dst[index(id.x,id.y,id.z)]=value;
}
// The vertical blur of a level, which also stores the level's detail: the
// input (`aux`) minus the blurred value, without reading the blurred plane back.
@group(0) @binding(3) var<storage,read_write> detail:array<f32>;
@compute @workgroup_size(16,16,1)
fn blur_detail(@builtin(global_invocation_id) id:vec3<u32>) {
    if(id.x>=P.w || id.y>=P.h) {return;}
    let taps=array<f32,5>(0.0625,0.25,0.375,0.25,0.0625);
    var value=0.0;
    for(var k=0u;k<5u;k++) {
        let offset=(i32(k)-2)*i32(P.s);
        let x=i32(id.x);
        let y=clamp(i32(id.y)+offset,0,i32(P.h)-1);
        value+=taps[k]*src[index(u32(x),u32(y),id.z)];
    }
    let i=index(id.x,id.y,id.z);
    dst[i]=value;
    detail[i]=aux[i]-value;
}
fn isophote(dy:f32,dx:f32)->array<f32,9> {
    let magnitude=sqrt(dy*dy+dx*dx);
    var co=1.0;var si=0.0;
    if(magnitude!=0.0){co=dy/magnitude;si=dx/magnitude;}
    let c2=exp(-magnitude);
    let co2=co*co;let si2=si*si;let cross=co*si;
    let a00=co2+c2*si2;let a11=c2*co2+si2;let a01=(c2-1.0)*cross;
    let half=a01*0.5;
    return array<f32,9>(half,a11,-half,a00,-2.0*(a00+a11),a00,-half,a11,half);
}
fn convolve(a:array<f32,9>,kernel:array<f32,9>)->f32 {
    var result=0.0;
    for(var k=0u;k<9u;k++){result+=a[k]*kernel[k];}
    return result;
}
@compute @workgroup_size(16,16,1)
fn pde(@builtin(global_invocation_id) id:vec3<u32>) {
    if(id.x>=P.w || id.y>=P.h) {return;}
    var hf:array<f32,9>;var lf:array<f32,9>;
    for(var ny=0u;ny<3u;ny++){for(var nx=0u;nx<3u;nx++){
        let x=u32(clamp(i32(id.x)+(i32(nx)-1)*i32(P.s),0,i32(P.w)-1));
        let y=u32(clamp(i32(id.y)+(i32(ny)-1)*i32(P.s),0,i32(P.h)-1));
        let i=index(x,y,id.z);let k=ny*3u+nx;hf[k]=src[i];lf[k]=aux[i];
    }}
    let g=isophote((lf[7]-lf[1])*0.5,(lf[5]-lf[3])*0.5);
    let l=isophote((hf[7]-hf[1])*0.5,(hf[5]-hf[3])*0.5);
    let deriv=array<f32,4>(convolve(lf,g),convolve(lf,l),convolve(hf,g),convolve(hf,l));
    var variance=0.0;for(var k=0u;k<9u;k++){variance+=hf[k]*hf[k];}
    variance=1.0+variance*P.f1;
    var update=0.0;for(var k=0u;k<4u;k++){update+=deriv[k]*P.f0;}
    let i=index(id.x,id.y,id.z);dst[i]=src[i]+aux[i]+update/variance;
}
