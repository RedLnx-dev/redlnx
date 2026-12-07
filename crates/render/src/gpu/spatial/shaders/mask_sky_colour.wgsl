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

// The sky's colour edge: a Range mask whose band the photo sets. A pixel is
// projected on the line from the local colour of the sure ground (whatever
// is not sky) to the local colour of the sure sky; a smoothstep of its
// position is the sky's weight. In the vegetation, and in the sky within
// reach of it, the band decides both ways; within reach of the sure sky
// elsewhere (buildings, ridges) it only adds the sky the model left out. The
// local colours are the means over a coarse grid of the canvas, near (3% of
// its long side) or, where the near window holds none, wide (12%). Colours
// are display-encoded as `color::srgb_encode`.

struct Params {
    // The frame (a region of the canvas, or the whole one).
    fw: u32,
    fh: u32,
    // Words per row of the packed sky plane.
    pw: u32,
    // The coarse grid.
    gw: u32,
    gh: u32,
    // The frame's origin on the canvas.
    ox: u32,
    oy: u32,
    radius: u32,
    // Canvas pixels per cell side.
    cell: f32,
    // A sure sky pixel's least weight; a sure leaf's most sky weight.
    sure: f32,
    leaf_sky: f32,
    // A mean's least support, as a fraction of the window's pixels.
    support: f32,
    // The least leaf-to-sky colour distance the band trusts.
    contrast: f32,
    // The band's smoothstep on the position along the line.
    lo: f32,
    hi: f32,
    // The least sky weight a pixel beside the leaves needs to be decided.
    beside: f32,
    // Distance off the leaf-to-sky line, in line lengths, where the band
    // stops and fully holds.
    line_far: f32,
    line_near: f32,
    // The cell sums' layer near_h reads, and where near_v writes in dst (in
    // cell_stats, the horizon's fade half-height in cells).
    layer: u32,
    offset: u32,
    // The guided filter's regularization (log2 units squared), the guide's
    // floor, and its window radius in pixels.
    eps: f32,
    floor: f32,
    gf_radius: u32,
    // How far a leaf's edge pixel looks for sure sky and sure leaf, and the
    // strongest darkening (a gain) it is held between them at.
    hold_radius: u32,
    hold_dark: f32,
    // Whether src_c holds the mountains plane apply reads.
    mountains: u32,
    // The vegetation mask's density (a fraction) and whether it inverts.
    density: f32,
    invert: u32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> frame: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> packed_in: array<u32>;
@group(0) @binding(3) var<storage, read> src_a: array<f32>;
@group(0) @binding(4) var<storage, read> src_b: array<f32>;
@group(0) @binding(5) var<storage, read> src_c: array<f32>;
@group(0) @binding(6) var<storage, read_write> dst: array<f32>;
@group(0) @binding(7) var<storage, read_write> packed_out: array<u32>;

// Layers of the cell sums: sure sky count and colour, sure ground count and
// colour, vegetation count.
const CELL_LAYERS: u32 = 9u;

fn srgb_encode(value: f32) -> f32 {
    let c = clamp(value, 0.0, 1.0);
    return select(1.055 * pow(c, 1.0 / 2.4) - 0.055, 12.92 * c, c <= 0.0031308);
}

fn sky_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(packed_in[y * P.pw + x / 2u]);
    return pair[x & 1u];
}

fn cells() -> u32 {
    return P.gw * P.gh;
}

