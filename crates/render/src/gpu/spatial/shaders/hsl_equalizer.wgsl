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
// Port of darktable colorequal.c/colorequal.cl and UCS22, GPL-3.0-or-later.
// Copyright darktable developers. Edits are soft-clipped to the working gamut.

struct Params {
    dims: vec4<u32>,
    control: vec4<u32>,
    values: vec4<f32>,
    input_matrix: array<vec4<f32>,3>,
    output_matrix: array<vec4<f32>,3>,
    gaussian: array<vec4<f32>,10>,
    // x: Plan::exposure_gain, the luminance weight's scene-linear gain.
    // y: Plan::ucs_gain, the gain on the luminance the UCS conversion reads;
    // z: its inverse, taken back on the way out.
    exposure: vec4<f32>,
};
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage,read_write> pixels: array<vec4<f32>>;
@group(0) @binding(2) var<storage,read_write> uv: array<vec4<f32>>;
@group(0) @binding(3) var<storage,read_write> hsb: array<vec4<f32>>;
@group(0) @binding(4) var<storage,read_write> covariance: array<vec4<f32>>;
@group(0) @binding(5) var<storage,read_write> fit_a: array<vec4<f32>>;
@group(0) @binding(6) var<storage,read_write> corrections: array<vec4<f32>>;
@group(0) @binding(7) var<storage,read_write> scratch: array<vec4<f32>>;
@group(0) @binding(9) var<storage,read_write> output_pixels: array<vec4<f32>>;
@group(0) @binding(8) var<storage,read> tables: array<vec4<f32>>;

