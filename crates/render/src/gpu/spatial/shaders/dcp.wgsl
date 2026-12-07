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

// DNG HSV tables and hue-preserving cubic profile curve; CPU oracle operators/dcp.rs.
struct Params {
    to: array<vec4<f32>,3>, from_prophoto: array<vec4<f32>,3>, dims:vec4<u32>,
    width:u32,height:u32,curve_len:u32,encoding:u32,
    gain:f32,scene_linear:u32,pad1:u32,pad2:u32,
}
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read_write> pixels:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> table:array<vec4<f32>>;
@group(0) @binding(3) var<storage,read> curve:array<f32>;
fn encode(x:f32)->f32 {if x<=0.0031308{return x*12.92;}return 1.055*pow(x,1.0/2.4)-0.055;}
fn decode(x:f32)->f32 {if x<=0.04045{return x/12.92;}return pow((x+0.055)/1.055,2.4);}
fn wrap(h:f32)->f32{return h-floor(h/6.0)*6.0;}
fn entry(v:u32,h:u32,s:u32)->vec3<f32>{return table[(v*p.dims.x+h)*p.dims.y+s].xyz;}
fn map_hsv(input:vec3<f32>)->vec3<f32>{
    var rgb=clamp(input,vec3(0.0),vec3(1.0));
    if p.scene_linear!=0u{rgb=max(input,vec3(0.0));}
    let hi=max(max(rgb.r,rgb.g),rgb.b);let lo=min(min(rgb.r,rgb.g),rgb.b);let delta=hi-lo;
    var hue=0.0;
    if delta>1e-10 {if hi==rgb.r {hue=(rgb.g-rgb.b)/delta;}else if hi==rgb.g{hue=2.0+(rgb.b-rgb.r)/delta;}else{hue=4.0+(rgb.r-rgb.g)/delta;}}
    hue=wrap(hue);var saturation=0.0;if hi>0.0{saturation=delta/hi;}
    var value=hi;if p.encoding!=0u{value=encode(value);}
    // Keep the scene value for the correction; only the LUT coordinate stops at white.
    let h=hue*f32(p.dims.x)/6.0;let s=saturation*f32(p.dims.y-1u);let v=min(value,1.0)*f32(p.dims.z-1u);
    let h0=min(u32(h),p.dims.x-1u);let h1=(h0+1u)%p.dims.x;
    let s0=min(u32(s),p.dims.y-2u);var v0=0u;var vt=0.0;
    if p.dims.z>1u{v0=min(u32(v),p.dims.z-2u);vt=v-f32(v0);}
    let v1=min(v0+1u,p.dims.z-1u);let ht=h-f32(h0);let st=s-f32(s0);
    var change=vec3(0.0);
    for(var vi=0u;vi<2u;vi++){let index_v=select(v0,v1,vi==1u);let wv=select(1.0-vt,vt,vi==1u);
        for(var hi_i=0u;hi_i<2u;hi_i++){let index_h=select(h0,h1,hi_i==1u);let wh=select(1.0-ht,ht,hi_i==1u);
            for(var si=0u;si<2u;si++){let ws=select(1.0-st,st,si==1u);change+=entry(index_v,index_h,s0+si)*wv*wh*ws;}
        }
    }
    let new_h=wrap(hue+change.x/60.0);let new_s=clamp(saturation*change.y,0.0,1.0);
    var new_v=max(value*change.z,0.0);
    if p.scene_linear==0u{new_v=clamp(value*change.z,0.0,1.0);}
    if p.encoding!=0u{new_v=decode(new_v);}
    let c=new_v*new_s;let x=c*(1.0-abs((new_h%2.0)-1.0));var out=vec3(c,0.0,x);
    switch u32(new_h){case 0u:{out=vec3(c,x,0.0);}case 1u:{out=vec3(x,c,0.0);}case 2u:{out=vec3(0.0,c,x);}case 3u:{out=vec3(0.0,x,c);}case 4u:{out=vec3(x,0.0,c);}default:{}}
    return out+vec3(new_v-c);
}
fn sample_curve(x:f32)->f32{let f=clamp(x,0.0,1.0)*f32(p.curve_len-1u);let i=u32(f);return mix(curve[i],curve[min(i+1u,p.curve_len-1u)],f-f32(i));}
fn map_tone(input:vec3<f32>)->vec3<f32>{
    let rgb=clamp(input,vec3(0.0),vec3(1.0));let lo=min(min(rgb.r,rgb.g),rgb.b);let hi=max(max(rgb.r,rgb.g),rgb.b);
    let a=sample_curve(lo);let b=sample_curve(hi);if hi-lo<1e-10{return vec3(a);}return vec3(a)+(rgb-vec3(lo))/(hi-lo)*(b-a);
}
@compute @workgroup_size(16,16)
fn apply_profile(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.width||id.y>=p.height{return;}let index=id.y*p.width+id.x;let original=pixels[index].xyz;
    var rgb=vec3(dot(p.to[0].xyz,original),dot(p.to[1].xyz,original),dot(p.to[2].xyz,original));
    if p.dims.x>0u{rgb=map_hsv(rgb);}if p.curve_len>0u{rgb=map_tone(rgb);}
    pixels[index]=vec4(vec3(dot(p.from_prophoto[0].xyz,rgb),dot(p.from_prophoto[1].xyz,rgb),dot(p.from_prophoto[2].xyz,rgb))*p.gain,1.0);
}