// Per cell of the whole canvas (the frame), the mean over its pixels of each
// sum term: dst's nine layers, from the packed sky plane and the vegetation
// plane (src_a).
@compute @workgroup_size(16, 16)
fn cell_sums(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= P.gh {
        return;
    }
    let x0 = min(u32(floor(f32(id.x) * P.cell)), P.fw);
    let x1 = min(u32(floor(f32(id.x + 1u) * P.cell)), P.fw);
    let y0 = min(u32(floor(f32(id.y) * P.cell)), P.fh);
    let y1 = min(u32(floor(f32(id.y + 1u) * P.cell)), P.fh);
    var sky = vec4<f32>(0.0);
    var leaf = vec4<f32>(0.0);
    var vegetation = 0.0;
    for (var y = y0; y < y1; y = y + 1u) {
        for (var x = x0; x < x1; x = x + 1u) {
            let i = y * P.fw + x;
            let s = sky_at(x, y);
            let leaves = src_a[i] > 0.5;
            let pixel = frame[i];
            let colour = vec3<f32>(srgb_encode(pixel.r), srgb_encode(pixel.g), srgb_encode(pixel.b));
            if s >= P.sure {
                sky = sky + vec4<f32>(1.0, colour);
            }
            if s < P.leaf_sky {
                leaf = leaf + vec4<f32>(1.0, colour);
            }
            vegetation = vegetation + select(0.0, 1.0, leaves);
        }
    }
    let area = max(f32((x1 - x0) * (y1 - y0)), 1.0);
    let c = id.y * P.gw + id.x;
    let n = cells();
    for (var k = 0u; k < 4u; k = k + 1u) {
        dst[k * n + c] = sky[k] / area;
        dst[(4u + k) * n + c] = leaf[k] / area;
    }
    dst[8u * n + c] = vegetation / area;
}

// Whether any cell within `radius` along the row holds some of src_a's layer
// `layer` of the cell sums (the vegetation, or the sure sky), into dst.
@compute @workgroup_size(16, 16)
fn near_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= P.gh {
        return;
    }
    let row = P.layer * cells() + id.y * P.gw;
    let lo = select(0u, id.x - P.radius, id.x >= P.radius);
    let hi = min(id.x + P.radius, P.gw - 1u);
    var found = 0.0;
    for (var x = lo; x <= hi; x = x + 1u) {
        found = max(found, select(0.0, 1.0, src_a[row + x] > 0.0));
    }
    dst[id.y * P.gw + id.x] = found;
}

// The same down each column, from near_h's plane (src_a), into dst from
// `offset`.
@compute @workgroup_size(16, 16)
fn near_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= P.gh {
        return;
    }
    let lo = select(0u, id.y - P.radius, id.y >= P.radius);
    let hi = min(id.y + P.radius, P.gh - 1u);
    var found = 0.0;
    for (var y = lo; y <= hi; y = y + 1u) {
        found = max(found, src_a[y * P.gw + id.x]);
    }
    dst[P.offset + id.y * P.gw + id.x] = found;
}

// Per column of cells, the lowest row whose cells hold sure sky (src_a's
// layer 0 over `support`), -1 for none, into dst.
@compute @workgroup_size(16, 16)
fn lowest_sky(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= 1u {
        return;
    }
    var lowest = -1.0;
    for (var y = 0u; y < P.gh; y = y + 1u) {
        if src_a[y * P.gw + id.x] > P.support {
            lowest = f32(y);
        }
    }
    dst[id.x] = lowest;
}

// The horizon of each column of cells: the lowest sure sky within `radius`
// columns (src_a, lowest_sky's row), into dst past the near plane's cells.
@compute @workgroup_size(16, 16)
fn horizon(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= 1u {
        return;
    }
    let lo = select(0u, id.x - P.radius, id.x >= P.radius);
    let hi = min(id.x + P.radius, P.gw - 1u);
    var lowest = -1.0;
    for (var x = lo; x <= hi; x = x + 1u) {
        lowest = max(lowest, src_a[x]);
    }
    dst[cells() + id.x] = lowest;
}

// The mean colour of layers `base`..`base + 3` from the near (src_a) or the
// wide (src_b) blurred sums, whichever first holds `support`; w = 0 when
// neither does.
fn mean_of(c: u32, base: u32) -> vec4<f32> {
    let n = cells();
    let near = src_a[base * n + c];
    if near > P.support {
        return vec4<f32>(
            src_a[(base + 1u) * n + c] / near,
            src_a[(base + 2u) * n + c] / near,
            src_a[(base + 3u) * n + c] / near,
            1.0,
        );
    }
    let wide = src_b[base * n + c];
    if wide > P.support {
        return vec4<f32>(
            src_b[(base + 1u) * n + c] / wide,
            src_b[(base + 2u) * n + c] / wide,
            src_b[(base + 3u) * n + c] / wide,
            1.0,
        );
    }
    return vec4<f32>(0.0);
}

