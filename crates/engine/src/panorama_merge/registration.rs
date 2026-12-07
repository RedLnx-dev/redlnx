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

//! Pinhole homographies, robust correspondence fitting and shared-reference optimization.
//! The overlap graph/reference composition follows OpenPano's stitcher; see NOTICE.

use nalgebra::{DMatrix, DVector, Matrix3, Vector3};

use super::{Source, check_cancelled};

pub(super) type Homography = Matrix3<f64>;
pub(super) type Point = [f64; 2];

pub(super) struct Connection {
    pub a: usize,
    pub b: usize,
    /// Maps b's oriented source coordinates into a's coordinates.
    pub transform: Homography,
    pub matches: Vec<(Point, Point)>,
    pub rms: f64,
}

pub(super) fn project(matrix: &Homography, p: Point) -> Option<Point> {
    let q = matrix * Vector3::new(p[0], p[1], 1.0);
    (q.iter().all(|v| v.is_finite()) && q[2].abs() > 1e-9).then(|| [q[0] / q[2], q[1] / q[2]])
}

fn hamming(a: &[u64; 8], b: &[u64; 8], stop: u32) -> u32 {
    let mut value = 0;
    for (a, b) in a.iter().zip(b) {
        value += (a ^ b).count_ones();
        if value >= stop {
            break;
        }
    }
    value
}

