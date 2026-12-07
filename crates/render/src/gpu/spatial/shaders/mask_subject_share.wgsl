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

// The Subject's edge in the photo's light. A pixel on the edge mixes the
// subject's light and the background's, and an exposure through the mask
// scales its whole light by its weight: the weight that keeps it between the
// two under any exposure, the mask inverted or not, is the subject's share of
// its light. The lights are local: the means, weighted by the inverse squared
// distance, of the sure subject (L) and the sure background (S) within
// `radius`.
//
// On the luminance line from L to S a pixel within `eps` of L is subject: a
// glow or a lens fringe of the background over its last pixels (an ear). So
// is one of the subject's chromaticity, whatever its brightness (a sunlit rim
// of the subject). Between L and S, at an edge of the photo or
// near either end, it takes the share a L / m, a = (S - m) / (S - L): the
// background's light the model's soft edge kept round a head goes.
// Within the background's own spread past S it is background.
//
// The share holds only where two lights describe the edge. Where they do not
// stand clearly apart from their own spread (a background of two materials),
// the pixel's colour lies off the line between them, or a third
// light past the background's crowds the radius (backlit frizz), the model's
// weight stands. Colours are display-encoded as `color::srgb_encode` for the
// test of the line.

struct Params {
    // The frame (a region of the canvas, or the whole one).
    fw: u32,
    fh: u32,
    // Words per row of the packed plane, and of the flag words.
    pw: u32,
    qw: u32,
    // How far an edge pixel looks for the sure subject and background.
    radius: u32,
    // A sure subject pixel's least weight; a sure background pixel's most.
    sure: f32,
    background: f32,
    // The tolerance at the subject's end of the line, in line lengths.
    eps: f32,
    // The luminance floor.
    floor: f32,
    // The first row of this dispatch's band.
    y0: u32,
    // The guided filter's window radius in pixels and regularization (log2
    // luminance squared).
    gf_radius: u32,
    gf_eps: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> packed_in: array<u32>;
@group(0) @binding(3) var<storage, read_write> flags: array<u32>;
@group(0) @binding(4) var<storage, read> flags_in: array<u32>;
@group(0) @binding(5) var<storage, read_write> packed_out: array<u32>;
@group(0) @binding(6) var<storage, read_write> coefficients: array<u32>;
@group(0) @binding(7) var<storage, read> shared_in: array<u32>;

fn weight_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(packed_in[y * P.pw + x / 2u]);
    return pair[x & 1u];
}

