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

// TreeNet's half-rounded overlap-add, mirrored from tree.rs::stitch_batch.
struct Params {
    w: u32, h: u32, x: u32, y: u32,
    slot: u32, packed_half: u32, row: u32, rows: u32,
    column: u32, columns: u32, row_zero: u32, row_linear: u32,
    column_zero: u32, column_linear: u32, scale: f32, amount: f32,
    out_width: u32, out_height: u32, left: u32, top: u32,
    offset_x: u32, offset_y: u32, gain: f32, highlight: f32,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> samples: array<u32>;
@group(0) @binding(2) var<storage, read_write> rgb: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> plane: array<f32>;
@group(0) @binding(4) var<storage, read> pattern: array<u32>;

// f32 -> f16 -> f32 with round-half-to-even and f16 subnormals kept, as the
// `half` crate does on the CPU. pack2x16float leaves both rounding and
// subnormals to the driver, which disagreed with the CPU by one f16 ulp.
fn half_round(v: f32) -> f32 {
    let magnitude = bitcast<u32>(v) & 0x7fffffffu;
    if magnitude >= 0x7f800000u { return v; }
    var rounded: f32;
    if magnitude < 0x38800000u {
        // Below the f16 normal range the quantum is 2^-24.
        rounded = round(v * 16777216.0) * 5.9604645e-8;
    } else {
        // An f16 normal keeps 10 fraction bits: quantum = 2^(exponent - 10).
        let exponent = magnitude & 0x7f800000u;
        let quantum = bitcast<f32>(exponent - (10u << 23u));
        let inverse = bitcast<f32>((254u << 23u) - exponent + (10u << 23u));
        rounded = round(v * inverse) * quantum;
    }
    if abs(rounded) >= 65536.0 {
        return bitcast<f32>((bitcast<u32>(v) & 0x80000000u) | 0x7f800000u);
    }
    return rounded;
}

// f16 bits -> f32, subnormals included.
fn half_to_f32(bits: u32) -> f32 {
    let sign = (bits & 0x8000u) << 16u;
    let exponent = (bits >> 10u) & 0x1fu;
    let mantissa = bits & 0x3ffu;
    if exponent == 0u {
        return bitcast<f32>(sign | bitcast<u32>(f32(mantissa) * 5.9604645e-8));
    }
    if exponent == 31u {
        return bitcast<f32>(sign | 0x7f800000u | (mantissa << 13u));
    }
    return bitcast<f32>(sign | ((exponent + 112u) << 23u) | (mantissa << 13u));
}

fn ramp(i: u32, zero: u32, linear: u32) -> f32 {
    if i < zero { return 0.0; }
    if i < zero + linear { return half_round(f32(i - zero) / f32(linear - 1u)); }
    return 1.0;
}

fn weight(i: u32, position: u32, count: u32, zero: u32, linear: u32) -> f32 {
    if count == 1u { return 1.0; }
    var left = 1.0;
    var right = 1.0;
    if position > 0u { left = ramp(i, zero, linear); }
    if position + 1u < count { right = ramp(255u - i, zero, linear); }
    return half_round(left * right);
}

fn sample_value(index: u32) -> f32 {
    if p.packed_half != 0u {
        return half_to_f32((samples[index / 2u] >> (16u * (index % 2u))) & 0xffffu);
    }
    return bitcast<f32>(samples[index]);
}

@compute @workgroup_size(16, 16)
fn stitch(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= 256u || id.y >= 256u { return; }
    let index = (p.y + id.y) * p.w + p.x + id.x;
    let w = half_round(weight(id.y, p.row, p.rows, p.row_zero, p.row_linear)
        * weight(id.x, p.column, p.columns, p.column_zero, p.column_linear));
    let src = p.slot * 3u * 65536u + id.y * 256u + id.x;
    var value = rgb[index];
    for (var c = 0u; c < 3u; c++) {
        let weighted = half_round(sample_value(src + c * 65536u) * w);
        value[c] = half_round(value[c] + weighted);
    }
    rgb[index] = value;
}

// `bayer` [0, 3): each channel's scale, which also divides the white balance
// of `balance_cfa` back out.
@compute @workgroup_size(16, 16)
fn model_input(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let index = id.y * p.w + id.x;
    for (var c = 0u; c < 3u; c++) {
        plane[c * p.w * p.h + index] = clamp(rgb[index][c] * bayer[c], 0.0, 1.0);
    }
}

// The X-Trans CFA times its colour's white-balance multiplier (`bayer` [0, 3)).
@compute @workgroup_size(16, 16)
fn balance_cfa(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let index = id.y * p.w + id.x;
    plane[index] = plane[index] * bayer[pattern[(id.y % 6u) * 6u + id.x % 6u]];
}

@group(0) @binding(5) var<storage, read> denoised: array<f32>;

// TreeNet Bayer input, mirrored from tree.rs::bayer_planes. `samples` is the
// active CFA plane (p.out_width wide) whose red site is at (p.left, p.top);
// `bayer` holds the 3x3 camera-to-model transform [0, 9) and the R, G1, G2, B
// site scales [9, 13). One thread per 2x2 quad.
@compute @workgroup_size(16, 16)
fn bayer_quad(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x * 2u;
    let y = id.y * 2u;
    if x >= p.w || y >= p.h { return; }
    let at = (y + p.top) * p.out_width + x + p.left;
    let r = bitcast<f32>(samples[at]) * bayer[9];
    let g1 = bitcast<f32>(samples[at + 1u]) * bayer[10];
    let g2 = bitcast<f32>(samples[at + p.out_width]) * bayer[11];
    let b = bitcast<f32>(samples[at + p.out_width + 1u]) * bayer[12];
    let g = (g1 + g2) / 2.0;
    let index = y * p.w + x;
    plane[index] = bayer[0] * r + bayer[1] * g + bayer[2] * b;
    plane[index + 1u] = bayer[3] * r + bayer[4] * g1 + bayer[5] * b;
    plane[index + p.w] = bayer[3] * r + bayer[4] * g2 + bayer[5] * b;
    plane[index + p.w + 1u] = bayer[6] * r + bayer[7] * g + bayer[8] * b;
}

fn mirror(v: i32, n: i32) -> i32 {
    if v < 0 { return -v - 1; }
    if v >= n { return 2 * n - 1 - v; }
    return v;
}

fn quad_at(x: i32, y: i32, dx: i32, dy: i32) -> f32 {
    let w = i32(p.w);
    return denoised[u32(mirror(y + dy, i32(p.h)) * w + mirror(x + dx, w))];
}

// Malvar-He-Cutler 5x5 kernels over 8 (colour-demosaicing): green at red or
// blue, red or blue across a row of green, and the opposite colour.
fn green_at(x: i32, y: i32) -> f32 {
    return (4.0 * quad_at(x, y, 0, 0)
        + 2.0 * (quad_at(x, y, -1, 0) + quad_at(x, y, 1, 0) + quad_at(x, y, 0, -1) + quad_at(x, y, 0, 1))
        - (quad_at(x, y, -2, 0) + quad_at(x, y, 2, 0) + quad_at(x, y, 0, -2) + quad_at(x, y, 0, 2))) / 8.0;
}

fn across_row(x: i32, y: i32, vertical: bool) -> f32 {
    var near = quad_at(x, y, -1, 0) + quad_at(x, y, 1, 0);
    var far = quad_at(x, y, -2, 0) + quad_at(x, y, 2, 0);
    var ends = quad_at(x, y, 0, -2) + quad_at(x, y, 0, 2);
    if vertical {
        near = quad_at(x, y, 0, -1) + quad_at(x, y, 0, 1);
        far = quad_at(x, y, 0, -2) + quad_at(x, y, 0, 2);
        ends = quad_at(x, y, -2, 0) + quad_at(x, y, 2, 0);
    }
    let diagonal = quad_at(x, y, -1, -1) + quad_at(x, y, 1, -1) + quad_at(x, y, -1, 1) + quad_at(x, y, 1, 1);
    return (5.0 * quad_at(x, y, 0, 0) + 4.0 * near - far - diagonal + 0.5 * ends) / 8.0;
}

fn opposite(x: i32, y: i32) -> f32 {
    let diagonal = quad_at(x, y, -1, -1) + quad_at(x, y, 1, -1) + quad_at(x, y, -1, 1) + quad_at(x, y, 1, 1);
    let far = quad_at(x, y, -2, 0) + quad_at(x, y, 2, 0) + quad_at(x, y, 0, -2) + quad_at(x, y, 0, 2);
    return (6.0 * quad_at(x, y, 0, 0) + 2.0 * diagonal - 1.5 * far) / 8.0;
}

@compute @workgroup_size(16, 16)
fn bayer_malvar(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let x = i32(id.x);
    let y = i32(id.y);
    let red = id.y % 2u == 0u && id.x % 2u == 0u;
    let blue = id.y % 2u == 1u && id.x % 2u == 1u;
    let index = id.y * p.w + id.x;
    let center = denoised[index];
    var r: f32;
    var g: f32;
    var b: f32;
    if red {
        r = center;
        g = green_at(x, y);
        b = opposite(x, y);
    } else if blue {
        r = opposite(x, y);
        g = green_at(x, y);
        b = center;
    } else {
        // Green: red across its row on red rows, down its column on blue rows.
        let red_row = id.y % 2u == 0u;
        r = across_row(x, y, !red_row);
        g = center;
        b = across_row(x, y, red_row);
    }
    let n = p.w * p.h;
    plane[index] = clamp(r, 0.0, 1.0);
    plane[n + index] = clamp(g, 0.0, 1.0);
    plane[2u * n + index] = clamp(b, 0.0, 1.0);
}
@compute @workgroup_size(16, 16)
fn blend(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let index = id.y * p.w + id.x;
    let b = denoised[index];
    // A gained X-Trans input fades the NR out of the highlights, as
    // mod.rs::blend_sample: full up to 0.7, none from 0.9.
    var amount = p.amount;
    if p.highlight > 0.0 {
        let w = clamp((0.9 - bitcast<f32>(samples[index]) * p.highlight) / 0.2, 0.0, 1.0);
        amount = amount * (w * w * (3.0 - 2.0 * w));
    }
    if amount == 1.0 {
        plane[index] = b;
    } else {
        let a = bitcast<f32>(samples[index]);
        let difference = b - a;
        let scaled = amount * difference;
        plane[index] = a + scaled;
    }
}

// Constants of the kernels that take them: see each kernel.
@group(0) @binding(6) var<storage, read> bayer: array<f32>;

// Mirrored from tree.rs::preserve_highlight_sample.
fn preserve_highlight(original: f32, value: f32, peak: f32, clip: f32) -> f32 {
    var weight = clamp(
        min((1.0 - peak) / 0.05, (clip - max(original, value)) / (clip * 0.05)),
        0.0,
        1.0,
    );
    if weight <= 0.0 { return original; }
    if weight >= 1.0 { return value; }
    weight = weight * weight * (3.0 - 2.0 * weight);
    return original + weight * (value - original);
}

// The stitched output as frame-sized camera RGB, blended by the demosaic stage
// instead of demosaicking a re-mosaicked plane, minus the network's stride-2
// checkerboard (a re-mosaic folds it into the CFA, a demosaic into a lattice).
// p.w/p.h is the model input at (p.left, p.top) of the active area; the frame
// sits at (p.offset_x, p.offset_y) of it. `bayer`: model-to-camera matrix
// [0, 9), applied before a [0, 1] clamp, then per-channel frame scale [9, 12).
// Out: two words per pixel, (R, G) and (B, 0) as f16 rounded like the `half`
// crate; outside the model input R = -1, so the blend keeps the demosaic.
@group(0) @binding(8) var<storage, read_write> camera: array<u32>;

// The 20x20 stitched samples around a workgroup's 16x16 pixels, each clamped
// into the model input.
var<workgroup> tile: array<vec3<f32>, 400>;

@compute @workgroup_size(16, 16)
fn model_rgb(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let x0 = i32(wid.x * 16u + p.offset_x) - i32(p.left) - 2;
    let y0 = i32(wid.y * 16u + p.offset_y) - i32(p.top) - 2;
    for (var i = lid.y * 16u + lid.x; i < 400u; i += 256u) {
        let cx = u32(clamp(x0 + i32(i % 20u), 0, i32(p.w) - 1));
        let cy = u32(clamp(y0 + i32(i / 20u), 0, i32(p.h) - 1));
        tile[i] = rgb[cy * p.w + cx].xyz;
    }
    workgroupBarrier();
    if id.x >= p.out_width || id.y >= p.out_height { return; }
    let out = id.y * p.out_width + id.x;
    let ax = id.x + p.offset_x;
    let ay = id.y + p.offset_y;
    if ax < p.left || ay < p.top || ax >= p.left + p.w || ay >= p.top + p.h {
        camera[2u * out] = pack2x16float(vec2<f32>(-1.0, 0.0));
        camera[2u * out + 1u] = 0u;
        return;
    }
    // TreeNet's stride-2 trace: the (-1)^x, (-1)^y and (-1)^(x+y) components.
    // Demodulated by each sign, a component is the slowly varying part; the
    // separable [1,2,2,2,1]/8 window passes it and nulls the image's own low
    // frequencies and the other two components.
    let mx = i32(ax - p.left);
    let my = i32(ay - p.top);
    let k = array<f32, 5>(0.125, 0.25, 0.25, 0.25, 0.125);
    var rows = vec3<f32>(0.0);
    var cols = vec3<f32>(0.0);
    var diag = vec3<f32>(0.0);
    for (var dy = 0u; dy < 5u; dy++) {
        let sy = select(1.0, -1.0, ((my + i32(dy) - 2) & 1) == 1);
        for (var dx = 0u; dx < 5u; dx++) {
            let sx = select(1.0, -1.0, ((mx + i32(dx) - 2) & 1) == 1);
            let v = k[dy] * k[dx] * tile[(lid.y + dy) * 20u + lid.x + dx];
            rows += sy * v;
            cols += sx * v;
            diag += sy * sx * v;
        }
    }
    let ry = select(1.0, -1.0, (my & 1) == 1);
    let rx = select(1.0, -1.0, (mx & 1) == 1);
    let s = tile[(lid.y + 2u) * 20u + lid.x + 2u] - (ry * rows + rx * cols + ry * rx * diag);
    let m = vec3<f32>(
        bayer[0] * s.x + bayer[1] * s.y + bayer[2] * s.z,
        bayer[3] * s.x + bayer[4] * s.y + bayer[5] * s.z,
        bayer[6] * s.x + bayer[7] * s.y + bayer[8] * s.z,
    );
    let v = clamp(m, vec3<f32>(0.0), vec3<f32>(1.0)) * vec3<f32>(bayer[9], bayer[10], bayer[11]);
    camera[2u * out] = pack2x16float(vec2<f32>(half_round(v.x), half_round(v.y)));
    camera[2u * out + 1u] = pack2x16float(vec2<f32>(half_round(v.z), 0.0));
}

// The model RGB over the stage's demosaic, mirrored from mod.rs::blend_model_rgb:
// p.amount is the NR strength, faded to the demosaic within 5% of a channel's
// sensor clip (`bayer` [0, 3)) and, for a gained X-Trans input, from 0.7 to 0.9
// of the gained level (p.highlight, as `blend`). There the demosaic carries the
// highlight rebuild the model input cannot.
@group(0) @binding(7) var<storage, read> model: array<u32>;

@compute @workgroup_size(16, 16)
fn blend_rgb(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let index = id.y * p.w + id.x;
    let denoised = vec3<f32>(unpack2x16float(model[2u * index]), unpack2x16float(model[2u * index + 1u]).x);
    if denoised.x < 0.0 { return; }
    let value = rgb[index];
    let clip = vec3<f32>(bayer[0], bayer[1], bayer[2]);
    let room = (clip - max(value.xyz, denoised)) / (clip * 0.05);
    var w = clamp(min(min(room.x, room.y), room.z), 0.0, 1.0);
    if p.highlight > 0.0 {
        let gained = max(max(value.x, value.y), value.z) * p.highlight;
        w = min(w, clamp((0.9 - gained) / 0.2, 0.0, 1.0));
    }
    w = w * w * (3.0 - 2.0 * w) * p.amount;
    rgb[index] = vec4<f32>(value.xyz + w * (denoised - value.xyz), value.w);
}

// The frame's sample with the model RGB's channel at its site, mirrored from
// mod.rs::remosaic_sample: for a demosaic that reads a mosaic (raw CA, DNG
// list 2). `samples` holds the original active samples, `bayer` [0, 3) each
// colour's sensor clip; p.amount and p.highlight as `blend`.
@compute @workgroup_size(16, 16)
fn remosaic_rgb(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h { return; }
    let index = id.y * p.w + id.x;
    let a = bitcast<f32>(samples[index]);
    let denoised = vec3<f32>(unpack2x16float(model[2u * index]), unpack2x16float(model[2u * index + 1u]).x);
    if denoised.x < 0.0 {
        plane[index] = a;
        return;
    }
    let c = pattern[(id.y % 6u) * 6u + id.x % 6u];
    let b = preserve_highlight(a, denoised[c], 0.0, bayer[c]);
    var amount = p.amount;
    if p.highlight > 0.0 {
        let w = clamp((0.9 - a * p.highlight) / 0.2, 0.0, 1.0);
        amount = amount * (w * w * (3.0 - 2.0 * w));
    }
    if amount == 1.0 {
        plane[index] = b;
    } else {
        plane[index] = a + amount * (b - a);
    }
}