fn lightness(y: f32) -> f32 {
    let hat=pow(max(y,0.0),0.631651345306265);
    return 2.098883786377*hat/(hat+1.12426773749357);
}
fn xy_to_uv(x:f32,y:f32) -> vec2<f32> {
    let d=0.318707282433486*x+2.16743692732158*y+0.291320554395942;
    let u=(-0.783941002840055*x+0.277512987809202*y+0.153836578598858)/d;
    let v=(0.745273540913283*x-0.205375866083878*y-0.165478376301988)/d;
    let us=1.39656225667*u/(abs(u)+1.49217352929);
    let vs=1.4513954287*v/(abs(v)+1.52488637914);
    return vec2<f32>(-1.124983854323892*us-0.980483721769325*vs,1.86323315098672*us+1.971853092390862*vs);
}
fn convert_input(p:vec3<f32>) -> vec4<f32> {
    let xyz=vec3<f32>(dot(P.input_matrix[0].xyz,p),dot(P.input_matrix[1].xyz,p),dot(P.input_matrix[2].xyz,p));
    let sum=xyz.x+xyz.y+xyz.z;
    var xy=vec2<f32>(0.3127,0.3290);
    if sum>0.0 { xy=xyz.xy/sum; }
    let maxc=max(p.x,max(p.y,p.z));
    let minc=min(p.x,min(p.y,p.z));
    var sat=0.0;
    if maxc>1.52587890625e-5 && maxc-minc>1.52587890625e-5 { sat=(maxc-minc)/maxc; }
    return vec4<f32>(xy_to_uv(xy.x,xy.y),lightness(xyz.y*P.exposure.y),sat);
}
fn to_hsb(u:vec4<f32>) -> vec4<f32> {
    let c=15.932993652962535*pow(u.z,0.6523997524738018)*pow(dot(u.xy,u.xy),0.6007557017508491)/P.values.x;
    let b=u.z/P.values.x*(pow(c,1.33654221029386)+1.0);
    var s=0.0;
    if b>0.0 { s=c/b; }
    var hue=0.0;
    if any(u.xy!=vec2<f32>(0.0)) { hue=atan2(u.y,u.x); }
    return vec4<f32>(hue,s,b,0.0);
}
fn soft_clip(x:f32, soft:f32, hard:f32) -> f32 {
    let norm=hard-soft;
    if x>soft && norm>0.0 { return soft+(1.0-exp(-(x-soft)/norm))*norm; }
    return min(x,hard);
}
fn gamut_map(h:vec4<f32>, gamut_m2:f32, input_m2:f32) -> vec4<f32> {
    let c=h.y*h.z;
    let l=h.z/(pow(c,1.33654221029386)+1.0)*P.values.x;
    if l<=0.0 { return h; }
    let scale=15.932993652962535*pow(l,0.6523997524738018)/P.values.x;
    let m=pow(c/scale,0.8322850678616855);
    let gamut=sqrt(gamut_m2);
    let own=sqrt(input_m2);
    let limited=soft_clip(m,max(0.8*gamut,own),max(gamut,own));
    if limited>=m { return h; }
    let cl=scale*pow(limited*limited,0.6007557017508491);
    let b=l/P.values.x*(pow(cl,1.33654221029386)+1.0);
    return vec4<f32>(h.x,cl/b,b,h.w);
}
fn shift_lightness(h:vec4<f32>, ev:f32) -> vec4<f32> {
    let c=h.y*h.z;
    let l=h.z/(pow(c,1.33654221029386)+1.0)*P.values.x;
    if l<=0.0 || ev==0.0 || l>=2.098883786377 { return h; }
    let grey=pow(pow(1.12426773749357*l/(2.098883786377-l),1.5831518565279648),1.0/3.0);
    let shifted=grey*exp2(ev*pow(min(grey*grey*grey*P.exposure.x/0.223,1.0),0.75)/3.0);
    let goal=lightness(shifted*shifted*shifted);
    let cl=c*pow(goal/l,0.6523997524738018);
    let b=goal/P.values.x*(pow(cl,1.33654221029386)+1.0);
    var s=0.0;
    if b>0.0 { s=cl/b; }
    return vec4<f32>(h.x,s,b,h.w);
}
fn limit_brightening(h:vec4<f32>, input_l:f32) -> vec4<f32> {
    let c=h.y*h.z;
    let l=h.z/(pow(c,1.33654221029386)+1.0)*P.values.x;
    if l<=input_l || l<=0.0 { return h; }
    let hard=max(input_l,P.values.x);
    var limited=input_l;
    if hard>input_l { limited=soft_clip(l,input_l+0.8*(hard-input_l),hard); }
    let cl=c*pow(limited/l,0.6523997524738018);
    let b=limited/P.values.x*(pow(cl,1.33654221029386)+1.0);
    var s=0.0;
    if b>0.0 { s=cl/b; }
    return vec4<f32>(h.x,s,b,h.w);
}
fn to_rgb(h:vec4<f32>, original:vec3<f32>) -> vec3<f32> {
    let c=h.y*h.z;
    let l=clamp(h.z/(pow(c,1.33654221029386)+1.0)*P.values.x,0.0,2.09885);
    var m=0.0;
    if l>0.0 { m=pow(c*P.values.x/(15.932993652962535*pow(l,0.6523997524738018)),0.8322850678616855); }
    let u=m*cos(h.x);
    let v=m*sin(h.x);
    let us=-5.037522385190711*u-2.504856328185843*v;
    let vs=4.760029407436461*u+2.874012963239247*v;
    let un=-1.49217352929*us/(abs(us)-1.39656225667);
    let vn=-1.52488637914*vs/(abs(vs)-1.4513954287);
    let xd=0.167171472114775*un+0.141299802443708*vn-0.00801531300850582;
    let yd=-0.150959086409163*un-0.155185060382272*vn-0.00843312433578007;
    let d=0.940254742367256*un+vn-0.0256325967652889;
    let condition=abs(yd)/max(abs(xd)+abs(d-xd-yd),1.17549435e-38);
    if condition<=0.005 { return original; }
    let y=pow(1.12426773749357*l/(2.098883786377-l),1.5831518565279648)*P.exposure.z;
    let xyz=vec3<f32>(y*xd/yd,y,y*(d-xd-yd)/yd);
    let result=vec3<f32>(dot(P.output_matrix[0].xyz,xyz),dot(P.output_matrix[1].xyz,xyz),dot(P.output_matrix[2].xyz,xyz));
    if condition>=0.01 { return result; }
    let t=(condition-0.005)/0.005;
    let blend=t*t*(3.0-2.0*t);
    return original+blend*(result-original);
}
fn weight(s:f32) -> f32 {
    let x=4096.0*(1.0+clamp(s,-1.0,1.0-1.0/4096.0));
    let i=u32(floor(x));
    let a=tables[512u+i/4u][i%4u];
    let b=tables[512u+(i+1u)/4u][(i+1u)%4u];
    return a+(x-f32(i))*(b-a);
}
fn lookup(hue:f32) -> vec4<f32> {
    let x=512.0*(hue+3.141592653589793)/6.283185307179586;
    let base=floor(x);
    let i=u32(i32(base))&511u;
    return tables[i]+(x-base)*(tables[(i+1u)&511u]-tables[i]);
}
fn outer(u:vec4<f32>) -> vec4<f32> { return vec4<f32>(u.x*u.x,u.x*u.y,u.x*u.y,u.y*u.y); }
fn fit(c:vec4<f32>,corr:vec4<f32>,eps:f32) -> vec4<f32> {
    let s=c+vec4<f32>(eps,0.0,0.0,eps);
    let det=s.x*s.w-s.y*s.z;
    if abs(det)<=4.76837158203125e-7 { return vec4<f32>(0.0); }
    let inv=vec4<f32>(s.w,-s.y,-s.z,s.x)/det;
    return vec4<f32>(dot(corr.xy,inv.xy),dot(corr.xy,inv.zw),dot(corr.zw,inv.xy),dot(corr.zw,inv.zw));
}
fn gradient(i:u32) -> f32 {
    let w=P.dims.x;
    let h=P.dims.y;
    if w<3u || h<3u { return 0.0; }
    let k=clamp(i/w,1u,h-2u)*w+clamp(i%w,1u,w-2u);
    let gx=47.0/255.0*(uv[k-w-1u].w-uv[k-w+1u].w+uv[k+w-1u].w-uv[k+w+1u].w)+162.0/255.0*(uv[k-1u].w-uv[k+1u].w);
    let gy=47.0/255.0*(uv[k-w-1u].w-uv[k+w-1u].w+uv[k-w+1u].w-uv[k+w+1u].w)+162.0/255.0*(uv[k-w].w-uv[k+w].w);
    let g=max(length(vec2<f32>(gx,gy))-0.02,0.0);
    return P.values.y*g*g;
}