// Per cell: the sky's and the ground's local colours (layers 0..2, 3..5),
// whether both are known (6), whether vegetation (7) and sure sky (8) lie
// within reach, from the near and wide blurred sums (src_a, src_b) and the
// near planes (src_c: vegetation, the column horizons, sky), into dst, and
// how fully the band decides there (9). Sky through leaves lies no lower than
// the sky beside them: the band fades out over `offset` rows either side of
// `radius` rows below the column's horizon, averaged over 2·`offset` columns
// either side; a hard row or column cut draws a rectangle in a crown.
@compute @workgroup_size(16, 16)
fn cell_stats(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.gw || id.y >= P.gh {
        return;
    }
    let n = cells();
    let c = id.y * P.gw + id.x;
    let sky = mean_of(c, 0u);
    let leaf = mean_of(c, 4u);
    let known = sky.w * leaf.w;
    for (var k = 0u; k < 3u; k = k + 1u) {
        dst[k * n + c] = sky[k] * known;
        dst[(3u + k) * n + c] = leaf[k] * known;
    }
    dst[6u * n + c] = known;
    dst[7u * n + c] = src_c[c];
    dst[8u * n + c] = src_c[n + P.gw + c];
    let half = f32(P.offset);
    let span = 2 * i32(P.offset);
    var fade = 0.0;
    var columns = 0.0;
    for (var dx = -span; dx <= span; dx = dx + 1) {
        let x = i32(id.x) + dx;
        if x >= 0 && x < i32(P.gw) {
            let limit = src_c[n + u32(x)] + f32(P.radius);
            fade = fade + ramp(f32(id.y), limit + half, limit - half);
            columns = columns + 1.0;
        }
    }
    dst[9u * n + c] = fade / columns;
}

