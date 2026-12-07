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
// Exact probe quantiles use sorted finite keys; padding never joins either population.
struct Params{
    dims:vec4<u32>,a:vec4<f32>,b:vec4<f32>,c:vec4<f32>,d:vec4<f32>
}
@group(0) @binding(0) var<uniform> p:Params;
@group(0) @binding(1) var<storage,read_write> frame:array<vec4<f32>>;
@group(0) @binding(2) var<storage,read> source:array<f32>;
@group(0) @binding(3) var<storage,read_write> data:array<vec4<f32>>;
@group(0) @binding(4) var<storage,read_write> stats:array<f32>;
@group(0) @binding(5) var<storage,read_write> out:array<f32>;
// [marked probes]. A count is exact whatever order the threads land in, which is
// what lets the marking pass be one thread per probe instead of one thread total.
@group(0) @binding(6) var<storage,read_write> tally:array<atomic<u32>>;
// The frame's per-channel peak the shared `channel_min` pass took on every
// pixel, as non-negative f32 bits (`dehaze::frame_peak`).
@group(0) @binding(9) var<storage,read> peak_bits:array<u32>;
// Mirrors `dehaze::RECOVERY_BOUND_EPS`.
const RECOVERY_BOUND_EPS:f32=1.0e-3;
fn peak()->vec3<f32>{
    return vec3<f32>(bitcast<f32>(peak_bits[0]),bitcast<f32>(peak_bits[1]),bitcast<f32>(peak_bits[2]));
}
@group(0) @binding(7) var<storage,read> partial_in:array<vec4<f32>>;
@group(0) @binding(8) var<storage,read_write> partial_out:array<vec4<f32>>;
@compute @workgroup_size(16,16) fn probes(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    if i>=p.dims.w{
        return;
    }
    if i>=p.dims.z{
        data[i]=vec4<f32>(0.0,0.0,0.0,1e30);
        return;
    }
    let index=i*u32(p.a.x);
    data[i]=vec4<f32>(frame[index].rgb,source[index]);
}
// `dehaze::mark_clipped_probes`: a probe with a channel at or above `d.x` of that
// channel's peak gets dark `d.w`, before the sort ranks the haze population.
@compute @workgroup_size(16,16) fn mark_clipped(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    if i>=p.dims.z{
        return;
    }
    let limit=peak()*p.d.x;
    let v=data[i];
    if any(v.rgb>=limit){
        data[i].w=p.d.w;
    }
}
@compute @workgroup_size(16,16) fn sort_probes(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    if i>=p.dims.w{
        return;
    }
    let j=i^u32(p.b.y);
    if j<=i || j>=p.dims.w{
        return;
    }
    let a=data[i];
    let b=data[j];
    if (a.w>b.w)==((i&u32(p.b.x))==0u){
        data[i]=b;
        data[j]=a;
    }
}
// Read the quantile key before the marking pass overwrites `data[i].w`: one
// kernel doing both would race the element it reads the threshold from.
@compute @workgroup_size(1) fn brightness_critical(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id!=vec3<u32>(0u)){
        return;
    }
    stats[4]=data[u32(round(f32(p.dims.z-1u)*0.95))].w;
}
// One thread per probe. Each writes only its own element and the shared count is
// atomic, so the result is bit-identical to a serial sweep; one invocation
// walking the whole padded array stalls the device on large arrays.
@compute @workgroup_size(16,16) fn brightness_mark(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    if i>=p.dims.w{
        return;
    }
    let critical=stats[4];
    var v=data[i];
    if i<p.dims.z && v.w>=critical{
        v.w=v.x+v.y+v.z;
        atomicAdd(&tally[0],1u);
    }
    else{
        v.w=1e30;
    }
    data[i]=v;
}
@compute @workgroup_size(1) fn ambient_critical(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id!=vec3<u32>(0u)) || p.dims.w==0u{
        return;
    }
    let count=atomicLoad(&tally[0]);
    stats[5]=0.0;
    if count>0u{
        stats[5]=data[u32(round(f32(count-1u)*0.95))].w;
    }
}
@compute @workgroup_size(16,16) fn ambient_mark(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    if i>=p.dims.w{
        return;
    }
    var selected=vec4<f32>(0.0);
    if i<atomicLoad(&tally[0]){
        let v=data[i];
        if v.w>=stats[5]{
            selected=vec4<f32>(v.rgb,1.0);
        }
    }
    data[i]=selected;
}
@compute @workgroup_size(16,16) fn ambient_reduce_data(@builtin(global_invocation_id) id:vec3<u32>){
    let start=id.x*256u;
    if id.y!=0u || start>=p.dims.w{
        return;
    }
    var total=vec4<f32>(0.0);
    for(var i=start;i<min(start+256u,p.dims.w);i++){
        total+=data[i];
    }
    partial_out[id.x]=total;
}
@compute @workgroup_size(16,16) fn ambient_reduce_partial(@builtin(global_invocation_id) id:vec3<u32>){
    let start=id.x*256u;
    if id.y!=0u || start>=p.dims.z{
        return;
    }
    var total=vec4<f32>(0.0);
    for(var i=start;i<min(start+256u,p.dims.z);i++){
        total+=partial_in[i];
    }
    partial_out[id.x]=total;
}
@compute @workgroup_size(1) fn ambient_finish(@builtin(global_invocation_id) id:vec3<u32>){
    if any(id!=vec3<u32>(0u)){
        return;
    }
    let reduced=partial_in[0];
    let sum=reduced.rgb;
    let selected=reduced.w;
    // `dehaze::ambient_from_block_sums`: floor/ceiling `d.y`/`d.z`, half of A0's
    // chroma kept toward its luminance (`c.xyz` luma, `c.w` share), and the
    // haze level relative to twice the frame's peak.
    var a=vec3<f32>(clamp(stats[4],p.d.y,p.d.z));
    if selected>0.0{
        a=clamp(sum/selected,vec3<f32>(p.d.y),vec3<f32>(p.d.z));
    }
    let y=p.c.x*a.x+p.c.y*a.y+p.c.z*a.z;
    a=p.c.w*a+(1.0-p.c.w)*y;
    stats[0]=a.x;
    stats[1]=a.y;
    stats[2]=a.z;
    let top=peak();
    let frame_peak=max(top.x,max(top.y,top.z));
    var level=stats[4];
    if frame_peak>0.0{
        level=stats[4]/(2.0*frame_peak);
    }
    var distance=30.0;
    if level>0.000001{
        distance=clamp(-1.125*log(level),0.0,30.0);
    }
    stats[3]=clamp(exp(-p.a.z*distance),1.0/1024.0,1.0);
}
@compute @workgroup_size(16,16) fn normalize(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let c=frame[i].rgb/vec3<f32>(stats[0],stats[1],stats[2]);
    out[i]=max(min(c.x,min(c.y,c.z)),0.0);
}
@compute @workgroup_size(16,16) fn recover(@builtin(global_invocation_id) id:vec3<u32>){
    if id.x>=p.dims.x || id.y>=p.dims.y{
        return;
    }
    let i=id.y*p.dims.x+id.x;
    let a=vec3<f32>(stats[0],stats[1],stats[2]);
    let c=frame[i].rgb;
    // `dehaze::recovery_transmission`, on the plane `normalize` wrote.
    let bound=min(1.0+RECOVERY_BOUND_EPS-out[i],1.0);
    let t=max(clamp(source[i],stats[3],1.0),bound);
    frame[i]=vec4<f32>((c-a)/t+a,1.0);
}