fn ramp(x: f32, low: f32, high: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn srgb_encode(value: f32) -> f32 {
    let c = clamp(value, 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
}

fn luminance_at(x: u32, y: u32) -> f32 {
    let pixel = frame[y * P.fw + x];
    return max(dot(max(pixel.rgb, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722)), P.floor);
}

fn encoded_at(x: u32, y: u32) -> vec3<f32> {
    let pixel = frame[y * P.fw + x];
    return vec3<f32>(srgb_encode(pixel.r), srgb_encode(pixel.g), srgb_encode(pixel.b));
}

// Sixteen pixels of a row a thread, two bits each: 1 where the packed plane's
// 3x3 is all sure subject, 2 where it is all sure background.
@compute @workgroup_size(16, 16)
fn sure(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.qw || id.y >= P.fh {
        return;
    }
    var word = 0u;
    for (var k = 0u; k < 16u; k = k + 1u) {
        let x = id.x * 16u + k;
        if x >= P.fw {
            break;
        }
        var lowest = 1.0;
        var highest = 0.0;
        for (var dy = -1; dy <= 1; dy = dy + 1) {
            for (var dx = -1; dx <= 1; dx = dx + 1) {
                let nx = clamp(i32(x) + dx, 0, i32(P.fw) - 1);
                let ny = clamp(i32(id.y) + dy, 0, i32(P.fh) - 1);
                let w = weight_at(u32(nx), u32(ny));
                lowest = min(lowest, w);
                highest = max(highest, w);
            }
        }
        let flag = select(0u, 1u, lowest >= P.sure) | select(0u, 2u, highest <= P.background);
        word = word | (flag << (2u * k));
    }
    flags[id.y * P.qw + id.x] = word;
}

fn flag_at(x: u32, y: u32) -> u32 {
    return (flags_in[y * P.qw + x / 16u] >> (2u * (x & 15u))) & 3u;
}


fn shared_at(x: u32, y: u32) -> f32 {
    let w0 = weight_at(x, y);
    if flag_at(x, y) != 0u {
        return w0;
    }
    let r = i32(P.radius);
    // Weight, luminance and squared-luminance sums of the sure subject, then
    // of the sure background; their display-encoded and their linear colour
    // sums; the darkest and the brightest light outside the sure subject.
    var subject = vec3<f32>(0.0);
    var ground = vec3<f32>(0.0);
    var subject_colour = vec3<f32>(0.0);
    var ground_colour = vec3<f32>(0.0);
    var subject_rgb = vec3<f32>(0.0);
    var ground_rgb = vec3<f32>(0.0);
    var darkest = 3.0e38;
    var brightest = 0.0;
    for (var dy = -r; dy <= r; dy = dy + 1) {
        for (var dx = -r; dx <= r; dx = dx + 1) {
            let d2 = dx * dx + dy * dy;
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if d2 > r * r || nx < 0 || ny < 0 || nx >= i32(P.fw) || ny >= i32(P.fh) {
                continue;
            }
            let flag = flag_at(u32(nx), u32(ny));
            let m = luminance_at(u32(nx), u32(ny));
            if flag != 1u {
                darkest = min(darkest, m);
                brightest = max(brightest, m);
            }
            if flag == 0u {
                continue;
            }
            let near = 1.0 / f32(max(d2, 1));
            let colour = near * encoded_at(u32(nx), u32(ny));
            let rgb = near * max(frame[u32(ny) * P.fw + u32(nx)].rgb, vec3<f32>(0.0));
            if flag == 1u {
                subject = subject + near * vec3<f32>(1.0, m, m * m);
                subject_colour = subject_colour + colour;
                subject_rgb = subject_rgb + rgb;
            } else {
                ground = ground + near * vec3<f32>(1.0, m, m * m);
                ground_colour = ground_colour + colour;
                ground_rgb = ground_rgb + rgb;
            }
        }
    }
    if subject.x == 0.0 || ground.x == 0.0 {
        return w0;
    }
    let l = subject.y / subject.x;
    let s = ground.y / ground.x;
    let gap = abs(s - l);
    if gap < 1e-6 {
        return w0;
    }
    let spread_l = sqrt(max(subject.z / subject.x - l * l, 0.0));
    let spread_s = sqrt(max(ground.z / ground.x - s * s, 0.0));
    let m = luminance_at(x, y);
    let t = (m - l) / (s - l);
    let eps = P.eps;
    // Past the background's light by its spread and the tolerance the pixel
    // holds a third light (a backlit strand brighter than the sky): its
    // weight stands. Where such light crowds the radius the two lights do not
    // describe the edge at all (backlit frizz): the model's
    // weight stands round it too.
    let far = 1.0 + (2.0 * spread_s) / gap + eps;
    var crowd = 0.0;
    if (select(darkest, brightest, s > l) - l) / (s - l) > far + eps {
        var count = 0.0;
        for (var dy = -r; dy <= r; dy = dy + 1) {
            for (var dx = -r; dx <= r; dx = dx + 1) {
                let nx = i32(x) + dx;
                let ny = i32(y) + dy;
                if dx * dx + dy * dy > r * r || nx < 0 || ny < 0 || nx >= i32(P.fw)
                    || ny >= i32(P.fh) || flag_at(u32(nx), u32(ny)) == 1u {
                    continue;
                }
                let tn = (luminance_at(u32(nx), u32(ny)) - l) / (s - l);
                crowd = crowd + ramp(tn, far, far + eps);
                count = count + 1.0;
            }
        }
        crowd = crowd / max(count, 1.0);
    }
    // Between the two: the share, trusted at an edge of the photo (its 3x3
    // spans a quarter of the gap) and near either end.
    var lowest = m;
    var highest = m;
    var around = vec3<f32>(0.0);
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if nx < 0 || ny < 0 || nx >= i32(P.fw) || ny >= i32(P.fh) {
                continue;
            }
            let n = luminance_at(u32(nx), u32(ny));
            lowest = min(lowest, n);
            highest = max(highest, n);
            around = around + max(frame[u32(ny) * P.fw + u32(nx)].rgb, vec3<f32>(0.0));
        }
    }
    let share = clamp((1.0 - t) * l / m, 0.0, 1.0);
    let at_edge = max(
        ramp((highest - lowest) / gap, 0.15, 0.3),
        max(1.0 - ramp(t, 0.15, 0.3), ramp(t, 0.7, 0.85)),
    );
    // How far the pixel's colour lies off the line between the two, in line
    // lengths: past 0.25 the share does not hold and the weight stands.
    let cl = subject_colour / subject.x;
    let axis = ground_colour / ground.x - cl;
    let length2 = max(dot(axis, axis), 1e-6);
    let own = encoded_at(x, y) - cl;
    let along = clamp(dot(own, axis) / length2, 0.0, 1.0);
    let off = length(own - along * axis) / sqrt(length2);
    let between = mix(w0, share, at_edge * ramp(0.25 - off, 0.0, 0.13));
    // A mix of the two lights mixes their chromaticities in the same share
    // whatever the subject's own brightness: a 3x3 of the subject's
    // chromaticity is subject even where it is brighter than the sure subject
    // beside it (an ear's sunlit rim), where the two
    // chromaticities stand apart.
    let cs = subject_rgb / subject.y;
    let cb = ground_rgb / ground.y;
    let hue = cs - cb;
    let hue2 = dot(hue, hue);
    let mean = around / max(dot(around, vec3<f32>(0.2126, 0.7152, 0.0722)), P.floor);
    let tinted = dot(mean - cb, hue) / max(hue2, 1e-6);
    let by_hue = ramp(tinted, 0.6, 0.9) * ramp(sqrt(hue2), 0.1, 0.2) * (1.0 - ramp(t, 0.9, 1.0));
    let subject_end = max(1.0 - ramp(t, eps, 2.0 * eps), by_hue);
    let ground_side = mix(0.0, w0, ramp(t, far, far + eps));
    let w = subject_end + (1.0 - subject_end) * select(between, ground_side, t >= 1.0);
    let separation = gap / (spread_l + spread_s + P.floor);
    let confidence = ramp(subject.x, 0.002, 0.01) * ramp(ground.x, 0.002, 0.01)
        * ramp(gap / max(max(s, l), P.floor), 0.12, 0.24) * ramp(separation, 2.0, 4.0)
        * (1.0 - ramp(crowd, 0.12, 0.25));
    return mix(w0, w, confidence);
}

