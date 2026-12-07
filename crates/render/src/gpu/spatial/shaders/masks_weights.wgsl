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
// Scalar selections preserve the CPU's ordered fuzzy fold and leaf/parent refinement.
struct Params {
    dims: vec4<u32>, a:vec4<f32>, b:vec4<f32>, c:vec4<f32>, d:vec4<f32>,
    // A regional buffer: xy = its canvas origin, zw = the canvas; all zero =
    // the buffer is its own canvas.
    place: vec4<u32>
}
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read> frame:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read_write> output:array<f32>;
@group(0) @binding(3) var<storage,read> dabs:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read> source:array<f32>;
@group(0) @binding(5) var<storage,read> other:array<f32>;
@group(0) @binding(6) var<storage,read> dab_tile_ranges:array<vec2<u32>>;
@group(0) @binding(7) var<storage,read> dab_tile_indices:array<u32>;
fn canvas_dims()->vec2<u32> {
    return select(p.dims.xy, p.place.zw, p.place.z != 0u);
}
fn smooth_weight(t:f32)->f32 {
    let x=clamp(t,0.0,1.0);
    return x*x*(3.0-2.0*x);
}
fn band(x:f32,a:f32,b:f32,f:f32)->f32 {
    let lo=min(a,b);
    let hi=max(a,b);
    if x>=lo && x<=hi {
        return 1.0;
    }
    if f<=0.000001 {
        return 0.0;
    }
    if x<lo {
        return smooth_weight((x-lo+f)/f);
    }
    return smooth_weight((hi+f-x)/f);
}
fn encode(value:f32)->f32 {
    let x=clamp(value,0.0,1.0);
    if x<=0.0031308 {
        return 12.92*x;
    }
    return 1.055*pow(x,1.0/2.4)-0.055;
}
fn auto_mask_affinity(pixel_lab:vec3<f32>,reference:vec3<f32>)->f32 {
    let distance=length(pixel_lab-linear_rgb_to_oklab(reference));
    return 1.0-smooth_weight((distance-p.b.z)/(p.b.w-p.b.z));
}
fn range_weight(rgb:vec3<f32>)->f32 {
    if (p.dims.w & 5u)==0u {
        return 0.0;
    }
    let v=vec3<f32>(encode(rgb.r),encode(rgb.g),encode(rgb.b));
    var w=1.0;
    if (p.dims.w&1u)!=0u {
        var l=band(clamp(dot(v,vec3<f32>(0.2627,0.6780,0.0593)),0.0,1.0)*100.0,p.a.x,p.a.y,p.a.z);
        if (p.dims.w&2u)!=0u {
            l=1.0-l;
        }
        w*=l;
    }
    if (p.dims.w&4u)!=0u {
        let hi=max(v.r,max(v.g,v.b));
        let lo=min(v.r,min(v.g,v.b));
        let delta=hi-lo;
        let light=(hi+lo)*0.5;
        var h=0.0;
        var s=0.0;
        if delta>0.000001 {
            if light>0.5 {
                s=delta/(2.0-hi-lo);
            }
            else{
                s=delta/(hi+lo);
            }
            if abs(hi-v.r)<0.000001 {
                h=(v.g-v.b)/delta;
            }
            else if abs(hi-v.g)<0.000001 {
                h=(v.b-v.r)/delta+2.0;
            }
            else {
                h=(v.r-v.g)/delta+4.0;
            }
            h*=60.0;
            if h<0.0 {
                h+=360.0;
            }
        }
        var distance=h-p.b.x;
        distance-=floor(distance/360.0)*360.0;
        distance=min(distance,360.0-distance);
        var hue=0.0;
        let hw=max(p.b.y,0.0);
        let feather=max(p.b.z,0.0);
        if distance<=hw {
            hue=1.0;
        }
        else if distance<hw+feather {
            hue=smooth_weight((hw+feather-distance)/feather);
        }
        var color=hue*band(s*100.0,p.c.x,p.c.y,p.c.z);
        if (p.dims.w&8u)!=0u {
            color=1.0-color;
        }
        w*=color;
    }
    return clamp(w,0.0,1.0);
}
@compute @workgroup_size(MASK_WORKGROUP_EDGE,MASK_WORKGROUP_EDGE) fn generate(
    @builtin(global_invocation_id) id:vec3<u32>,
    @builtin(workgroup_id) group:vec3<u32>,
    @builtin(num_workgroups) groups:vec3<u32>
) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    // Shapes and dabs are canvas coordinates.
    let xy=vec2<f32>(id.xy+p.place.xy);
    var w=0.0;
    switch p.dims.z {
        case 1u:{
            // The offset turned back into the ellipse's own axes (b.yz = cos, sin).
            let o=xy-p.a.xy;
            let turned=vec2<f32>(o.x*p.b.y+o.y*p.b.z,o.y*p.b.y-o.x*p.b.z);
            let d=length(turned/vec2<f32>(p.a.w,1.0));
            if d<=p.b.x {
                w=1.0;
            }
            else if d<p.a.z {
                w=1.0-smooth_weight((d-p.b.x)/max(p.a.z-p.b.x,0.001));
            }
            if p.dims.w!=0u {
                w=1.0-w;
            }
        }
        case 2u:{
            w=1.0-smooth_weight(dot(xy-p.a.xy,p.a.zw)/p.b.x);
            if p.dims.w!=0u {
                w=1.0-w;
            }
        }
        case 3u:{
            w=range_weight(frame[i].rgb);
        }
        case 4u:{
            let range=dab_tile_ranges[group.y*groups.x+group.x];
            var pixel_lab=vec3<f32>(0.0);
            if p.a.y!=0.0 {
                pixel_lab=linear_rgb_to_oklab(frame[i].rgb);
            }
            for(var cursor=range.x;cursor<range.x+range.y;cursor++) {
                let j=dab_tile_indices[cursor];
                let a=dabs[j*2u];
                let b=dabs[j*2u+1u];
                let d=distance(xy,a.xy);
                var profile=0.0;
                if d<=b.x {
                    profile=1.0;
                }
                else if d<a.w {
                    profile=1.0-(d-b.x)/(a.w-b.x);
                }
                var affinity=1.0;
                if profile>0.0 && p.a.y!=0.0 {
                    // Auto Mask reads the pixel under the dab centre: a
                    // regional run never carries it (its centre is remote).
                    let reference_xy=vec2<u32>(clamp(floor(a.xy+vec2<f32>(0.5)),vec2<f32>(0.0),vec2<f32>(canvas_dims()-vec2<u32>(1u))));
                    let buffer_xy=min(reference_xy-min(reference_xy,p.place.xy),p.dims.xy-vec2<u32>(1u));
                    let reference_index=buffer_xy.y*p.dims.x+buffer_xy.x;
                    affinity=auto_mask_affinity(pixel_lab,frame[reference_index].rgb);
                }
                let s=a.z*profile*affinity;
                if s>0.0 {
                    if b.y!=0.0 {
                        w*=1.0-s;
                    }
                    else{
                        w+=s*(1.0-w);
                    }
                }
            }
            w*=p.a.x;
        }
        default:{
        }
    }
    output[i]=w;
}
// Full gather of every dab, without the spatial binning of `generate`: a
// reference entry point that no Rust code dispatches.
@compute @workgroup_size(MASK_WORKGROUP_EDGE,MASK_WORKGROUP_EDGE)
fn generate_gather_reference(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let xy=vec2<f32>(id.xy);
    var w=0.0;
    var pixel_lab=vec3<f32>(0.0);
    if p.a.y!=0.0 {
        pixel_lab=linear_rgb_to_oklab(frame[i].rgb);
    }
    for(var j=0u;j<p.dims.w;j++) {
        let a=dabs[j*2u];
        let b=dabs[j*2u+1u];
        let distance_to_dab=distance(xy,a.xy);
        var profile=0.0;
        if distance_to_dab<=b.x {
            profile=1.0;
        }
        else if distance_to_dab<a.w {
            profile=1.0-(distance_to_dab-b.x)/(a.w-b.x);
        }
        var affinity=1.0;
        if profile>0.0 && p.a.y!=0.0 {
            let reference_xy=vec2<u32>(clamp(floor(a.xy+vec2<f32>(0.5)),vec2<f32>(0.0),vec2<f32>(p.dims.xy-vec2<u32>(1u))));
            let reference_index=reference_xy.y*p.dims.x+reference_xy.x;
            affinity=auto_mask_affinity(pixel_lab,frame[reference_index].rgb);
        }
        let strength=a.z*profile*affinity;
        if strength>0.0 {
            if b.y!=0.0 {
                w*=1.0-strength;
            }
            else{
                w+=strength*(1.0-w);
            }
        }
    }
    output[i]=w*p.a.x;
}
@compute @workgroup_size(16,16) fn fold(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let a=output[i];
    let b=source[i];
    switch p.dims.z {
        case 0u:{
            output[i]=a+b-a*b;
        }
        case 1u:{
            output[i]=a*b;
        }
        case 2u:{
            output[i]=a*(1.0-b);
        }
        default:{
            output[i]=0.0;
        }
    }
}
@compute @workgroup_size(16,16) fn extreme(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    var v=select(1.0,0.0,p.a.x!=0.0);
    let radius=i32(p.dims.z);
    for(var offset=-radius;offset<=radius;offset++) {
        var pos=vec2<i32>(id.xy);
        if p.dims.w==0u {
            pos.x+=offset;
        }
        else{
            pos.y+=offset;
        }
        pos=clamp(pos,vec2<i32>(0),vec2<i32>(p.dims.xy)-1);
        let raw=source[u32(pos.y)*p.dims.x+u32(pos.x)];
        let x=select(0.0,clamp(raw,0.0,1.0),abs(raw)<=3.402823e38);
        if p.a.x!=0.0 {
            v=max(v,x);
        }
        else {
            v=min(v,x);
        }
    }
    output[id.y*p.dims.x+id.x]=v;
}
@compute @workgroup_size(16,16) fn subtract(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    output[i]=clamp(source[i]-other[i],0.0,1.0);
}
@compute @workgroup_size(16,16) fn clamp_weights(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let v=output[i];
    output[i]=select(0.0,clamp(v,0.0,1.0),abs(v)<=3.402823e38);
}
@compute @workgroup_size(16,16) fn sample_raster(@builtin(global_invocation_id) id:vec3<u32>) {
    if id.x>=p.dims.x || id.y>=p.dims.y {
        return;
    }
    // The raster maps onto the canvas; a regional pixel samples it at its
    // canvas position.
    let canvas=canvas_dims();
    let position=id.xy+p.place.xy;
    let xy=clamp((vec2<f32>(position)+0.5)*vec2<f32>(p.dims.zw)/vec2<f32>(canvas)-0.5,vec2<f32>(0.0),vec2<f32>(p.dims.zw)-1.0);
    var lo=vec2<u32>(floor(xy));
    var f=fract(xy);
    if p.c.x != 0.0 {
        let denominator=2u*canvas;
        let product=(2u*position+1u)*p.dims.zw;
        let numerator=min(max(product,canvas)-canvas,(p.dims.zw-1u)*denominator);
        lo=numerator/denominator;
        f=vec2<f32>(numerator%denominator)/vec2<f32>(denominator);
    }
    let hi=min(lo+1u,p.dims.zw-1u);
    let top=source[lo.y*p.dims.z+lo.x]*(1.0-f.x)+source[lo.y*p.dims.z+hi.x]*f.x;
    let bottom=source[hi.y*p.dims.z+lo.x]*(1.0-f.x)+source[hi.y*p.dims.z+hi.x]*f.x;
    var w=clamp(top*(1.0-f.y)+bottom*f.y,0.0,1.0);
    if p.b.w!=0.0 {
        w=band(w,p.b.x,p.b.y,p.b.z);
    }
    else{
        w=clamp(w*p.a.x,0.0,1.0);
        if p.a.y!=0.0 {
            w=1.0-w;
        }
    }
    output[id.y*p.dims.x+id.x]=w;
}
