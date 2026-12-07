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
// Distribution descriptors for image parity gates with sparse numerical tails.
// The helper rejects incomparable or non-finite inputs before sorting deltas.
// It reports full-frame density and the largest samples without adapter policy.
// Included at the test-target root for reuse by domain-specific gate modules.

/// The `1e-5` cut names the ordinary floating-point class used by the CFA gates.
/// It is below one 16-bit code step, but a smaller pre-tone/OETF delta can still
/// cross a quantization boundary; the cut classifies numerics, not output codes.
const FLOAT_CLASS: f32 = 1e-5;

const OUTLIERS_KEPT: usize = 12;

#[derive(Clone, Copy)]
struct Sample {
    x: usize,
    y: usize,
    channel: usize,
    left: f32,
    right: f32,
    delta: f32,
}

#[derive(Clone, Copy)]
struct DistributionStats {
    p99: f32,
    p999: f32,
    max: f32,
    over_threshold: usize,
    ppm: f64,
}

struct DistributionBound {
    p99: f32,
    p999: f32,
    ppm: f64,
    max: f32,
}

struct Population {
    label: &'static str,
    sorted: Vec<f32>,
    argmax: Option<Sample>,
    outliers: Vec<Sample>,
    frame_samples: usize,
    threshold: f32,
}

impl Population {
    /// Empty classified subsets are valid when no sample reaches their class.
    fn quantile(&self, q: f64) -> f32 {
        let n = self.sorted.len();
        if n == 0 {
            return 0.0;
        }
        self.sorted[(((n as f64) * q) as usize).min(n - 1)]
    }

    fn max(&self) -> f32 {
        self.sorted.last().copied().unwrap_or(0.0)
    }

    fn over(&self, threshold: f32) -> usize {
        self.sorted.len() - self.sorted.partition_point(|&delta| delta <= threshold)
    }

    fn ppm(&self, threshold: f32) -> f64 {
        self.over(threshold) as f64 * 1.0e6 / self.frame_samples as f64
    }

    fn stats(&self) -> DistributionStats {
        DistributionStats {
            p99: self.quantile(0.99),
            p999: self.quantile(0.999),
            max: self.max(),
            over_threshold: self.over(self.threshold),
            ppm: self.ppm(self.threshold),
        }
    }

    fn report(
        &self,
        family: &str,
        left_name: &str,
        right_name: &str,
        tag: impl Fn(usize, usize) -> &'static str,
    ) {
        let stats = self.stats();
        let Some(argmax) = self.argmax else {
            println!(
                "[gpu-parity] {family} {}: n=0 p99=0.000e0 p99.9=0.000e0 max=0.000e0 \
                 over({:.0e})=0 (0.00 ppm of frame)",
                self.label, self.threshold
            );
            return;
        };
        println!(
            "[gpu-parity] {family} {}: n={} p99={:.3e} p99.9={:.3e} max={:.3e} \
             over({:.0e})={} ({:.2} ppm of frame) :: argmax ({},{}) ch{} [{}] \
             {left_name}={:.6} {right_name}={:.6} d={:.3e}",
            self.label,
            self.sorted.len(),
            stats.p99,
            stats.p999,
            stats.max,
            self.threshold,
            stats.over_threshold,
            stats.ppm,
            argmax.x,
            argmax.y,
            argmax.channel,
            tag(argmax.x, argmax.y),
            argmax.left,
            argmax.right,
            argmax.delta
        );
    }
}

fn assert_distribution(family: &str, population: &Population, bound: &DistributionBound) {
    let stats = population.stats();
    let label = population.label;
    assert!(
        stats.p99 <= bound.p99,
        "{family} {label}: p99={:.3e} exceeds {:.1e}",
        stats.p99,
        bound.p99
    );
    assert!(
        stats.p999 <= bound.p999,
        "{family} {label}: p99.9={:.3e} exceeds {:.1e}",
        stats.p999,
        bound.p999
    );
    assert!(
        stats.ppm <= bound.ppm,
        "{family} {label}: {} samples above {:.1e} = {:.2} ppm exceeds {:.2} ppm",
        stats.over_threshold,
        population.threshold,
        stats.ppm,
        bound.ppm
    );
    assert!(
        stats.max <= bound.max,
        "{family} {label}: max={:.3e} exceeds the safety ceiling {:.1e}",
        stats.max,
        bound.max
    );
}

fn distribution(
    left: &LinearImage,
    right: &LinearImage,
    label: &'static str,
    threshold: f32,
) -> Population {
    split(left, right, &[label], threshold, |_, _, _| 0)
        .pop()
        .expect("one distribution")
}