fn ramp(x: f32, low: f32, high: f32) -> f32 {
    let t = clamp((x - low) / (high - low), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// The cell stats (src_b) at a frame pixel, bilinear: the sky's and the
// ground's colours over `known` (zeros where unknown), whether vegetation
// and sure sky lie within reach, how fully the band decides under the
// horizon.
struct Local {
    sky: vec3<f32>,
    leaf: vec3<f32>,
    known: f32,
    near: f32,
    near_sky: f32,
    fade: f32,
}

fn local_at(x: u32, y: u32) -> Local {
    let n = cells();
    let canvas = vec2<f32>(f32(x + P.ox), f32(y + P.oy));
    let g = clamp(
        (canvas + 0.5) / P.cell - 0.5,
        vec2<f32>(0.0),
        vec2<f32>(f32(P.gw - 1u), f32(P.gh - 1u)),
    );
    let lo = vec2<u32>(floor(g));
    let hi = min(lo + 1u, vec2<u32>(P.gw - 1u, P.gh - 1u));
    let f = fract(g);
    var sky = vec3<f32>(0.0);
    var leaf = vec3<f32>(0.0);
    var known = 0.0;
    var near = 0.0;
    var near_sky = 0.0;
    var fade = 0.0;
    for (var k = 0u; k < 4u; k = k + 1u) {
        let cx = select(lo.x, hi.x, (k & 1u) == 1u);
        let cy = select(lo.y, hi.y, k >= 2u);
        let w = select(1.0 - f.x, f.x, (k & 1u) == 1u) * select(1.0 - f.y, f.y, k >= 2u);
        let c = cy * P.gw + cx;
        // Cells without both colours carry zeros: their weight leaves the mean.
        let v = src_b[6u * n + c] * w;
        sky = sky + v * vec3<f32>(src_b[c], src_b[n + c], src_b[2u * n + c]);
        leaf = leaf + v * vec3<f32>(src_b[3u * n + c], src_b[4u * n + c], src_b[5u * n + c]);
        known = known + v;
        near = near + w * src_b[7u * n + c];
        near_sky = near_sky + w * src_b[8u * n + c];
        fade = fade + w * src_b[9u * n + c];
    }
    return Local(sky, leaf, known, near, near_sky, fade);
}

// Among the leaves the band decides both ways; by the sure sky elsewhere it
// only adds the sky the model left out over a roof or a ridge, so a dark
// cloud never opens.
fn both_ways(i: u32, selection: f32, stats: Local) -> bool {
    return src_a[i] > 0.5 || (stats.near > 0.5 && selection > P.beside);
}

// Whether the band has both colours at a pixel, far enough apart to trust.
fn trusted(stats: Local) -> bool {
    let axis = (stats.sky - stats.leaf) / max(stats.known, 1e-6);
    return stats.known >= 0.5 && length(axis) > P.contrast;
}

// A trusted pixel's position along the leaf-to-sky line, and how fully it
// lies on the line, faded under the horizon. A colour off the line is neither
// (sunlit hedges under a white sky, flowers, a cloud by the crown): the
// model's decision stands.
fn on_line(i: u32, stats: Local) -> vec2<f32> {
    let sky = stats.sky / stats.known;
    let leaf = stats.leaf / stats.known;
    let axis = sky - leaf;
    let length2 = dot(axis, axis);
    let pixel = frame[i];
    let colour = vec3<f32>(srgb_encode(pixel.r), srgb_encode(pixel.g), srgb_encode(pixel.b));
    let t = dot(colour - leaf, axis) / length2;
    let off_line = length(colour - leaf - t * axis) / sqrt(length2);
    return vec2<f32>(t, ramp(off_line, P.line_far, P.line_near) * stats.fade);
}

// One pixel's sky weight: frame index `i`, the cell stats in src_b, the
// vegetation plane in src_a, the mountains plane in src_c.
fn sky_weight(i: u32, x: u32, y: u32) -> f32 {
    let selection = sky_at(x, y);
    // Where the model sees a mountain its edge stands: haze and snow there
    // have the sky's colour, and the band would open the rock.
    if P.mountains != 0u && src_c[i] > 0.5 {
        return selection;
    }
    let stats = local_at(x, y);
    let decides = both_ways(i, selection, stats);
    if !(decides || stats.near_sky > 0.5) || !trusted(stats) {
        return selection;
    }
    let line = on_line(i, stats);
    let decided = line.y * ramp(line.x, P.lo, P.hi) + (1.0 - line.y) * selection;
    if decides || decided <= selection {
        return select(selection, decided, decides);
    }
    // Sky added beside a roof must reach the model's sky straight up within
    // `radius` through sky-coloured pixels (a white roof under a bridge has
    // something else above it). Added by the share of sky-coloured
    // columns within `CLIMB_SPAN` that reach it: a single column stripes fair
    // hair and white fabric.
    let leaf = stats.leaf / stats.known;
    let axis = stats.sky / stats.known - leaf;
    var reached = 0.0;
    var columns = 0.0;
    for (var dx = -CLIMB_SPAN; dx <= CLIMB_SPAN; dx = dx + 1) {
        let cx = i32(x) + dx;
        if cx >= 0 && cx < i32(P.fw) && (dx == 0 || sky_coloured(u32(cx), y, leaf, axis)) {
            reached = reached + climbs(u32(cx), y, leaf, axis);
            columns = columns + 1.0;
        }
    }
    return mix(selection, decided, reached / columns);
}

// Whether pixel (x, y) lies at least halfway from `leaf` to the sky along
// `axis`.
fn sky_coloured(x: u32, y: u32, leaf: vec3<f32>, axis: vec3<f32>) -> bool {
    let pixel = frame[y * P.fw + x];
    let colour = vec3<f32>(srgb_encode(pixel.r), srgb_encode(pixel.g), srgb_encode(pixel.b));
    return dot(colour - leaf, axis) / dot(axis, axis) >= 0.5;
}

const CLIMB_SPAN: i32 = 3;

// 1 when column `x` above row `y` reaches the model's sky within `radius`
// through pixels at least halfway from `leaf` to the sky along `axis`.
fn climbs(x: u32, y: u32, leaf: vec3<f32>, axis: vec3<f32>) -> f32 {
    for (var k = 1u; k <= P.radius && k <= y; k = k + 1u) {
        if sky_at(x, y - k) >= 0.5 {
            return 1.0;
        }
        if !sky_coloured(x, y - k, leaf, axis) {
            return 0.0;
        }
    }
    return 0.0;
}

// The band's plane (packed_in) with the sky spread one pixel into the leaves
// (src_a over 0.5): a leaf's edge pixels hold some sky, which an exposure
// through a mask that stops at them leaves bright as a rim. Two pixels a
// thread, packed.
fn applied_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(packed_in[y * P.pw + x / 2u]);
    return pair[x & 1u];
}

fn spread_at(x: u32, y: u32) -> f32 {
    var weight = applied_at(x, y);
    if src_a[y * P.fw + x] <= 0.5 {
        return weight;
    }
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                weight = max(weight, applied_at(u32(nx), u32(ny)));
            }
        }
    }
    return weight;
}

