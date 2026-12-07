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

use redlnx_core::raw_cfa::{RawCfaFrame, check_cancelled};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Translation {
    pub dx: f32,
    pub dy: f32,
    pub rotation_radians: f32,
    pub correlation: f32,
    #[serde(skip)]
    cosine: f32,
    #[serde(skip)]
    sine: f32,
}

impl Default for Translation {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            rotation_radians: 0.0,
            correlation: 1.0,
            cosine: 1.0,
            sine: 0.0,
        }
    }
}

impl Translation {
    fn new(dx: f32, dy: f32, rotation_radians: f32, correlation: f32) -> Self {
        let (sine, cosine) = rotation_radians.sin_cos();
        Self {
            dx,
            dy,
            rotation_radians,
            correlation,
            cosine,
            sine,
        }
    }

    pub(super) fn map(self, x: f32, y: f32, width: usize, height: usize) -> [f32; 2] {
        let cx = (width - 1) as f32 * 0.5;
        let cy = (height - 1) as f32 * 0.5;
        [
            x + self.dx + (self.cosine - 1.0) * (x - cx) - self.sine * (y - cy),
            y + self.dy + self.sine * (x - cx) + (self.cosine - 1.0) * (y - cy),
        ]
    }

    pub(super) fn border_displacement(self, width: usize, height: usize) -> [f32; 2] {
        let rx = (width - 1) as f32 * 0.5;
        let ry = (height - 1) as f32 * 0.5;
        [
            (self.cosine - 1.0).abs() * rx + self.sine.abs() * ry,
            self.sine.abs() * rx + (self.cosine - 1.0).abs() * ry,
        ]
    }
}

pub(super) struct Proxy {
    width: usize,
    height: usize,
    data: Vec<f32>,
    valid: Vec<u8>,
}

struct Field {
    x: usize,
    y: usize,
    center: [f32; 2],
    shift: [f32; 2],
    quality: f32,
}

fn fit_rigid(fields: &[Field], indices: &[usize]) -> Option<Translation> {
    let mut weight = 0.0;
    let (mut p, mut q) = ([0.0_f32; 2], [0.0_f32; 2]);
    for &i in indices {
        let field = &fields[i];
        weight += field.quality;
        for axis in 0..2 {
            p[axis] += field.center[axis] * field.quality;
            q[axis] += (field.center[axis] + field.shift[axis]) * field.quality;
        }
    }
    if weight <= 0.0 {
        return None;
    }
    for axis in 0..2 {
        p[axis] /= weight;
        q[axis] /= weight;
    }
    let (mut dot, mut cross) = (0.0, 0.0);
    for &i in indices {
        let field = &fields[i];
        let px = field.center[0] - p[0];
        let py = field.center[1] - p[1];
        let qx = field.center[0] + field.shift[0] - q[0];
        let qy = field.center[1] + field.shift[1] - q[1];
        dot += field.quality * (px * qx + py * qy);
        cross += field.quality * (px * qy - py * qx);
    }
    if dot.abs() + cross.abs() < 1.0 {
        return None;
    }
    let angle = cross.atan2(dot);
    if angle.abs() > 2.0_f32.to_radians() {
        return None;
    }
    let (s, c) = angle.sin_cos();
    Some(Translation::new(
        q[0] - c * p[0] + s * p[1],
        q[1] - s * p[0] - c * p[1],
        angle,
        0.0,
    ))
}

fn model_residual(model: Translation, field: &Field) -> f32 {
    let [x, y] = field.center;
    let dx = model.dx + (model.cosine - 1.0) * x - model.sine * y;
    let dy = model.dy + model.sine * x + (model.cosine - 1.0) * y;
    (dx - field.shift[0]).hypot(dy - field.shift[1])
}

fn separated(fields: &[Field], indices: &[usize]) -> bool {
    indices.iter().any(|&a| {
        indices.iter().any(|&b| {
            fields[a].x.abs_diff(fields[b].x) >= 2 || fields[a].y.abs_diff(fields[b].y) >= 2
        })
    })
}