// The plane with its edge pixels at the subject's share, two pixels a thread,
// packed, over the band of rows from `y0`.
@compute @workgroup_size(16, 16)
fn share(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    let y = P.y0 + id.y;
    if x >= P.fw || y >= P.fh {
        return;
    }
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            pair[k] = shared_at(x + k, y);
        }
    }
    packed_out[y * P.pw + id.x] = pack2x16unorm(pair);
}

// The share's change is eased onto the photo by a guided filter (He, Sun,
// Tang, TPAMI 2013) on the log luminance, as the sky's band is: a pixel's
// change follows its window's light linearly, so a decision that flips from
// one pixel to the next where the two lights barely hold (a sunlit rim,
// backlit strands) becomes a gradient along the photo's own edges, and a
// plane the share left alone stays as it was.
fn guide_at(x: u32, y: u32) -> f32 {
    return log2(luminance_at(x, y));
}

fn change_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(shared_in[y * P.pw + x / 2u]);
    return pair[x & 1u] - weight_at(x, y);
}

// The filter's linear coefficients of each pixel's window (radius
// `gf_radius`) over the change, as two halves of one word.
@compute @workgroup_size(16, 16)
fn gf_coefficients(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.fw || id.y >= P.fh {
        return;
    }
    let r = i32(P.gf_radius);
    var mean_i = 0.0;
    var mean_p = 0.0;
    var mean_ii = 0.0;
    var mean_ip = 0.0;
    var count = 0.0;
    for (var dy = -r; dy <= r; dy = dy + 1) {
        for (var dx = -r; dx <= r; dx = dx + 1) {
            let nx = i32(id.x) + dx;
            let ny = i32(id.y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                let guide = guide_at(u32(nx), u32(ny));
                let change = change_at(u32(nx), u32(ny));
                mean_i = mean_i + guide;
                mean_p = mean_p + change;
                mean_ii = mean_ii + guide * guide;
                mean_ip = mean_ip + guide * change;
                count = count + 1.0;
            }
        }
    }
    mean_i = mean_i / count;
    mean_p = mean_p / count;
    let variance = mean_ii / count - mean_i * mean_i;
    let covariance = mean_ip / count - mean_i * mean_p;
    let a = covariance / (variance + P.gf_eps);
    coefficients[id.y * P.fw + id.x] = pack2x16float(vec2<f32>(a, mean_p - a * mean_i));
}

// The plane plus the filtered change, two pixels a thread, packed: the window
// means of the coefficients applied to the guide.
fn eased_at(x: u32, y: u32) -> f32 {
    let r = i32(P.gf_radius);
    var sum = vec2<f32>(0.0);
    var count = 0.0;
    for (var dy = -r; dy <= r; dy = dy + 1) {
        for (var dx = -r; dx <= r; dx = dx + 1) {
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                sum = sum + unpack2x16float(coefficients[u32(ny) * P.fw + u32(nx)]);
                count = count + 1.0;
            }
        }
    }
    let mean = sum / count;
    return clamp(weight_at(x, y) + mean.x * guide_at(x, y) + mean.y, 0.0, 1.0);
}

@compute @workgroup_size(16, 16)
fn gf_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.fw || id.y >= P.fh {
        return;
    }
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            pair[k] = eased_at(x + k, id.y);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}
