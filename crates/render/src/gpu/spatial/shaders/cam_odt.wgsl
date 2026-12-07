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
//
// Pointwise GPU transport of the unified CAM/ODT display transform. Its tone
// axis, hue tables and output matrix are CPU-built buffers; the shader owns no
// look choice and no colour data. Output is display-linear RGB in the selected
// limit profile, clamped to the encoder's [0,1] domain.

struct Params {
    width: u32,
    height: u32,
    tone_len: u32,
    has_chroma: u32,
    search_lo: i32,
    search_hi: i32,
    pad0: u32,
    pad1: u32,
    cam16c_to_rgb_0: vec4<f32>,
    cam16c_to_rgb_1: vec4<f32>,
    cam16c_to_rgb_2: vec4<f32>,
    rendered_precurve: vec4<f32>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> rgba: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> tone_lut: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read> chroma_plane: array<f32>;
@group(0) @binding(4) var<storage, read> odt_tables: array<vec4<f32>>;

const TABLE_SIZE: u32 = 362u;
const PI: f32 = 3.14159265358979323846;
// RAD_TO_DEG, J_SCALE, MODEL_GAMMA, CAM_NL_OFFSET, POST_ADAPT_EXP,
// post_adapt_fwd and linear_rec2020_to_jmh come from the prepended
// `cam_jmh.wgsl` module.
const DEG_TO_RAD: f32 = 0.017453292519943295;
const MODEL_GAMMA_INV: f32 = 0.8794641435671241;
const POST_ADAPT_EXP_INV: f32 = 2.380952380952381;
const REF_LUMINANCE: f32 = 100.0;
const F_L_N: f32 = 0.007937005275461673;
const A_W_J: f32 = 0.032368026251385518;
const INV_A_W_J: f32 = 30.89468576902167;
const LIMIT_J_MAX: f32 = 100.0;
const SAT: f32 = 1.30;
const SAT_THR: f32 = 0.005;
const COMPR_REDLNX: f32 = 2.16;
const CHROMA_COMPRESS_SCALE: f32 = 1.0000530626195414;
const MID_J: f32 = 34.09653482038493;
const FOCUS_DIST: f32 = 1.35;
const LOWER_HULL_GAMMA_INV: f32 = 0.8771929824561404;
const SMOOTH_CUSPS: f32 = 0.12;
const CUSP_MID_BLEND: f32 = 1.3;
const FOCUS_GAIN_BLEND: f32 = 0.3;
const COMPRESSION_THRESHOLD: f32 = 0.75;
const SHOULDER_KNEE: f32 = 0.75;
const SHOULDER_SPAN_INV: f32 = 4.0;
const SCENE_MAX: f32 = 64.0;

// Row-form matrix product, the CTL convention the CPU kernels read
// (`out_j = sum_i v_i * m[i][j]`, `cam_jmh::rvm`).
fn rvm(v: vec3<f32>, r0: vec4<f32>, r1: vec4<f32>, r2: vec4<f32>) -> vec3<f32> {
    return v.x * r0.xyz + v.y * r1.xyz + v.z * r2.xyz;
}

fn cusp_row(i: u32) -> vec4<f32> {
    return odt_tables[i];
}

fn hue_row(i: u32) -> vec4<f32> {
    return odt_tables[TABLE_SIZE + i];
}

fn post_adapt_inv(v: f32) -> f32 {
    let a = min(abs(v), 0.99);
    let fly = CAM_NL_OFFSET * a / (1.0 - a);
    return sign(v) * pow(fly, POST_ADAPT_EXP_INV);
}

fn pa_fwd_u(x: f32) -> f32 {
    let t = pow(x, POST_ADAPT_EXP);
    return t / (CAM_NL_OFFSET + t);
}

fn pa_inv_u(x: f32) -> f32 {
    let r = min(x, 0.99);
    return pow(CAM_NL_OFFSET * r / (1.0 - r), POST_ADAPT_EXP_INV);
}

fn j_to_y(j: f32) -> f32 {
    let a = pow(abs(j) / J_SCALE, MODEL_GAMMA_INV);
    return pa_inv_u(A_W_J * a) / F_L_N;
}

fn y_to_j(y: f32) -> f32 {
    let ra = pa_fwd_u(abs(y) * F_L_N);
    return sign(y) * J_SCALE * pow(ra * INV_A_W_J, MODEL_GAMMA);
}

fn ramp(value: f32) -> f32 {
    let t = clamp(value, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn shoulder_display_nits(y_nits: f32) -> f32 {
    let g = y_nits / REF_LUMINANCE;
    if (g <= SHOULDER_KNEE) {
        return y_nits;
    }
    let s = ramp((g - SHOULDER_KNEE) * SHOULDER_SPAN_INV);
    return REF_LUMINANCE * (g + (1.0 - g) * s);
}

fn shoulder_ptw_weight(g: f32) -> f32 {
    return ramp((g - SHOULDER_KNEE) * SHOULDER_SPAN_INV);
}

fn tone_sample(linear: f32) -> vec2<f32> {
    let g = sqrt(clamp(linear / SCENE_MAX, 0.0, 1.0));
    let f = g * f32(P.tone_len - 1u);
    let i = min(u32(f), P.tone_len - 2u);
    let t = f - f32(i);
    return tone_lut[i] + t * (tone_lut[i + 1u] - tone_lut[i]);
}

fn reach_m_from_table(h: f32) -> f32 {
    let base = u32(h);
    let t = h - f32(base);
    let i = base + 1u;
    return mix(cusp_row(i).w, cusp_row(i + 1u).w, t);
}

fn cusp_from_table(h: f32) -> vec2<f32> {
    var low = 0u;
    var high = 361u;
    loop {
        if (low + 1u >= high) {
            break;
        }
        let i = (low + high) / 2u;
        if (h > cusp_row(i).z) {
            low = i;
        } else {
            high = i;
        }
    }
    let lo = cusp_row(high - 1u);
    let hi = cusp_row(high);
    let t = (h - lo.z) / (hi.z - lo.z);
    return mix(lo.xy, hi.xy, t);
}

fn lookup_hue_interval(h: f32) -> u32 {
    let i0 = 1 + i32(h / 360.0 * 362.0);
    var low = max(1, i0 + P.search_lo);
    var high = min(361, i0 + P.search_hi);
    var i = i0;
    loop {
        if (low + 1 >= high) {
            break;
        }
        if (h > hue_row(u32(i)).x) {
            low = i;
        } else {
            high = i;
        }
        i = (low + high) / 2;
    }
    return u32(max(high, 1));
}

fn chroma_compress_norm(h: f32) -> f32 {
    let hr = h * DEG_TO_RAD;
    let a = cos(hr);
    let b = sin(hr);
    let cos2 = a * a - b * b;
    let sin2 = 2.0 * a * b;
    let cos3 = 4.0 * a * a * a - 3.0 * a;
    let sin3 = 3.0 * b - 4.0 * b * b * b;
    return (11.34072 * a + 16.46899 * cos2 + 7.88380 * cos3
        + 14.66441 * b - 6.37224 * sin2 + 9.19364 * sin3 + 77.12896)
        * CHROMA_COMPRESS_SCALE;
}

fn toe(x: f32, limit: f32, k1_in: f32, k2_in: f32) -> f32 {
    if (x > limit) {
        return x;
    }
    let k2 = max(k2_in, 0.001);
    let k1 = sqrt(k1_in * k1_in + k2 * k2);
    let k3 = (limit + k1) / (limit + k2);
    let minus_b = k3 * x - k1;
    let minus_c = k2 * k3 * x;
    return 0.5 * (minus_b + sqrt(minus_b * minus_b + 4.0 * minus_c));
}

fn tonemap_and_chroma(jmh_in: vec3<f32>) -> vec3<f32> {
    var jmh = jmh_in;
    let sampled = tone_sample(j_to_y(jmh.x) / REF_LUMINANCE);
    let pre_shoulder_nits = sampled.x;
    let display_nits = shoulder_display_nits(pre_shoulder_nits);
    let j_ts = y_to_j(display_nits);
    let luminance_key = pre_shoulder_nits / REF_LUMINANCE;
    let weight = shoulder_ptw_weight(luminance_key);
    let ptw_j = mix(y_to_j(sampled.y), j_ts, weight);
    if (jmh.y == 0.0) {
        return vec3<f32>(j_ts, jmh.y, jmh.z);
    }
    let nj = j_ts / LIMIT_J_MAX;
    let snj = max(1.0 - nj, 0.0);
    let mnorm = chroma_compress_norm(jmh.z);
    let limit = pow(nj, MODEL_GAMMA_INV) * reach_m_from_table(jmh.z) / mnorm;
    let ptw_nj = clamp(ptw_j / LIMIT_J_MAX, 0.0, 1.0);
    var compressed = jmh.y * pow(j_ts / jmh.x, MODEL_GAMMA_INV) / mnorm;
    compressed = limit - toe(
        limit - compressed,
        limit - 0.001,
        snj * SAT,
        sqrt(nj * nj + SAT_THR)
    );
    compressed = toe(
        compressed,
        limit,
        ptw_nj * COMPR_REDLNX,
        max(1.0 - ptw_nj, 0.0)
    );
    return vec3<f32>(j_ts, compressed * mnorm, jmh.z);
}

fn focus_gain(j: f32, threshold: f32) -> f32 {
    var gain = LIMIT_J_MAX * FOCUS_DIST;
    if (j > threshold) {
        let ratio = (LIMIT_J_MAX - threshold) / max(LIMIT_J_MAX - j, 0.0001);
        let lg = log2(ratio) * 0.3010299956639812;
        gain *= lg * lg + 1.0;
    }
    return gain;
}

fn solve_j_intersect(j: f32, m: f32, focus_j: f32, slope_gain: f32) -> f32 {
    let m_scaled = m / slope_gain;
    let a = m_scaled / focus_j;
    if (j < focus_j) {
        let b = 1.0 - m_scaled;
        let c = -j;
        let root = sqrt(b * b - 4.0 * a * c);
        return -2.0 * c / (b + root);
    }
    let b = -(1.0 + m_scaled + LIMIT_J_MAX * a);
    let c = LIMIT_J_MAX * m_scaled + j;
    let root = sqrt(b * b - 4.0 * a * c);
    return -2.0 * c / (b - root);
}

fn compression_slope(intersect_j: f32, focus_j: f32, slope_gain: f32) -> f32 {
    var d = LIMIT_J_MAX - intersect_j;
    if (intersect_j < focus_j) {
        d = intersect_j;
    }
    return d * (intersect_j - focus_j) / (focus_j * slope_gain);
}

fn boundary_m(
    j_axis_intersect: f32,
    slope: f32,
    inv_gamma: f32,
    j_max: f32,
    m_max: f32,
    j_ref: f32
) -> f32 {
    let normalised_j = j_axis_intersect / j_ref;
    let shifted = j_ref * pow(normalised_j, inv_gamma);
    return shifted * m_max / (j_max - slope * m_max);
}

fn smin_scaled(a: f32, b: f32, scale_ref: f32) -> f32 {
    let s = SMOOTH_CUSPS * scale_ref;
    let h = max(s - abs(a - b), 0.0) / s;
    return min(a, b) - h * h * h * s / 6.0;
}

fn remap_m(m: f32, gamut_m: f32, reach_m: f32) -> f32 {
    let boundary_ratio = gamut_m / reach_m;
    let proportion = max(boundary_ratio, COMPRESSION_THRESHOLD);
    let threshold = proportion * gamut_m;
    if (m <= threshold || proportion >= 1.0) {
        return m;
    }
    let m_offset = m - threshold;
    let gamut_offset = gamut_m - threshold;
    let reach_offset = reach_m - threshold;
    let scale = reach_offset / (reach_offset / gamut_offset - 1.0);
    let nd = m_offset / scale;
    return threshold + scale * nd / (1.0 + nd);
}

fn gamut_compress(jmh: vec3<f32>) -> vec3<f32> {
    if (jmh.x <= 0.0) {
        return vec3<f32>(0.0, 0.0, jmh.z);
    }
    if (jmh.y < 0.0 || jmh.x > LIMIT_J_MAX) {
        return vec3<f32>(jmh.x, 0.0, jmh.z);
    }
    let i_hi = lookup_hue_interval(jmh.z);
    let hue_t = jmh.z - hue_row(i_hi - 1u).x;
    let cusp = cusp_from_table(jmh.z);
    let gamma_top = mix(hue_row(i_hi - 1u).y, hue_row(i_hi).y, hue_t);
    let focus_j = mix(
        cusp.x,
        MID_J,
        min(CUSP_MID_BLEND - cusp.x / LIMIT_J_MAX, 1.0)
    );
    let analytical_threshold = mix(cusp.x, LIMIT_J_MAX, FOCUS_GAIN_BLEND);
    let slope_gain = focus_gain(jmh.x, analytical_threshold);
    let j_is = solve_j_intersect(jmh.x, jmh.y, focus_j, slope_gain);
    let slope = compression_slope(j_is, focus_j, slope_gain);
    let j_ic = solve_j_intersect(cusp.x, cusp.y, focus_j, slope_gain);
    let m_lower = boundary_m(j_is, slope, LOWER_HULL_GAMMA_INV, cusp.x, cusp.y, j_ic);
    let m_upper = boundary_m(
        LIMIT_J_MAX - j_is,
        -slope,
        gamma_top,
        LIMIT_J_MAX - cusp.x,
        cusp.y,
        LIMIT_J_MAX - j_ic
    );
    let gamut_m = smin_scaled(m_lower, m_upper, cusp.y);
    if (gamut_m <= 0.0) {
        return vec3<f32>(jmh.x, 0.0, jmh.z);
    }
    let reach_m = boundary_m(
        j_is,
        slope,
        MODEL_GAMMA_INV,
        LIMIT_J_MAX,
        reach_m_from_table(jmh.z),
        LIMIT_J_MAX
    );
    let remapped = remap_m(jmh.y, gamut_m, reach_m);
    return vec3<f32>(j_is + remapped * slope, remapped, jmh.z);
}

// The Aab -> cone matrix is primary-independent, so it stays inline; only the
// CAM16-c -> RGB closure changes with the limit profile and it arrives in P.
fn jmh_to_cone(jmh: vec3<f32>) -> vec3<f32> {
    let hr = jmh.z * DEG_TO_RAD;
    let a = pow(jmh.x / J_SCALE, MODEL_GAMMA_INV);
    let aab = vec3<f32>(a, jmh.y * cos(hr), jmh.y * sin(hr));
    let adapted = vec3<f32>(
        aab.x * 0.03236802625138551 + aab.y * 0.00002076576402356707 + aab.z * 0.000013260620928574982,
        aab.x * 0.03236802625138551 - aab.y * 0.00004102504599977884 - aab.z * 0.000012017437716521078,
        aab.x * 0.03236802625138552 - aab.y * 0.000010129640987105888 - aab.z * 0.0002900760828125777
    );
    return vec3<f32>(
        post_adapt_inv(adapted.x),
        post_adapt_inv(adapted.y),
        post_adapt_inv(adapted.z)
    );
}

fn jmh_to_linear_output(jmh: vec3<f32>) -> vec3<f32> {
    return rvm(jmh_to_cone(jmh), P.cam16c_to_rgb_0, P.cam16c_to_rgb_1, P.cam16c_to_rgb_2);
}

// cam_jmh::bound_m_to_ap1_x8: the pushed colourfulness eased toward the M at which the
// colour, at its own J and h, leaves AP1; knee at 80% of it and never below jmh.y.
// Whether the colour of J, h = jmh.x, jmh.z and colourfulness `m` lies in AP1.
fn inside_ap1(jmh: vec3<f32>, m: f32) -> bool {
    let rec2020 = rvm(
        jmh_to_cone(vec3<f32>(jmh.x, m, jmh.z)),
        vec4<f32>(4.189209215, -0.8414546763, 0.00181780622, 0.0),
        vec4<f32>(-2.833077111, 2.440256636, -0.1113379048, 0.0),
        vec4<f32>(-0.09621105616, -0.3388809125, 1.369441146, 0.0)
    );
    return all(REC2020_TO_AP1 * rec2020 >= vec3<f32>(0.0));
}

fn bound_m_to_ap1(jmh: vec3<f32>, pushed: f32) -> f32 {
    let search = pushed * 1.25;
    if (inside_ap1(jmh, search)) {
        return ap1_knee(search, jmh.y, pushed);
    }
    var lo = 0.0;
    var hi = search;
    for (var i = 0; i < 14; i++) {
        let mid = 0.5 * (lo + hi);
        if (inside_ap1(jmh, mid)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    return ap1_knee(lo, jmh.y, pushed);
}

// cam_odt.rs::clamp_to_ap1: the CTL's clamp_AP0_to_AP1(aces, 0., forward_limit) on a
// Rec.2020 (D65) input, AP1 (D60) reached through Bradford. Column-form matrices.
fn clamp_to_ap1(rgb: vec3<f32>) -> vec3<f32> {
    let to_ap1 = REC2020_TO_AP1;
    let from_ap1 = mat3x3<f32>(
        vec3<f32>(1.0258247, -0.0022343695, -0.0050133515),
        vec3<f32>(-0.020053191, 1.0045865, -0.025290072),
        vec3<f32>(-0.0057715568, -0.0023521324, 1.0303034),
    );
    let ap1 = to_ap1 * rgb;
    if (all(ap1 >= vec3<f32>(0.0)) && all(ap1 <= vec3<f32>(1024.0))) {
        return rgb;
    }
    return from_ap1 * clamp(ap1, vec3<f32>(0.0), vec3<f32>(1024.0));
}

@compute @workgroup_size(16, 16)
fn cam_odt(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= P.width || gid.y >= P.height) {
        return;
    }
    let i = gid.y * P.width + gid.x;
    let source = rgba[i].xyz;
    if (P.pad0 != 0u) {
        let working = vec3<f32>(rendered_precurve(source.x), rendered_precurve(source.y), rendered_precurve(source.z));
        rgba[i] = vec4<f32>(clamp(rvm(working, P.cam16c_to_rgb_0, P.cam16c_to_rgb_1, P.cam16c_to_rgb_2), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        return;
    }
    var jmh = linear_rec2020_to_jmh(clamp_to_ap1(source));
    if (P.has_chroma != 0u) {
        let scale = chroma_plane[i];
        if (scale > 1.0) {
            jmh.y = bound_m_to_ap1(jmh, jmh.y * scale);
        } else {
            jmh.y *= scale;
        }
    }
    let compressed = gamut_compress(tonemap_and_chroma(jmh));
    rgba[i] = vec4<f32>(clamp(jmh_to_linear_output(compressed), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// The exposure/contrast precurve alone, without the scene-to-display CAM map.
fn rendered_precurve(value: f32) -> f32 {
    let x = value * exp2(P.rendered_precurve.x);
    let contrast = P.rendered_precurve.y;
    if (contrast == 0.0 || x <= 0.0 || x == 0.18) { return x; }
    let stops = log2(x / 0.18);
    var displaced = stops;
    if (stops > 1.0) { displaced = 1.0 + 0.35 * tanh((stops - 1.0) / 0.35); }
    return 0.18 * exp2(stops + (exp2(0.62 * contrast) - 1.0) * displaced);
}
