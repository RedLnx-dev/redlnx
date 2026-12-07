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
// darktable cacorrect.c (GPL-3.0+), Martinec/Weyrich/RawTherapee contributors.
// CFA values stay in green-normalised WB space across both correction iterations.
// Tile polynomials are evaluated by the shared f64 CPU oracle before upload.

struct Params {
    w: u32, h: u32, tiles_x: u32, tiles_y: u32,
    pattern: vec4<u32>, wb: vec4<f32>,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> mosaic: array<f32>;
@group(0) @binding(2) var<storage, read_write> output: array<f32>;
@group(0) @binding(3) var<storage, read_write> green: array<f32>;
@group(0) @binding(4) var<storage, read_write> opt: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read_write> estimates: array<f32>;
@group(0) @binding(6) var<storage, read> shifts: array<vec4<f32>>;
const EPS: f32 = 0.00001;
const TILE: u32 = 112u;

fn colour(q: vec2<u32>) -> u32 { return p.pattern[(q.y & 1u)*2u + (q.x & 1u)]; }
// Branch-free and with one remainder: the estimator inlines ~160 of these, and
// FXC (DX12) took 88 s to compile it with the early return, 16 s like this.
fn mirror(i: i32, n: u32) -> u32 {
    let period = max(i32(2u*n)-2, 1);
    let r = i % period;
    let j = select(r, r + period, r < 0);
    return select(u32(select(period-j, j, j < i32(n))), 0u, n <= 1u);
}
fn index(q: vec2<i32>) -> u32 { return mirror(q.y, p.h)*p.w + mirror(q.x, p.w); }
fn m(q: vec2<i32>) -> f32 { return mosaic[index(q)]; }
fn g(q: vec2<i32>) -> f32 { return green[index(q)]; }
// Division rounding near a flat patch can flip the correction's sign gate.
fn divide(n: f32, d: f32) -> f32 {
    let q=n/d;
    if d==0.0 || abs(d)>3.402823e38 || abs(n)>3.402823e38 { return q; }
    return q+fma(-q,d,n)/d;
}
fn weight(q: vec2<i32>, d: vec2<i32>) -> f32 {
    let v = EPS + abs(m(q-d)-m(q+d)) + abs(m(q)-m(q+2*d)) + abs(m(q+d)-m(q+3*d));
    return divide(1.0,v*v);
}
fn lerp4(v: vec4<f32>, f: vec2<f32>) -> f32 {
    let top = fma(v.y-v.x,f.x,v.x);
    let bottom = fma(v.w-v.z,f.x,v.z);
    return fma(bottom-top,f.y,top);
}
fn green_bilinear(q: vec2<u32>, shift: vec2<f32>) -> f32 {
    // Retain subpixel bits independently of the absolute image coordinate.
    let offset = floor(shift);
    let base = vec2<i32>(q)+vec2<i32>(offset);
    return lerp4(vec4<f32>(g(base), g(base+vec2<i32>(1,0)), g(base+vec2<i32>(0,1)), g(base+vec2<i32>(1,1))), shift-offset);
}
fn shift_at(q: vec2<u32>) -> vec2<f32> {
    let v = shifts[(q.y/TILE)*p.tiles_x + q.x/TILE];
    return select(v.xy, v.zw, colour(q)==2u).yx;
}

@compute @workgroup_size(16,16)
fn normalize(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i = id.y*p.w+id.x;
    output[i] = mosaic[i]*p.wb[colour(id.xy)];
}
@compute @workgroup_size(16,16)
fn interpolate_green(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i = id.y*p.w+id.x;
    if colour(id.xy)==1u { green[i]=mosaic[i]; return; }
    let q = vec2<i32>(id.xy);
    let wu=weight(q, vec2<i32>(0,-1));
    let wd=weight(q, vec2<i32>(0,1));
    let wl=weight(q, vec2<i32>(-1,0));
    let wr=weight(q, vec2<i32>(1,0));
    // Center the mean, matching the CPU's exact flat-neighbourhood invariant.
    let up=m(q+vec2<i32>(0,-1));
    let difference=fma(wr,m(q+vec2<i32>(1,0))-up,fma(wl,m(q+vec2<i32>(-1,0))-up,wd*(m(q+vec2<i32>(0,1))-up)));
    green[i]=up+divide(difference,wu+wd+wl+wr);
}
@compute @workgroup_size(16,16)
fn optical(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i=id.y*p.w+id.x;
    if colour(id.xy)==1u { opt[i]=vec2<f32>(0.0); return; }
    let shifted=green_bilinear(id.xy,shift_at(id.xy));
    opt[i]=vec2<f32>(shifted-mosaic[i],shifted);
}
// In place: a photosite reads only its own mosaic value, and its
// neighbours only through `opt`, which the optical pass already wrote.
@compute @workgroup_size(16,16)
fn correct(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i=id.y*p.w+id.x;
    if colour(id.xy)==1u { return; }
    let own=output[i];
    let local=-shift_at(id.xy)*0.5;
    let base=vec2<i32>(id.xy)+2*vec2<i32>(floor(local));
    let a=opt[index(base)];
    let b=opt[index(base+vec2<i32>(2,0))];
    let c=opt[index(base+vec2<i32>(0,2))];
    let d=opt[index(base+vec2<i32>(2,2))];
    let corners=vec4<f32>(a.x,b.x,c.x,d.x);
    var difference=lerp4(corners,local-floor(local));
    let old=green[i]-own;
    let candidate=green[i]-difference;
    var result=own;
    if abs(candidate-own) < 0.25*(candidate+own) {
        if abs(old)>abs(difference) { result=candidate; }
    } else {
        let weights=1.0/(vec4<f32>(EPS)+abs(vec4<f32>(green[i])-vec4<f32>(a.y,b.y,c.y,d.y)));
        let products=weights*corners;
        difference=(products.x+products.y+products.z+products.w)/(weights.x+weights.y+weights.z+weights.w);
        if abs(old)>abs(difference) { result=green[i]-difference; }
    }
    if old*difference < 0.0 { result=green[i]-0.5*(old+difference); }
    output[i]=result;
}
@compute @workgroup_size(16,16)
fn finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let i=id.y*p.w+id.x;
    let value=output[i]/p.wb[colour(id.xy)];
    output[i]=select(0.0,clamp(value,0.0,1.0),abs(value)<=3.402823e38);
}
