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
// Tile estimator from darktable cacorrect.c (GPL-3.0+), Martinec/Weyrich/RawTherapee.
// Compensated sums preserve the CPU f64 accumulator's low bits without f64 WGSL.
// The fixed reduction tree is independent of adapter subgroup size.

fn highpass(q: vec2<i32>, d: vec2<i32>) -> f32 {
    let center=g(q)-m(q);
    let ahead=g(q+4*d)-m(q+4*d);
    let behind=g(q-4*d)-m(q-4*d);
    return abs(abs(center-ahead)+abs(behind-center)-abs(behind-ahead));
}
fn lowpass(q: vec2<i32>, d: vec2<i32>) -> vec2<f32> {
    let gl=0.25*(2.0*g(q)+g(q+2*d)+g(q-2*d));
    let rb=0.25*(2.0*m(q)+m(q+2*d)+m(q-2*d));
    return vec2<f32>(EPS+abs(gl-rb),gl+rb);
}
fn terms(q: vec2<i32>, d: vec2<i32>) -> vec3<f32> {
    let side=d.yx;
    let delta=m(q)-g(q);
    let gd=0.3125*(g(q+d)-g(q-d))+0.09375*(g(q+d+side)-g(q-d+side)+g(q+d-side)-g(q-d-side));
    let hp=0.25*highpass(q,d)+0.125*(highpass(q+2*side,d)+highpass(q-2*side,d));
    let a=lowpass(q-2*d,d);
    let b=lowpass(q+2*d,d);
    let gradient=abs(hp)*(a.y+b.y)/(EPS+0.1*(a.y+b.y)+a.x+b.x);
    return vec3<f32>(gradient*delta*delta,gradient*gd*delta,gradient*gd*gd);
}
fn add_pair(a: vec2<f32>, b: f32) -> vec2<f32> {
    let sum=a.x+b;
    let v=sum-a.x;
    let error=(a.x-(sum-v))+(b-v)+a.y;
    let hi=sum+error;
    return vec2<f32>(hi,error-(hi-sum));
}
fn divide_pair(n: vec2<f32>, d: vec2<f32>) -> f32 {
    let q=n.x/d.x;
    let residual=fma(-q,d.x,n.x)+n.y-q*d.y;
    return q+residual/d.x;
}
var<workgroup> partials: array<array<vec2<f32>,12>,64>;

@compute @workgroup_size(64)
fn estimate(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let start=group.xy*TILE;
    var sums: array<vec2<f32>,12>;
    for(var j=lane; j<TILE*TILE; j+=64u) {
        let q=start+vec2<u32>(j%TILE,j/TILE);
        if q.x>=p.w || q.y>=p.h || colour(q)==1u { continue; }
        let ci=colour(q)>>1u;
        let v=terms(vec2<i32>(q),vec2<i32>(0,1));
        let h=terms(vec2<i32>(q),vec2<i32>(1,0));
        for(var k=0u;k<3u;k++) {
            let iv=ci*6u+k;
            let ih=ci*6u+3u+k;
            sums[iv]=add_pair(sums[iv],v[k]);
            sums[ih]=add_pair(sums[ih],h[k]);
        }
    }
    partials[lane]=sums;
    workgroupBarrier();
    for(var stride=32u;stride>0u;stride/=2u) {
        if lane<stride {
            for(var k=0u;k<12u;k++) {
                let other=partials[lane+stride][k];
                partials[lane][k]=add_pair(add_pair(partials[lane][k],other.x),other.y);
            }
        }
        workgroupBarrier();
    }
    if lane==0u {
        let base=(group.y*p.tiles_x+group.x)*5u;
        var weight=0.0;
        for(var ci=0u;ci<2u;ci++) {
            for(var direction=0u;direction<2u;direction++) {
                let k=ci*6u+direction*3u;
                let den=partials[0][k+2u].x;
                var shift=17.0;
                weight=0.0;
                if den>1.0e-10 {
                    shift=divide_pair(partials[0][k+1u],partials[0][k+2u]);
                    weight=divide_pair(partials[0][k+2u],add_pair(partials[0][k],EPS));
                }
                estimates[base+ci*2u+direction]=shift;
            }
        }
        estimates[base+4u]=weight;
    }
}
