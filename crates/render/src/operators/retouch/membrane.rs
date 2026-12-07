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
// The heal's membrane: Δh = 0 where the spot covers (mask > 0), h given where
// it does not, solved by cascadic multigrid. Each coarser level halves the
// patch, a coarse cell taking the mean of its known children and unknown only
// when none is known; the coarsest is swept until it settles; every finer
// level starts from the coarser solution, prolonged bilinearly onto its
// unknown pixels, and red/black SOR sweeps remove what the coarse grid could
// not resolve. A harmonic membrane is smooth, so the coarse start is already
// close and few sweeps per level converge at any spot size (P. Pérez et al.,
// Poisson Image Editing, 2003; F. Bornemann, P. Deuflhard, The cascadic
// multigrid method, 1996). The GPU heal runs the same levels and sweeps.

/// A level halves while the coarser one keeps at least this many pixels a side.
pub(crate) const MIN_LEVEL_SIDE: u32 = 8;
/// Sweeps and relaxation on every level but the coarsest.
pub(crate) const FINE_SWEEPS: u32 = 30;
pub(crate) const FINE_OMEGA: f32 = 1.7;
/// Relaxation on the coarsest level, swept [`coarse_sweeps`] times.
pub(crate) const COARSE_OMEGA: f32 = 1.85;

/// Sweeps that settle the coarsest level, from its longer side.
pub(crate) fn coarse_sweeps(width: u32, height: u32) -> u32 {
    (4 * width.max(height)).clamp(32, 256)
}

/// Level sizes, finest first.
pub(crate) fn levels(width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut sizes = vec![(width, height)];
    while let Some(&(w, h)) = sizes.last() {
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        if cw.min(ch) < MIN_LEVEL_SIDE {
            break;
        }
        sizes.push((cw, ch));
    }
    sizes
}

/// Solves `field` in place where `mask > 0`; the rest is the boundary.
pub(crate) fn solve(field: &mut [[f32; 3]], mask: &[f32], width: u32, height: u32) {
    let sizes = levels(width, height);
    let mut coarse: Vec<(Vec<[f32; 3]>, Vec<bool>)> = Vec::with_capacity(sizes.len() - 1);
    let fine_unknown: Vec<bool> = mask.iter().map(|&m| m > 0.0).collect();
    for level in 1..sizes.len() {
        let restricted = match coarse.last() {
            Some((f, u)) => restrict(f, u, sizes[level - 1], sizes[level]),
            None => restrict(field, &fine_unknown, sizes[0], sizes[1]),
        };
        coarse.push(restricted);
    }
    let last = sizes.len() - 1;
    let (lw, lh) = sizes[last];
    match coarse.last_mut() {
        Some((f, u)) => sweep(f, u, sizes[last], COARSE_OMEGA, coarse_sweeps(lw, lh)),
        None => sweep(
            field,
            &fine_unknown,
            sizes[0],
            COARSE_OMEGA,
            coarse_sweeps(lw, lh),
        ),
    }
    for level in (0..last).rev() {
        if level == 0 {
            prolong(&coarse[0].0, sizes[1], field, &fine_unknown, sizes[0]);
            sweep(field, &fine_unknown, sizes[0], FINE_OMEGA, FINE_SWEEPS);
        } else {
            let (finer, coarser) = coarse.split_at_mut(level);
            let (fine_field, fine_unknown) = &mut finer[level - 1];
            prolong(
                &coarser[0].0,
                sizes[level + 1],
                fine_field,
                fine_unknown,
                sizes[level],
            );
            sweep(
                fine_field,
                fine_unknown,
                sizes[level],
                FINE_OMEGA,
                FINE_SWEEPS,
            );
        }
    }
}

fn restrict(
    field: &[[f32; 3]],
    unknown: &[bool],
    (w, h): (u32, u32),
    (cw, ch): (u32, u32),
) -> (Vec<[f32; 3]>, Vec<bool>) {
    let mut out = vec![[0.0; 3]; (cw * ch) as usize];
    let mut out_unknown = vec![true; (cw * ch) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut sum, mut known) = ([0.0_f32; 3], 0.0_f32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (cx * 2 + dx, cy * 2 + dy);
                let i = (y * w + x) as usize;
                if x < w && y < h && !unknown[i] {
                    for c in 0..3 {
                        sum[c] += field[i][c];
                    }
                    known += 1.0;
                }
            }
            if known > 0.0 {
                let i = (cy * cw + cx) as usize;
                out[i] = sum.map(|v| v / known);
                out_unknown[i] = false;
            }
        }
    }
    (out, out_unknown)
}

/// The coarse solution, sampled bilinearly, as the start of the unknown pixels.
fn prolong(
    coarse: &[[f32; 3]],
    (cw, ch): (u32, u32),
    field: &mut [[f32; 3]],
    unknown: &[bool],
    (w, h): (u32, u32),
) {
    let at = |x: u32, y: u32| coarse[(y * cw + x) as usize];
    for y in 0..h {
        let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (ch - 1) as f32);
        let (y0, ty) = (fy.floor() as u32, fy.fract());
        let y1 = (y0 + 1).min(ch - 1);
        for x in 0..w {
            let i = (y * w + x) as usize;
            if !unknown[i] {
                continue;
            }
            let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (cw - 1) as f32);
            let (x0, tx) = (fx.floor() as u32, fx.fract());
            let x1 = (x0 + 1).min(cw - 1);
            let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
            for k in 0..3 {
                let top = a[k] + (b[k] - a[k]) * tx;
                let bottom = c[k] + (d[k] - c[k]) * tx;
                field[i][k] = top + (bottom - top) * ty;
            }
        }
    }
}

/// Red/black SOR over the unknown pixels; a neighbour off the patch is left
/// out (a free edge), as on the GPU.
fn sweep(field: &mut [[f32; 3]], unknown: &[bool], (w, h): (u32, u32), omega: f32, sweeps: u32) {
    for _ in 0..sweeps {
        for parity in 0..2 {
            for y in 0..h {
                for x in (0..w).filter(|x| (x + y) & 1 == parity) {
                    let i = (y * w + x) as usize;
                    if !unknown[i] {
                        continue;
                    }
                    let (mut sum, mut degree) = ([0.0_f32; 3], 0.0_f32);
                    for (ok, j) in [
                        (x > 0, i.wrapping_sub(1)),
                        (x + 1 < w, i + 1),
                        (y > 0, i.wrapping_sub(w as usize)),
                        (y + 1 < h, i + w as usize),
                    ] {
                        if ok {
                            for c in 0..3 {
                                sum[c] += field[j][c];
                            }
                            degree += 1.0;
                        }
                    }
                    if degree == 0.0 {
                        continue;
                    }
                    for c in 0..3 {
                        field[i][c] += omega * (sum[c] / degree - field[i][c]);
                    }
                }
            }
        }
    }
}