@compute @workgroup_size(16, 16)
fn spread(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.fw || id.y >= P.fh {
        return;
    }
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            pair[k] = spread_at(x + k, id.y);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// The spread plane eased onto the photo's edges by a guided filter (He, Sun,
// Tang, TPAMI 2013) on the log luminance: the spread keeps the edge inside
// the leaf, the filter lets it fall off along the branch instead of cutting
// across it, and takes the sensor noise out of the band.
fn luminance_at(x: u32, y: u32) -> f32 {
    let pixel = frame[y * P.fw + x];
    return dot(max(pixel.rgb, vec3<f32>(0.0)), vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn guide_at(x: u32, y: u32) -> f32 {
    return log2(max(luminance_at(x, y), P.floor));
}

// The filter's linear coefficients of each pixel's window (radius
// `gf_radius`) over the spread plane (packed_in), one pixel a thread, as two
// halves of one word into packed_out.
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
                let weight = applied_at(u32(nx), u32(ny));
                mean_i = mean_i + guide;
                mean_p = mean_p + weight;
                mean_ii = mean_ii + guide * guide;
                mean_ip = mean_ip + guide * weight;
                count = count + 1.0;
            }
        }
    }
    mean_i = mean_i / count;
    mean_p = mean_p / count;
    let variance = mean_ii / count - mean_i * mean_i;
    let covariance = mean_ip / count - mean_i * mean_p;
    let a = covariance / (variance + P.eps);
    packed_out[id.y * P.fw + id.x] = pack2x16float(vec2<f32>(a, mean_p - a * mean_i));
}

// On the leaves (src_a over 0.5) the spread plane (packed_in) eased over its
// 3x3, or the filtered one where it is higher, elsewhere the spread plane,
// two pixels a thread, packed: the window means of the coefficients (src_c,
// read as their bits) applied to the guide.
fn filtered_at(x: u32, y: u32) -> f32 {
    if src_a[y * P.fw + x] <= 0.5 {
        return applied_at(x, y);
    }
    let r = i32(P.gf_radius);
    var sum = vec2<f32>(0.0);
    var count = 0.0;
    var eased = 0.0;
    var near = 0.0;
    for (var dy = -r; dy <= r; dy = dy + 1) {
        for (var dx = -r; dx <= r; dx = dx + 1) {
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                sum = sum + unpack2x16float(bitcast<u32>(src_c[u32(ny) * P.fw + u32(nx)]));
                count = count + 1.0;
                if abs(dx) <= 1 && abs(dy) <= 1 {
                    eased = eased + applied_at(u32(nx), u32(ny));
                    near = near + 1.0;
                }
            }
        }
    }
    let mean = sum / count;
    // Never under the spread plane, eased: averaged over a dense twig cluster
    // the filter would hand back sky the spread took. The spread is
    // a 3x3 maximum, so taken raw it squares every hole it opens in a crown
    // its 3x3 mean rounds them. The filter only adds the fall-off
    // into the leaf, along the branch.
    return max(eased / near, clamp(mean.x * guide_at(x, y) + mean.y, 0.0, 1.0));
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
            pair[k] = filtered_at(x + k, id.y);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// A leaf-edge pixel mixes leaf and sky, and a masked exposure scales its whole
// light by its weight: a weight above the sky's share of that light draws a
// black line, one below a white line at strong exposures. Where the band
// decides both ways, a pixel within `hold_radius` of sure sky and sure leaf,
// with light between theirs, keeps the band's
// weight only while, under the strongest darkening, its result stays between
// the darkened sky and the leaf.
fn band_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(bitcast<u32>(src_c[y * P.pw + x / 2u]));
    return pair[x & 1u];
}

// The snap alone, packed, where hold_refs binds it (dst, read as its bits).
fn snapped_at(x: u32, y: u32) -> f32 {
    let pair = unpack2x16unorm(bitcast<u32>(dst[y * P.pw + x / 2u]));
    return pair[x & 1u];
}