/// Classifies every RGB delta while retaining the twelve largest threshold violations.
fn split(
    left: &LinearImage,
    right: &LinearImage,
    labels: &[&'static str],
    threshold: f32,
    classify: impl Fn(usize, usize, f32) -> usize,
) -> Vec<Population> {
    assert_eq!(
        (left.width, left.height),
        (right.width, right.height),
        "dims must match"
    );
    assert!(!labels.is_empty(), "at least one population is required");
    assert!(
        threshold.is_finite() && threshold >= 0.0,
        "distribution threshold must be finite and non-negative: {threshold}"
    );

    let (width, height) = (left.width as usize, left.height as usize);
    assert!(width > 0 && height > 0, "image dimensions must be non-zero");
    let pixels = width.checked_mul(height).expect("image dimensions overflow");
    assert_eq!(left.pixels.len(), pixels, "left buffer length must match dimensions");
    assert_eq!(
        right.pixels.len(),
        pixels,
        "right buffer length must match dimensions"
    );

    let mut buckets: Vec<Vec<f32>> = labels.iter().map(|_| Vec::new()).collect();
    let mut outliers: Vec<Vec<Sample>> = labels.iter().map(|_| Vec::new()).collect();
    let mut argmax: Vec<Option<Sample>> = labels.iter().map(|_| None).collect();
    for y in 0..height {
        for x in 0..width {
            let (left_pixel, right_pixel) =
                (left.pixels[y * width + x], right.pixels[y * width + x]);
            for channel in 0..3 {
                let left_value = left_pixel[channel];
                let right_value = right_pixel[channel];
                assert!(
                    left_value.is_finite() && right_value.is_finite(),
                    "non-finite parity input at ({x},{y}) ch{channel}: left={left_value} right={right_value}"
                );
                let delta = (left_value - right_value).abs();
                assert!(
                    delta.is_finite(),
                    "non-finite parity delta at ({x},{y}) ch{channel}: left={left_value} right={right_value}"
                );
                let bucket = classify(x, y, delta);
                assert!(
                    bucket < labels.len(),
                    "classifier returned population {bucket} for {} labels",
                    labels.len()
                );
                buckets[bucket].push(delta);
                let sample = Sample {
                    x,
                    y,
                    channel,
                    left: left_value,
                    right: right_value,
                    delta,
                };
                if delta > threshold {
                    outliers[bucket].push(sample);
                }
                if argmax[bucket]
                    .map(|current| delta > current.delta)
                    .unwrap_or(true)
                {
                    argmax[bucket] = Some(sample);
                }
            }
        }
    }

    let frame_samples = pixels.checked_mul(3).expect("sample count overflow");
    labels
        .iter()
        .zip(buckets)
        .zip(argmax)
        .zip(outliers)
        .map(|(((&label, mut sorted), argmax), mut outliers)| {
            sorted.sort_by(f32::total_cmp);
            outliers.sort_by(|left, right| right.delta.total_cmp(&left.delta));
            outliers.truncate(OUTLIERS_KEPT);
            Population {
                label,
                sorted,
                argmax,
                outliers,
                frame_samples,
                threshold,
            }
        })
        .collect()
}

fn report_outliers(
    family: &str,
    population: &Population,
    left_name: &str,
    right_name: &str,
    tag: impl Fn(usize, usize) -> &'static str,
) {
    let over = population.stats().over_threshold;
    let kept = population.outliers.len();
    for (index, sample) in population.outliers.iter().enumerate() {
        println!(
            "[gpu-parity] {family} {} top[{}/{}] over({:.0e}) of {over}: ({},{}) ch{} \
             [{}] {left_name}={:.6} {right_name}={:.6} d={:.3e}",
            population.label,
            index + 1,
            kept,
            population.threshold,
            sample.x,
            sample.y,
            sample.channel,
            tag(sample.x, sample.y),
            sample.left,
            sample.right,
            sample.delta
        );
    }
}

fn report_decades(family: &str, population: &Population) {
    let mut line = String::new();
    let exact = population.sorted.partition_point(|&delta| delta <= 0.0);
    line.push_str(&format!("0:{exact}"));
    let mut low = 1e-9f32;
    while low < 1.0 {
        let high = low * 10.0;
        let count = population.sorted.partition_point(|&delta| delta <= high)
            - population.sorted.partition_point(|&delta| delta <= low);
        if count > 0 {
            line.push_str(&format!(" {low:.0e}:{count}"));
        }
        low = high;
    }
    println!(
        "[gpu-parity] {family} {} decades :: {line}",
        population.label
    );
}
