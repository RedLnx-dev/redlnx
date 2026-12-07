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

/// Independent natural cubic spline with the DNG SDK boundary conditions; no SDK code.
pub struct NaturalSpline {
    points: Vec<[f32; 2]>,
    second: Vec<f64>,
}

impl NaturalSpline {
    /// The spline through `points`, `[input, output]` pairs ascending by input.
    pub fn new(points: Vec<[f32; 2]>) -> Self {
        let n = points.len();
        let mut second = vec![0.0; n];
        let mut rhs = vec![0.0; n];
        for i in 1..n.saturating_sub(1) {
            let a = (points[i][0] - points[i - 1][0]) as f64;
            let b = (points[i + 1][0] - points[i][0]) as f64;
            let fraction = a / (a + b);
            let pivot = fraction * second[i - 1] + 2.0;
            second[i] = (fraction - 1.0) / pivot;
            let delta = (points[i + 1][1] - points[i][1]) as f64 / b
                - (points[i][1] - points[i - 1][1]) as f64 / a;
            rhs[i] = (6.0 * delta / (a + b) - fraction * rhs[i - 1]) / pivot;
        }
        for i in (0..n.saturating_sub(1)).rev() {
            second[i] = second[i] * second[i + 1] + rhs[i];
        }
        Self { points, second }
    }

    /// The curve at `x`, bounded to `0..=1`.
    pub fn sample(&self, x: f64) -> f32 {
        let n = self.points.len();
        if n < 2 {
            return self.points.first().map_or(x as f32, |p| p[1]);
        }
        let i = self
            .points
            .partition_point(|p| (p[0] as f64) < x)
            .saturating_sub(1)
            .min(n - 2);
        let h = (self.points[i + 1][0] - self.points[i][0]) as f64;
        let a = (self.points[i + 1][0] as f64 - x) / h;
        let b = 1.0 - a;
        (a * self.points[i][1] as f64
            + b * self.points[i + 1][1] as f64
            + ((a * a * a - a) * self.second[i] + (b * b * b - b) * self.second[i + 1]) * h * h
                / 6.0)
            .clamp(0.0, 1.0) as f32
    }

    /// The curve at `x`, held flat outside its first and last point.
    pub fn sample_flat(&self, x: f32) -> f32 {
        match (self.points.first(), self.points.last()) {
            (Some(first), Some(last)) => self.sample(x.clamp(first[0], last[0]) as f64),
            _ => x,
        }
    }
}