// Per pixel, as two halves of one word into packed_out: its luminance, and
// its flags: 1 when the band's plane (src_c, read as its bits), or off the
// leaves the snap, is sure sky over its 3x3, 2 when sure leaf, plus 4 where
// the band decides both ways (the colour band in packed_in, the vegetation
// in src_a, the stats in src_b) with 0.9 times how fully its colour lies on
// the leaf-to-sky line as the fraction; 4 + 8 and 0.9 off the leaves where
// the band's 0.5 contour crosses its 3x3.
@compute @workgroup_size(16, 16)
fn hold_refs(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.fw || id.y >= P.fh {
        return;
    }
    let i = id.y * P.fw + id.x;
    let stats = local_at(id.x, id.y);
    let decides = both_ways(i, sky_at(id.x, id.y), stats) && trusted(stats);
    // Off the leaves a pixel is sure sky where the band and the snap (dst)
    // both say so, sure ground where either does: the colour band reads rock
    // and snow the colour of haze as part sky, the snap may cross a pixel or
    // two off the photo's edge.
    let off = !decides && src_a[i] <= 0.5;
    var lowest = 1.0;
    var highest = 0.0;
    var crossing = vec2<f32>(1.0, 0.0);
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            let nx = i32(id.x) + dx;
            let ny = i32(id.y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                let band = band_at(u32(nx), u32(ny));
                let both = min(band, snapped_at(u32(nx), u32(ny)));
                crossing = vec2<f32>(min(crossing.x, band), max(crossing.y, band));
                let weight = select(band, both, off);
                lowest = min(lowest, weight);
                highest = max(highest, weight);
            }
        }
    }
    var flags = select(0.0, 1.0, lowest >= P.sure) + select(0.0, 2.0, highest <= P.leaf_sky);
    if decides {
        flags = flags + 4.0 + 0.9 * on_line(i, stats).y;
    } else if off && crossing.x < 0.5 && crossing.y >= 0.5 {
        // On the band's edge only: its 0.5 contour crosses the 3x3. The snap
        // may cross a few pixels off it, over sky darker than the sky beyond.
        flags = flags + 12.9;
    }
    packed_out[i] = pack2x16float(vec2<f32>(luminance_at(id.x, id.y), flags));
}

fn srgb_decode(value: f32) -> f32 {
    return select(pow((value + 0.055) / 1.055, 2.4), value / 12.92, value <= 0.04045);
}