impl Proxy {
    pub(super) fn from_frame(
        frame: &RawCfaFrame,
        scale: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, String> {
        let (width, height) = (frame.width / 2, frame.height / 2);
        let mut data = vec![0.0; width * height];
        let mut valid = vec![0; width * height];
        for y in 0..height {
            check_cancelled(cancelled)?;
            for x in 0..width {
                let mut luma = 0_f32;
                let mut maximum = 0_f32;
                for phase in 0..4 {
                    let v = frame.data[(2 * y + phase / 2) * frame.width + 2 * x + phase % 2];
                    luma += v * if frame.pattern[phase] == 1 {
                        0.375
                    } else {
                        0.125
                    };
                    maximum = maximum.max(v);
                }
                data[y * width + x] = luma * scale;
                let [l, t, r, b] = frame.active_area;
                valid[y * width + x] = u8::from(
                    maximum < 0.94 && 2 * x >= l && 2 * y >= t && 2 * x + 1 < r && 2 * y + 1 < b,
                );
            }
        }
        Ok(Self {
            width,
            height,
            data,
            valid,
        })
    }

    fn half(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut data = vec![0.0; width * height];
        let mut valid = vec![0; width * height];
        for y in 0..height {
            for x in 0..width {
                let indices = [
                    2 * y * self.width + 2 * x,
                    2 * y * self.width + 2 * x + 1,
                    (2 * y + 1) * self.width + 2 * x,
                    (2 * y + 1) * self.width + 2 * x + 1,
                ];
                data[y * width + x] = indices.iter().map(|&i| self.data[i]).sum::<f32>() * 0.25;
                valid[y * width + x] = u8::from(indices.iter().all(|&i| self.valid[i] != 0));
            }
        }
        Self {
            width,
            height,
            data,
            valid,
        }
    }

    fn at(&self, x: f32, y: f32) -> Option<f32> {
        if x < 1.0 || y < 1.0 || x >= self.width as f32 - 2.0 || y >= self.height as f32 - 2.0 {
            return None;
        }
        let ix = x.floor() as usize;
        let iy = y.floor() as usize;
        let indices = [
            iy * self.width + ix,
            iy * self.width + ix + 1,
            (iy + 1) * self.width + ix,
            (iy + 1) * self.width + ix + 1,
        ];
        if indices.iter().any(|&i| self.valid[i] == 0) {
            return None;
        }
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let [a, b, c, d] = indices.map(|i| self.data[i]);
        Some((a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy)
    }

    fn gradient_at(&self, x: f32, y: f32) -> Option<[f64; 2]> {
        let tl = self.at(x - 1.0, y - 1.0)?;
        let top = self.at(x, y - 1.0)?;
        let tr = self.at(x + 1.0, y - 1.0)?;
        let left = self.at(x - 1.0, y)?;
        let right = self.at(x + 1.0, y)?;
        let bl = self.at(x - 1.0, y + 1.0)?;
        let bottom = self.at(x, y + 1.0)?;
        let br = self.at(x + 1.0, y + 1.0)?;
        // Sobel's transverse smoothing limits independent RAW noise and the
        // bandwidth mismatch introduced by same-phase subpixel resampling.
        Some([
            f64::from((tr + 2.0 * right + br - tl - 2.0 * left - bl) * 0.125),
            f64::from((bl + 2.0 * bottom + br - tl - 2.0 * top - tr) * 0.125),
        ])
    }
}

fn score(reference: &Proxy, moving: &Proxy, dx: f32, dy: f32, step: usize) -> Option<f32> {
    score_model(reference, moving, Translation::new(dx, dy, 0.0, 0.0), step)
}

fn score_model(reference: &Proxy, moving: &Proxy, model: Translation, step: usize) -> Option<f32> {
    let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0.0_f64, 0.0, 0.0, 0.0, 0.0, 0.0);
    for y in (3..reference.height - 3).step_by(step) {
        for x in (3..reference.width - 3).step_by(step) {
            let i = y * reference.width + x;
            if reference.valid[i] == 0 {
                continue;
            }
            let [sx, sy] = model.map(x as f32, y as f32, reference.width, reference.height);
            let Some(v) = moving.at(sx, sy) else {
                continue;
            };
            let av = f64::from(reference.data[i]);
            let bv = f64::from(v);
            n += 1.0;
            a += av;
            b += bv;
            aa += av * av;
            bb += bv * bv;
            ab += av * bv;
        }
    }
    if n < 128.0 {
        return None;
    }
    let va = aa - a * a / n;
    let vb = bb - b * b / n;
    if va < 1e-5 || vb < 1e-5 {
        return None;
    }
    Some(((ab - a * b / n) / (va * vb).sqrt()) as f32)
}

fn edge_agreement(
    reference: &Proxy,
    moving: &Proxy,
    shift: [f32; 2],
    bounds: [usize; 4],
) -> Option<f32> {
    let [l, t, r, b] = bounds;
    let step = ((r - l) / 192).max(1);
    let (mut rr, mut mm, mut rm, mut support) = (0.0_f64, 0.0, 0.0, 0);
    for y in (t..b).step_by(step) {
        for x in (l..r).step_by(step) {
            let Some([gx, gy]) = reference.gradient_at(x as f32, y as f32) else {
                continue;
            };
            if gx * gx + gy * gy < 1e-4 {
                continue;
            }
            let sx = x as f32 + shift[0];
            let sy = y as f32 + shift[1];
            let Some([mx, my]) = moving.gradient_at(sx, sy) else {
                continue;
            };
            rr += gx * gx + gy * gy;
            mm += mx * mx + my * my;
            rm += gx * mx + gy * my;
            support += 1;
        }
    }
    (support >= 128 && rr > 1e-8 && mm > 1e-8).then(|| (rm / (rr * mm).sqrt()) as f32)
}

/// Linear radiance is averaged before registration so dark-frame noise is not
/// amplified by logarithms or censored before spatial averaging. The fractional
/// translation fit uses the longest exposure's gradients at an eight-pixel
/// bandwidth; its coordinates still retain subpixel sensor precision.
pub(super) fn align(
    reference: &Proxy,
    moving: &Proxy,
    cancelled: &dyn Fn() -> bool,
) -> Result<Translation, String> {
    if reference.width < 32 || reference.height < 32 {
        return Err("HDR registration requires sensor dimensions of at least 64 pixels".into());
    }
    let mut a_levels = Vec::new();
    let mut b_levels = Vec::new();
    let mut a = reference.half().half();
    let mut b = moving.half().half();
    loop {
        let small = a.width.max(a.height) <= 192;
        a_levels.push(a);
        b_levels.push(b);
        if small {
            break;
        }
        a = a_levels.last().ok_or("missing alignment pyramid")?.half();
        b = b_levels.last().ok_or("missing alignment pyramid")?.half();
    }
    let mut dx = 0.0;
    let mut dy = 0.0;
    for level in (0..a_levels.len()).rev() {
        check_cancelled(cancelled)?;
        let a = &a_levels[level];
        let b = &b_levels[level];
        let coarsest = level == a_levels.len() - 1;
        if !coarsest {
            dx *= 2.0;
            dy *= 2.0;
        }
        let radius = if coarsest { 24 } else { 2 };
        let cx = dx;
        let cy = dy;
        let mut best = -1.0;
        let step = if coarsest { 2 } else { (a.width / 256).max(1) };
        for oy in -radius..=radius {
            check_cancelled(cancelled)?;
            for ox in -radius..=radius {
                let sx = cx + ox as f32;
                let sy = cy + oy as f32;
                if let Some(value) = score(a, b, sx, sy, step)
                    && value > best
                {
                    best = value;
                    dx = sx;
                    dy = sy;
                }
            }
        }
        if best < 0.65 {
            return Err("insufficient common image content or unreliable translation".into());
        }
    }
    let reference = &a_levels[0];
    let moving = &b_levels[0];
    let bounds = [3, 3, reference.width - 3, reference.height - 3];
    let refined = refine(reference, moving, [dx, dy], bounds, cancelled)?;
    dx = refined[0];
    dy = refined[1];
    let correlation = score(reference, moving, dx, dy, (reference.width / 320).max(1))
        .ok_or("too few reliable registration samples")?;
    if correlation < 0.80 {
        return Err(format!(
            "translation confidence is too low ({correlation:.3})"
        ));
    }
    // Smaller fields separate static detail from adjacent moving clouds/water.
    // Require matched edges and a spatially separated translation consensus;
    // low-frequency global luminance correlation alone can match different views.
    let mut candidates = Vec::with_capacity(16);
    let mut fields = Vec::with_capacity(16);
    for qy in 0..4 {
        for qx in 0..4 {
            let bounds = [
                3 + qx * reference.width / 4,
                3 + qy * reference.height / 4,
                ((qx + 1) * reference.width / 4).saturating_sub(3),
                ((qy + 1) * reference.height / 4).saturating_sub(3),
            ];
            if bounds[0] + 3 >= bounds[2] || bounds[1] + 3 >= bounds[3] {
                continue;
            }
            match refine(reference, moving, [dx, dy], bounds, cancelled) {
                Ok(local) => {
                    let edges = edge_agreement(reference, moving, local, bounds);
                    fields.push(format!(
                        "tile{} full=({:.3},{:.3}) drift={:.3} edges={:?}",
                        qy * 4 + qx,
                        local[0] * 8.0,
                        local[1] * 8.0,
                        8.0 * (local[0] - dx).hypot(local[1] - dy),
                        edges
                    ));
                    if let Some(edges) = edges.filter(|value| *value >= 0.60) {
                        candidates.push(Field {
                            x: qx,
                            y: qy,
                            center: [
                                (bounds[0] + bounds[2]) as f32 * 4.0 - reference.width as f32 * 4.0,
                                (bounds[1] + bounds[3]) as f32 * 4.0
                                    - reference.height as f32 * 4.0,
                            ],
                            shift: [local[0] * 8.0, local[1] * 8.0],
                            quality: edges,
                        });
                    }
                }
                Err(error) => fields.push(format!("tile{} {error}", qy * 4 + qx)),
            }
            check_cancelled(cancelled)?;
        }
    }
    let mut consensus = Vec::new();
    let mut consensus_quality = 0.0;
    for seed in &candidates {
        let cluster: Vec<usize> = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                (candidate.shift[0] - seed.shift[0]).hypot(candidate.shift[1] - seed.shift[1])
                    <= 2.0
            })
            .map(|(index, _)| index)
            .collect();
        let quality: f32 = cluster.iter().map(|&i| candidates[i].quality).sum();
        if separated(&candidates, &cluster)
            && (cluster.len() > consensus.len()
                || (cluster.len() == consensus.len() && quality > consensus_quality))
        {
            consensus = cluster;
            consensus_quality = quality;
        }
    }
    let mut model = Translation::new(dx * 8.0, dy * 8.0, 0.0, 0.0);
    if !consensus.is_empty() {
        let median = |axis: usize| {
            let mut values: Vec<f32> = consensus
                .iter()
                .map(|&i| candidates[i].shift[axis])
                .collect();
            values.sort_by(f32::total_cmp);
            (values[(values.len() - 1) / 2] + values[values.len() / 2]) * 0.5
        };
        model = Translation::new(median(0), median(1), 0.0, 0.0);
        consensus.retain(|&i| model_residual(model, &candidates[i]) <= 2.0);
        consensus_quality = consensus.iter().map(|&i| candidates[i].quality).sum();
    }
    // Deterministic pair consensus estimates a small camera roll without a
    // projective warp. Three agreeing local fields prevent a two-point fit from
    // manufacturing confidence; motion fields remain outliers.
    for a in 0..candidates.len() {
        for b in a + 1..candidates.len() {
            let Some(seed) = fit_rigid(&candidates, &[a, b]) else {
                continue;
            };
            let indices: Vec<usize> = (0..candidates.len())
                .filter(|&i| model_residual(seed, &candidates[i]) <= 2.0)
                .collect();
            if indices.len() < 3 || !separated(&candidates, &indices) {
                continue;
            }
            let Some(refined) = fit_rigid(&candidates, &indices) else {
                continue;
            };
            let indices: Vec<usize> = indices
                .into_iter()
                .filter(|&i| model_residual(refined, &candidates[i]) <= 2.0)
                .collect();
            let quality: f32 = indices.iter().map(|&i| candidates[i].quality).sum();
            if indices.len() >= 3
                && separated(&candidates, &indices)
                && (indices.len() > consensus.len()
                    || (indices.len() == consensus.len() && quality > consensus_quality))
            {
                consensus = indices;
                consensus_quality = quality;
                model = refined;
            }
        }
    }
    if consensus.len() < 2 || !separated(&candidates, &consensus) {
        return Err(format!(
            "scene requires rotation/perspective alignment or has insufficient stable detail; global full=({:.3},{:.3}) correlation={correlation:.4}; {}",
            dx * 8.0,
            dy * 8.0,
            fields.join("; ")
        ));
    }
    let proxy_model = Translation::new(model.dx / 8.0, model.dy / 8.0, model.rotation_radians, 0.0);
    let correlation = score_model(
        reference,
        moving,
        proxy_model,
        (reference.width / 320).max(1),
    )
    .ok_or("too few reliable registration samples")?;
    if correlation < 0.80 {
        return Err(format!(
            "local translation consensus has low global confidence ({correlation:.3})"
        ));
    }
    model.correlation = correlation;
    Ok(model)
}