fn descriptor_matches(
    a: &Source,
    b: &Source,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<(Point, Point)>, String> {
    let mut reverse = vec![(u32::MAX, usize::MAX); b.features.len()];
    let mut forward = Vec::new();
    for (ai, fa) in a.features.iter().enumerate() {
        if ai % 32 == 0 {
            check_cancelled(cancelled)?;
        }
        let mut first = (u32::MAX, usize::MAX);
        let mut second = u32::MAX;
        for (bi, fb) in b.features.iter().enumerate() {
            // Keep the reverse nearest-neighbour exact as well as the ratio test.
            let distance = hamming(&fa.descriptor, &fb.descriptor, second.max(reverse[bi].0));
            if distance < reverse[bi].0 {
                reverse[bi] = (distance, ai);
            }
            if distance < first.0 {
                second = first.0;
                first = (distance, bi);
            } else if distance < second {
                second = distance;
            }
        }
        if first.0 < 110 && (first.0 as f64) < 0.75 * second as f64 {
            forward.push((ai, first.1));
        }
    }
    Ok(forward
        .into_iter()
        .filter(|(ai, bi)| reverse[*bi].1 == *ai)
        .map(|(ai, bi)| (a.features[ai].point, b.features[bi].point))
        .collect())
}

fn normalization(points: &[Point]) -> Homography {
    let count = points.len() as f64;
    let center: Point = std::array::from_fn(|c| points.iter().map(|p| p[c]).sum::<f64>() / count);
    let distance = points
        .iter()
        .map(|p| (p[0] - center[0]).hypot(p[1] - center[1]))
        .sum::<f64>()
        / count;
    let scale = 2_f64.sqrt() / distance.max(1e-9);
    Homography::new(
        scale,
        0.0,
        -center[0] * scale,
        0.0,
        scale,
        -center[1] * scale,
        0.0,
        0.0,
        1.0,
    )
}

/// Hartley normalization avoids the conditioning loss of full-resolution pixel coordinates.
fn fit(matches: &[(Point, Point)]) -> Option<Homography> {
    if matches.len() < 4 {
        return None;
    }
    let a: Vec<_> = matches.iter().map(|m| m.0).collect();
    let b: Vec<_> = matches.iter().map(|m| m.1).collect();
    let na = normalization(&a);
    let nb = normalization(&b);
    let mut design = DMatrix::<f64>::zeros(matches.len() * 2, 8);
    let mut target = DVector::<f64>::zeros(matches.len() * 2);
    for (i, (a, b)) in matches.iter().enumerate() {
        let [u, v] = project(&na, *a)?;
        let [x, y] = project(&nb, *b)?;
        for (column, value) in [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y]
            .into_iter()
            .enumerate()
        {
            design[(2 * i, column)] = value;
        }
        for (column, value) in [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y]
            .into_iter()
            .enumerate()
        {
            design[(2 * i + 1, column)] = value;
        }
        target[2 * i] = u;
        target[2 * i + 1] = v;
    }
    let solution = design.svd(true, true).solve(&target, 1e-10).ok()?;
    let h = Homography::new(
        solution[0],
        solution[1],
        solution[2],
        solution[3],
        solution[4],
        solution[5],
        solution[6],
        solution[7],
        1.0,
    );
    let h = na.try_inverse()? * h * nb;
    (h[(2, 2)].abs() > 1e-9 && h.determinant().abs() > 1e-10).then(|| h / h[(2, 2)])
}

fn error(h: &Homography, inverse: &Homography, a: Point, b: Point) -> f64 {
    let Some(ab) = project(h, b) else {
        return f64::INFINITY;
    };
    let Some(ba) = project(inverse, a) else {
        return f64::INFINITY;
    };
    ((ab[0] - a[0]).powi(2)
        + (ab[1] - a[1]).powi(2)
        + (ba[0] - b[0]).powi(2)
        + (ba[1] - b[1]).powi(2))
        * 0.5
}

pub(super) fn connect(
    a: usize,
    b: usize,
    sources: &[Source],
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Connection>, String> {
    let matches = descriptor_matches(&sources[a], &sources[b], cancelled)?;
    if matches.len() < 18 {
        return Ok(None);
    }
    let threshold = 3.0 * sources[a].proxy_scale.max(sources[b].proxy_scale);
    let mut seed = 0x9e37_79b9_u64 ^ ((a as u64) << 16) ^ b as u64;
    let mut best = Vec::new();
    let mut iterations = 2500;
    let mut iteration = 0;
    while iteration < iterations {
        if iteration % 64 == 0 {
            check_cancelled(cancelled)?;
        }
        let mut sample = Vec::with_capacity(4);
        let mut used = Vec::with_capacity(4);
        while used.len() < 4 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let i = seed as usize % matches.len();
            if !used.contains(&i) {
                used.push(i);
                sample.push(matches[i]);
            }
        }
        if let Some(h) = fit(&sample)
            && let Some(inverse) = h.try_inverse()
        {
            let inliers: Vec<_> = matches
                .iter()
                .copied()
                .filter(|(a, b)| error(&h, &inverse, *a, *b) < threshold * threshold)
                .collect();
            if inliers.len() > best.len() {
                let fraction = inliers.len() as f64 / matches.len() as f64;
                let required =
                    (-0.001_f64.ln() / -(1.0 - fraction.powi(4)).max(1e-9).ln()) as usize;
                iterations = iterations.min(required.max(128));
                best = inliers;
            }
        }
        iteration += 1;
    }
    if best.len() < 18 || best.len() * 5 < matches.len() {
        return Ok(None);
    }
    let Some(mut h) = fit(&best) else {
        return Ok(None);
    };
    for _ in 0..3 {
        let Some(inverse) = h.try_inverse() else {
            return Ok(None);
        };
        best.retain(|(a, b)| error(&h, &inverse, *a, *b) < threshold * threshold);
        let Some(refined) = fit(&best) else {
            return Ok(None);
        };
        h = refined;
    }
    let inverse = h.try_inverse().ok_or("Singular panorama connection")?;
    let rms = (best
        .iter()
        .map(|(a, b)| error(&h, &inverse, *a, *b))
        .sum::<f64>()
        / best.len() as f64)
        .sqrt();
    // A little isolated sky/texture patch cannot reliably define a whole camera transform.
    for side in 0..2 {
        let points: Vec<_> = best
            .iter()
            .map(|m| if side == 0 { m.0 } else { m.1 })
            .collect();
        let center: Point =
            std::array::from_fn(|c| points.iter().map(|p| p[c]).sum::<f64>() / points.len() as f64);
        let spread: Point = std::array::from_fn(|c| {
            (points
                .iter()
                .map(|p| (p[c] - center[c]).powi(2))
                .sum::<f64>()
                / points.len() as f64)
                .sqrt()
        });
        let src = &sources[if side == 0 { a } else { b }];
        if spread[0] < src.width as f64 * 0.035 || spread[1] < src.height as f64 * 0.035 {
            return Ok(None);
        }
    }
    Ok(Some(Connection {
        a,
        b,
        transform: h,
        matches: best,
        rms,
    }))
}

pub(super) fn register(
    sources: &[Source],
    connections: &[Connection],
    cancelled: &dyn Fn() -> bool,
) -> Result<(Vec<Homography>, usize), String> {
    let count = sources.len();
    let anchor = (0..count)
        .max_by_key(|i| {
            connections
                .iter()
                .filter(|c| c.a == *i || c.b == *i)
                .map(|c| c.matches.len())
                .sum::<usize>()
        })
        .ok_or("Panorama has no sources")?;
    let mut transforms = vec![Homography::identity(); count];
    let mut assigned = vec![false; count];
    assigned[anchor] = true;
    for _ in 1..count {
        check_cancelled(cancelled)?;
        let Some(connection) = connections
            .iter()
            .filter(|c| assigned[c.a] != assigned[c.b])
            .max_by(|a, b| {
                (a.matches.len() as f64 / (1.0 + a.rms))
                    .total_cmp(&(b.matches.len() as f64 / (1.0 + b.rms)))
            })
        else {
            let missing: Vec<_> = sources
                .iter()
                .zip(&assigned)
                .filter(|(_, a)| !**a)
                .map(|(s, _)| s.path.display().to_string())
                .collect();
            return Err(format!(
                "Panorama sources do not share a reliable overlap: {}",
                missing.join(", ")
            ));
        };
        if assigned[connection.a] {
            transforms[connection.b] = transforms[connection.a] * connection.transform;
            assigned[connection.b] = true;
        } else {
            transforms[connection.a] = transforms[connection.b]
                * connection
                    .transform
                    .try_inverse()
                    .ok_or("Singular panorama connection")?;
            assigned[connection.a] = true;
        }
    }
    // Optimize all observed overlaps in one reference, including loop closures.
    // Parameters and residuals are normalized by the reference image dimension.
    let scale = sources[anchor].width.max(sources[anchor].height) as f64;
    let normalize = Homography::new(1.0 / scale, 0.0, 0.0, 0.0, 1.0 / scale, 0.0, 0.0, 0.0, 1.0);
    let denormalize = normalize
        .try_inverse()
        .ok_or("Invalid panorama coordinate scale")?;
    let mut normalized: Vec<_> = transforms
        .iter()
        .map(|h| {
            let h = normalize * h * denormalize;
            h / h[(2, 2)]
        })
        .collect();
    let nparams = (count - 1) * 8;
    let index = |image: usize| -> Option<usize> {
        (image != anchor).then(|| {
            if image < anchor {
                image * 8
            } else {
                (image - 1) * 8
            }
        })
    };
    let mut lambda = 1e-4;
    let mut previous = objective(&normalized, connections, scale);
    for _ in 0..30 {
        check_cancelled(cancelled)?;
        let mut normal = DMatrix::<f64>::zeros(nparams, nparams);
        let mut rhs = DVector::<f64>::zeros(nparams);
        for connection in connections {
            for &(a, b) in connection
                .matches
                .iter()
                .step_by((connection.matches.len() / 250).max(1))
            {
                let a = [a[0] / scale, a[1] / scale];
                let b = [b[0] / scale, b[1] / scale];
                let Some(pa) = project(&normalized[connection.a], a) else {
                    continue;
                };
                let Some(pb) = project(&normalized[connection.b], b) else {
                    continue;
                };
                let error = [pa[0] - pb[0], pa[1] - pb[1]];
                let magnitude = error[0].hypot(error[1]);
                let weight = (6.0 / scale / magnitude.max(1e-12)).min(1.0);
                for (axis, &residual) in error.iter().enumerate() {
                    let mut jacobian = Vec::with_capacity(16);
                    if let Some(start) = index(connection.a) {
                        for (p, j) in derivatives(&normalized[connection.a], a, axis)
                            .into_iter()
                            .enumerate()
                        {
                            jacobian.push((start + p, j));
                        }
                    }
                    if let Some(start) = index(connection.b) {
                        for (p, j) in derivatives(&normalized[connection.b], b, axis)
                            .into_iter()
                            .enumerate()
                        {
                            jacobian.push((start + p, -j));
                        }
                    }
                    for &(row, jr) in &jacobian {
                        rhs[row] -= jr * residual * weight;
                        for &(col, jc) in &jacobian {
                            normal[(row, col)] += jr * jc * weight;
                        }
                    }
                }
            }
        }
        for p in 0..nparams {
            normal[(p, p)] += lambda * (normal[(p, p)] + 1e-6);
        }
        let Some(delta) = normal.lu().solve(&rhs) else {
            break;
        };
        let mut proposal = normalized.clone();
        for (i, h) in proposal.iter_mut().enumerate() {
            if let Some(start) = index(i) {
                for p in 0..8 {
                    h[(p / 3, p % 3)] += delta[start + p];
                }
            }
        }
        let next = objective(&proposal, connections, scale);
        if next.is_finite() && next < previous {
            normalized = proposal;
            previous = next;
            lambda = (lambda / 3.0).max(1e-8);
            if delta.norm() < 1e-8 {
                break;
            }
        } else {
            lambda *= 10.0;
            if lambda > 1e8 {
                break;
            }
        }
    }
    for (out, h) in transforms.iter_mut().zip(normalized) {
        *out = denormalize * h * normalize;
        *out /= out[(2, 2)];
        if out.try_inverse().is_none() {
            return Err("Panorama global registration became singular".into());
        }
    }
    Ok((transforms, anchor))
}

fn derivatives(h: &Homography, p: Point, axis: usize) -> [f64; 8] {
    let d = h[(2, 0)] * p[0] + h[(2, 1)] * p[1] + 1.0;
    let value = (h[(axis, 0)] * p[0] + h[(axis, 1)] * p[1] + h[(axis, 2)]) / d;
    let mut j = [0.0; 8];
    j[axis * 3] = p[0] / d;
    j[axis * 3 + 1] = p[1] / d;
    j[axis * 3 + 2] = 1.0 / d;
    j[6] = -value * p[0] / d;
    j[7] = -value * p[1] / d;
    j
}

fn objective(h: &[Homography], connections: &[Connection], scale: f64) -> f64 {
    let mut loss = 0.0;
    let threshold = 6.0 / scale;
    for c in connections {
        for &(a, b) in c.matches.iter().step_by((c.matches.len() / 250).max(1)) {
            let Some(pa) = project(&h[c.a], [a[0] / scale, a[1] / scale]) else {
                return f64::INFINITY;
            };
            let Some(pb) = project(&h[c.b], [b[0] / scale, b[1] / scale]) else {
                return f64::INFINITY;
            };
            let e = (pa[0] - pb[0]).hypot(pa[1] - pb[1]);
            loss += if e < threshold {
                e * e
            } else {
                2.0 * threshold * e - threshold * threshold
            };
        }
    }
    loss
}

/// A cylinder needs a common physical vertical and a central viewing direction.
/// Applying it around a tilted source's pixel axes bends/compresses the panorama.
/// Recover SO(3) components only to choose that virtual view; the fitted projective
/// transforms still carry the actual feature geometry and are not replaced by them.
pub(super) fn level_and_center(
    sources: &[Source],
    transforms: &mut [Homography],
    focal: f64,
    center: Point,
) -> Result<(), String> {
    let reference_k = Homography::new(focal, 0.0, center[0], 0.0, focal, center[1], 0.0, 0.0, 1.0);
    let inverse_k = reference_k
        .try_inverse()
        .ok_or("Invalid panorama camera calibration")?;
    let mut rotations = Vec::with_capacity(sources.len());
    for (source, h) in sources.iter().zip(transforms.iter()) {
        let source_focal = source.metadata.focal_pixels.unwrap_or(focal);
        let source_k = Homography::new(
            source_focal,
            0.0,
            (source.width as f64 - 1.0) * 0.5,
            0.0,
            source_focal,
            (source.height as f64 - 1.0) * 0.5,
            0.0,
            0.0,
            1.0,
        );
        let camera = inverse_k * h * source_k;
        let svd = camera.svd(true, true);
        let mut u = svd.u.ok_or("Cannot decompose panorama camera")?;
        let vt = svd.v_t.ok_or("Cannot decompose panorama camera")?;
        if (u * vt).determinant() < 0.0 {
            for row in 0..3 {
                u[(row, 2)] *= -1.0;
            }
        }
        rotations.push(u * vt);
    }
    // OpenPano Camera::straighten fits the common vertical perpendicular to all
    // camera horizontal axes. Unlike relative rotation axes, this remains valid
    // when captures change pitch between rows. Our cameras map source to reference,
    // so their horizontal axes are columns (OpenPano uses the inverse's rows).
    let mut moment = Homography::zeros();
    let mut average_up = Vector3::zeros();
    let mut average_right = Vector3::zeros();
    for rotation in &rotations {
        let horizontal = rotation.column(0).into_owned();
        moment += horizontal * horizontal.transpose();
        average_right += horizontal;
        average_up += rotation.column(1).into_owned();
    }
    let eigen = moment.symmetric_eigen();
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| eigen.eigenvalues[a].total_cmp(&eigen.eigenvalues[b]));
    let mut vertical = if eigen.eigenvalues[order[1]] - eigen.eigenvalues[order[0]]
        > 1e-6 * eigen.eigenvalues[order[2]].max(1.0)
    {
        eigen.eigenvectors.column(order[0]).into_owned()
    } else {
        // Pure vertical captures do not identify a unique common horizontal plane.
        // Retain their mean up rather than choosing an arbitrary null-space axis.
        average_up
            .try_normalize(1e-9)
            .ok_or("Cannot determine panorama up direction")?
    };
    if vertical.dot(&average_up) < 0.0 {
        vertical = -vertical;
    }
    let mut heading = Vector3::zeros();
    for rotation in &rotations {
        heading += rotation.column(2).into_owned();
    }
    heading -= vertical * heading.dot(&vertical);
    if heading.norm() < 1e-6 {
        return Err("Panorama spans an unsupported reference-camera hemisphere".into());
    }
    let forward = heading.normalize();
    let mut right = vertical.cross(&forward).normalize();
    let mut vertical = forward.cross(&right).normalize();
    if right.dot(&average_right) < 0.0 {
        right = -right;
        vertical = -vertical;
    }
    let view = Homography::new(
        right[0],
        right[1],
        right[2],
        vertical[0],
        vertical[1],
        vertical[2],
        forward[0],
        forward[1],
        forward[2],
    );
    let reorient = reference_k * view * inverse_k;
    for h in transforms {
        *h = reorient * *h;
        if h[(2, 2)].abs() < 1e-9 {
            return Err("Panorama virtual-camera transform is singular".into());
        }
        *h /= h[(2, 2)];
    }
    Ok(())
}