fn decoded_luminance(colour: vec3<f32>) -> f32 {
    let rgb = vec3<f32>(srgb_decode(colour.r), srgb_decode(colour.g), srgb_decode(colour.b));
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// The band's plane (packed_in) with its edge pixels held between the sky
// and the leaf they mix, from hold_refs' words (src_c, read as their
// bits). The leaf is the sure leaf's luminance within the radius, weighted by
// inverse squared distance so the adjacent leaf counts rather than the
// crown's texture behind it; the sky is the sure sky farthest from the leaf.
// A hole too small for sure sky takes the sky's local colour (src_b); a twig
// too thin for sure leaf, its pixel farthest from the sky. Off the
// leaf-to-sky line the band's weight stands.
fn held_at(x: u32, y: u32) -> f32 {
    let weight = applied_at(x, y);
    let own = unpack2x16float(bitcast<u32>(src_c[y * P.fw + x]));
    let bits = u32(own.y);
    // Outside the band's decision, or a leaf whose 3x3 is all leaf.
    if (bits & 4u) == 0u || (bits & 3u) == 2u {
        return weight;
    }
    let r = i32(P.hold_radius);
    var sky = vec2<f32>(0.0);
    var leaf = vec2<f32>(0.0);
    var sky_low = 3.0e38;
    var sky_high = 0.0;
    var darkest = 3.0e38;
    var brightest = 0.0;
    for (var dy = -r; dy <= r; dy = dy + 1) {
        for (var dx = -r; dx <= r; dx = dx + 1) {
            let nx = i32(x) + dx;
            let ny = i32(y) + dy;
            if nx >= 0 && ny >= 0 && nx < i32(P.fw) && ny < i32(P.fh) {
                let word = unpack2x16float(bitcast<u32>(src_c[u32(ny) * P.fw + u32(nx)]));
                let flags = u32(word.y) & 3u;
                let near = 1.0 / f32(max(dx * dx + dy * dy, 1));
                if flags == 1u {
                    sky = sky + near * vec2<f32>(word.x, 1.0);
                    sky_low = min(sky_low, word.x);
                    sky_high = max(sky_high, word.x);
                } else {
                    darkest = min(darkest, word.x);
                    brightest = max(brightest, word.x);
                }
                if flags == 2u {
                    leaf = leaf + near * vec2<f32>(word.x, 1.0);
                }
            }
        }
    }
    var s = sky.x / max(sky.y, 1e-6);
    var l = leaf.x / max(leaf.y, 1e-6);
    // Off the leaves (ridges, roofs) a pixel between the sure sky and ground
    // beside it takes the sky's share of its light: in a solid edge no hole
    // hides behind a mixed pixel, and a weight over that share blackens it
    // under the darkened sky, one under leaves it a bright rim.
    if (bits & 8u) != 0u {
        let m = max(own.x, P.floor);
        if sky.y == 0.0 || leaf.y == 0.0 || (m - l) * (m - s) >= 0.0
            || abs(s - l) < P.contrast * max(s, l) {
            return weight;
        }
        return clamp((m - l) / (s - l) * s / m, 0.0, 1.0);
    }
    if sky.y == 0.0 || leaf.y == 0.0 {
        let stats = local_at(x, y);
        let local_sky = decoded_luminance(stats.sky / stats.known);
        let local_leaf = decoded_luminance(stats.leaf / stats.known);
        s = select(s, local_sky, sky.y == 0.0);
        l = select(l, select(brightest, darkest, local_sky > local_leaf), leaf.y == 0.0);
        if brightest < darkest {
            return weight;
        }
    }
    if sky.y > 0.0 {
        s = select(sky_low, sky_high, s > l);
    }
    s = max(s, P.floor);
    l = max(l, P.floor);
    let m = max(own.x, P.floor);
    // Not between the two: the leaf's own texture, a fringe, a cloud.
    if (m - l) * (m - s) >= 0.0 {
        return weight;
    }
    // Under the darkening `hold_dark` its light m (1 - (1 - g) w) must stay
    // under the leaf's and over the darkened sky's.
    let g = P.hold_dark;
    let under_leaf = (1.0 - l / m) / (1.0 - g);
    let over_sky = (1.0 - g * s / m) / (1.0 - g);
    let held = clamp(
        weight,
        clamp(min(under_leaf, over_sky), 0.0, 1.0),
        clamp(max(under_leaf, over_sky), 0.0, 1.0),
    );
    return mix(weight, held, fract(own.y) / 0.9);
}

@compute @workgroup_size(16, 16)
fn hold(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.fw || id.y >= P.fh {
        return;
    }
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            pair[k] = held_at(x + k, id.y);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// The sky's weight on the frame, two pixels a thread, packed.
@compute @workgroup_size(16, 16)
fn apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = 2u * id.x;
    if x >= P.fw || id.y >= P.fh {
        return;
    }
    var pair = vec2<f32>(0.0, 0.0);
    for (var k = 0u; k < 2u; k = k + 1u) {
        if x + k < P.fw {
            pair[k] = sky_weight(id.y * P.fw + x + k, x + k, id.y);
        }
    }
    packed_out[id.y * P.pw + id.x] = pack2x16unorm(pair);
}

// The Vegetation mask, one pixel a thread: the model says where the leaves
// are, the sky's colour edge (src_b) draws them against the sky. `1 - edge`
// times the model's vegetation (src_a) share of what it does not call sky
// (src_c): in a crown that share is whole and the sky's edge stands, holes
// included; against the ground the sky is nil and the model's edge stands.
// Then density and invert, as `finish`, into dst.
@compute @workgroup_size(16, 16)
fn vegetation(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= P.fw || id.y >= P.fh {
        return;
    }
    let i = id.y * P.fw + id.x;
    let share = clamp(src_a[i] / max(1.0 - src_c[i], 1e-3), 0.0, 1.0);
    let weight = clamp((1.0 - src_b[i]) * share * P.density, 0.0, 1.0);
    dst[i] = select(weight, 1.0 - weight, P.invert == 1u);
}