fn refine(
    reference: &Proxy,
    moving: &Proxy,
    initial: [f32; 2],
    bounds: [usize; 4],
    cancelled: &dyn Fn() -> bool,
) -> Result<[f32; 2], String> {
    let [l, t, r, b] = bounds;
    let mut shift = initial;
    let step = ((r - l) / 192).max(1);
    for _ in 0..18 {
        check_cancelled(cancelled)?;
        // A small radiance offset absorbs black-level rounding without letting
        // dark-frame noise determine the registration gradients.
        let mut bias = 0.0_f64;
        let mut count = 0;
        for y in (t..b).step_by(step) {
            for x in (l..r).step_by(step) {
                if reference.valid[y * reference.width + x] == 0 {
                    continue;
                }
                if let Some(v) = moving.at(x as f32 + shift[0], y as f32 + shift[1]) {
                    let residual = f64::from(v - reference.data[y * reference.width + x]);
                    if residual.abs() < 0.3 {
                        bias += residual;
                        count += 1;
                    }
                }
            }
        }
        if count < 128 {
            return Err("too few well exposed registration samples".into());
        }
        bias /= f64::from(count);
        let (mut hxx, mut hxy, mut hyy, mut bx, mut by, mut support) =
            (0.0_f64, 0.0, 0.0, 0.0, 0.0, 0);
        for y in (t..b).step_by(step) {
            for x in (l..r).step_by(step) {
                let i = y * reference.width + x;
                if reference.valid[i] == 0 {
                    continue;
                }
                let sx = x as f32 + shift[0];
                let sy = y as f32 + shift[1];
                let (Some(v), Some([gx, gy])) =
                    (moving.at(sx, sy), reference.gradient_at(x as f32, y as f32))
                else {
                    continue;
                };
                let residual = f64::from(v - reference.data[i]) - bias;
                let weight = (0.08 / residual.abs().max(0.08)).powi(2);
                hxx += weight * gx * gx;
                hxy += weight * gx * gy;
                hyy += weight * gy * gy;
                bx += weight * gx * residual;
                by += weight * gy * residual;
                if gx * gx + gy * gy > 1e-5 {
                    support += 1;
                }
            }
        }
        let det = hxx * hyy - hxy * hxy;
        if support < 128 || det < 1e-6 || det / (hxx + hyy).powi(2) < 0.001 {
            return Err("registration has insufficient directional texture".into());
        }
        let sx = ((-hyy * bx + hxy * by) / det).clamp(-0.75, 0.75) as f32;
        let sy = ((hxy * bx - hxx * by) / det).clamp(-0.75, 0.75) as f32;
        shift[0] += sx;
        shift[1] += sy;
        if (shift[0] - initial[0]).hypot(shift[1] - initial[1]) > 4.0 {
            return Err("registration failed to converge on a translation".into());
        }
        if sx.hypot(sy) < 0.005 {
            break;
        }
    }
    Ok(shift)
}