@compute @workgroup_size(16,16)
fn equalize(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x>=P.dims.x || gid.y>=P.dims.y { return; }
    let i=gid.y*P.dims.x+gid.x;
    let source_index=(gid.y+P.dims.z)*P.dims.x+gid.x;
    switch P.control.x {
        case 0u: { uv[i]=convert_input(pixels[source_index].xyz); }
        case 1u: { covariance[i]=outer(uv[i]); }
        case 2u: {
            let u=uv[i];
            let c=covariance[i]-outer(u);
            let a=fit(c,c,1e-5);
            fit_a[i]=a;
            hsb[i]=vec4<f32>(u.x-dot(a.xy,u.xy),u.y-dot(a.zw,u.xy),0.0,0.0);
        }
        case 3u: {
            let u=uv[i];
            let a=fit_a[i];
            let cv=vec2<f32>(dot(a.xy,u.xy),dot(a.zw,u.xy))+hsb[i].xy;
            uv[i]=vec4<f32>(u.xy+weight(u.w-0.06)*(cv-u.xy),u.zw);
        }
        case 4u: {
            let u=uv[i];
            var h=to_hsb(u);
            let boosts=lookup(h.x);
            var saturation_weight=clamp(h.y/0.05,0.0,1.0);
            // Perceptual math (control.z): upstream's brightness weighted by S.
            if P.control.z==1u { saturation_weight=h.y; }
            var c=vec4<f32>(boosts.x,boosts.y,saturation_weight*(boosts.z-1.0),0.0);
            if h.y*h.z<=1.52587890625e-5 { c=vec4<f32>(0.0,1.0,0.0,0.0); }
            c.w=dot(u.xy,u.xy);
            h.w=gradient(i);
            hsb[i]=h;
            corrections[i]=c;
            covariance[i]=outer(u);
            fit_a[i]=vec4<f32>(u.xy*c.y,u.xy*c.z);
        }
        case 5u: {
            let u=uv[i];
            let c=corrections[i];
            let cov=covariance[i]-outer(u);
            let corr=fit_a[i]-vec4<f32>(u.xy*c.y,u.xy*c.z);
            let a=fit(cov,corr,1e-6);
            fit_a[i]=a;
            covariance[i]=vec4<f32>(c.y-dot(a.xy,u.xy),c.z-dot(a.zw,u.xy),0.0,0.0);
        }
        case 6u: {
            let source_y=gid.y+P.dims.z;
            if source_y<P.dims.w || source_y>=P.control.w { return; }
            output_pixels[source_index]=pixels[source_index];
            let u=uv[i];
            let a=fit_a[i];
            var h=hsb[i];
            let sat=1.0+(dot(a.xy,u.xy)+covariance[i].x-1.0)*weight(u.w-0.06);
            let bright=(dot(a.zw,u.xy)+covariance[i].y)*(1.0-clamp(h.w,0.0,1.0))*weight(u.w-P.values.z);
            h.x+=corrections[i].x;
            h.y=max(0.0,h.y*(1.0+2.0*(sat-1.0)));
            if P.values.w>0.0 { h.y=0.0; }
            if P.control.z==1u { h.z=max(0.0,h.z*(1.0+8.0*bright)); }
            else { h=shift_lightness(h,select(3.3,5.4,bright<0.0)*bright); }
            h=gamut_map(h,lookup(h.x).w,corrections[i].w);
            h=limit_brightening(h,u.z);
            let result=to_rgb(h,pixels[source_index].xyz);
            if u.z>0.0 && all(abs(result)<=vec3<f32>(3.402823466e38)) { output_pixels[source_index]=vec4<f32>(result,pixels[source_index].w); }
        }
        default: {}
    }
}

// Parallel evaluation of the recursive Gaussian impulse response. Tail cutoff
// exp(-30) lies below f32 rounding; CPU/native oracle retains the recurrence.
// Each workgroup stages its 16 lines along the blur axis, the taps clamped to
// the plane and in value exactly as a direct read, then sums them in the same
// order: the result is the direct convolution's.
const BLUR_TILE: u32 = 16u;
// The kernel uniform holds 40 taps: a radius of at most 19, so 54 texels are
// staged per line. The line stride is one more: down the columns adjacent
// threads read adjacent lines, and an odd stride spreads them over the banks.
const BLUR_SPAN: u32 = 55u;
var<workgroup> blur_lines: array<vec4<f32>, 880>;

@compute @workgroup_size(16,16)
fn gaussian(
    @builtin(global_invocation_id) gid:vec3<u32>,
    @builtin(local_invocation_id) lid:vec3<u32>,
    @builtin(workgroup_id) wid:vec3<u32>,
) {
    let radius=i32(P.control.w);
    let vertical=P.control.z==0u;
    // `line` is the thread's row (horizontal) or column (vertical) in the
    // tile, `lane` its position along the blur axis.
    let line=select(lid.y,lid.x,vertical);
    let lane=i32(select(lid.x,lid.y,vertical));
    let origin=vec2<i32>(wid.xy*BLUR_TILE);
    let span=i32(BLUR_TILE)+2*radius;
    for(var i=lane;i<span;i+=i32(BLUR_TILE)) {
        var x:i32;
        var y:i32;
        if vertical {
            x=min(origin.x+i32(line),i32(P.dims.x)-1);
            y=clamp(origin.y-radius+i,0,i32(P.dims.y)-1);
        } else {
            x=clamp(origin.x-radius+i,0,i32(P.dims.x)-1);
            y=min(origin.y+i32(line),i32(P.dims.y)-1);
        }
        blur_lines[line*BLUR_SPAN+u32(i)]=clamp(uv[u32(y)*P.dims.x+u32(x)],vec4<f32>(-1e9),vec4<f32>(1e9));
    }
    workgroupBarrier();
    if gid.x>=P.dims.x || gid.y>=P.dims.y { return; }
    let index=gid.y*P.dims.x+gid.x;
    var sum=vec4<f32>(0.0);
    for(var offset=-radius;offset<=radius;offset++) {
        let k=u32(radius-offset);
        let weight=P.gaussian[k/4u][k%4u];
        sum+=blur_lines[line*BLUR_SPAN+u32(lane+radius+offset)]*weight;
    }
    // The first axis writes the intermediate plane, whose unmasked channels
    // the second axis discards: only a masked second axis keeps the
    // destination's other channels.
    if vertical || P.control.y==15u {
        scratch[index]=sum;
        return;
    }
    let mask=vec4<bool>((P.control.y&1u)!=0u,(P.control.y&2u)!=0u,(P.control.y&4u)!=0u,(P.control.y&8u)!=0u);
    scratch[index]=select(scratch[index],sum,mask);
}
