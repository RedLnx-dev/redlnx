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
// Cluster aggregation and the LookLayer weight. A scene cluster's look is the
// mean of its per-image signatures; the weight is the confidence in that look:
// support (sample count) times consistency (low spread across images).
//
// Signatures are aggregated per image instead of pooling pixels because their
// spread is the consistency signal: a cluster whose photos agree is a strong
// prior, one whose photos disagree is blended in gently.
//
// weight = support * consistency, both in [0,1]: support saturates at
// SUPPORT_FULL images, consistency = 1/(1 + k * dispersion) over the salient
// look stats. The constants are uncalibrated.

use super::signature::{BandStats, LookSignature, N_BANDS};

/// Images at/above this count count as fully supported.
const SUPPORT_FULL: f32 = 8.0;
/// Dispersion -> consistency falloff. Larger = harsher penalty on spread.
const CONSISTENCY_K: f32 = 6.0;
/// A single-image cluster has no measurable spread; assume middling
/// consistency (we cannot verify the look repeats).
const SINGLETON_CONSISTENCY: f32 = 0.5;

/// Aggregated look for one scene-cluster.
#[derive(Clone, Debug)]
pub struct ClusterSignature {
    pub signature: LookSignature,
    pub support: usize,
    pub consistency: f32,
    pub weight: f32,
}

/// Aggregate per-image signatures into a cluster signature + confidence weight.
/// `per_image` must be non-empty.
pub fn aggregate(per_image: &[LookSignature]) -> ClusterSignature {
    debug_assert!(!per_image.is_empty(), "aggregate of an empty cluster");
    let signature = mean_signature(per_image);
    let support = per_image.len();
    let consistency = consistency(per_image, &signature);
    let support_factor = (support as f32 / SUPPORT_FULL).min(1.0);
    let weight = (support_factor * consistency).clamp(0.0, 1.0);
    ClusterSignature {
        signature,
        support,
        consistency,
        weight,
    }
}

/// Accessor for one scalar field of a [`LookSignature`] (for per-field reduce).
type StatFn = fn(&LookSignature) -> f32;

/// Per-field mean of the signatures.
fn mean_signature(sigs: &[LookSignature]) -> LookSignature {
    let n = sigs.len() as f32;
    let mut bands = [BandStats::default(); N_BANDS];
    for (i, out) in bands.iter_mut().enumerate() {
        let mut acc = BandStats::default();
        for s in sigs {
            acc.mean_a += s.bands[i].mean_a;
            acc.mean_b += s.bands[i].mean_b;
            acc.std_a += s.bands[i].std_a;
            acc.std_b += s.bands[i].std_b;
        }
        *out = BandStats {
            mean_a: acc.mean_a / n,
            mean_b: acc.mean_b / n,
            std_a: acc.std_a / n,
            std_b: acc.std_b / n,
        };
    }
    let mean = |f: StatFn| sigs.iter().map(f).sum::<f32>() / n;
    LookSignature {
        bands,
        black: mean(|s| s.black),
        mid: mean(|s| s.mid),
        white: mean(|s| s.white),
        mean_chroma: mean(|s| s.mean_chroma),
        cast_a: mean(|s| s.cast_a),
        cast_b: mean(|s| s.cast_b),
        sample_count: sigs.iter().map(|s| s.sample_count).sum(),
    }
}

/// Consistency in `[0, 1]`: tight cluster -> ~1, scattered -> ~0. Measured as
/// the std (across images) of the salient look stats, normalised by a per-stat
/// scale, then averaged and mapped through 1/(1 + k * dispersion).
fn consistency(sigs: &[LookSignature], mean: &LookSignature) -> f32 {
    if sigs.len() < 2 {
        return SINGLETON_CONSISTENCY;
    }
    // (extractor, mean value, scale) for each salient stat. Scale = the spread
    // at which a stat is "noticeably inconsistent".
    let stats: [(StatFn, f32, f32); 4] = [
        (|s| s.cast_a, mean.cast_a, 0.04),
        (|s| s.cast_b, mean.cast_b, 0.04),
        (|s| s.mean_chroma, mean.mean_chroma, 0.04),
        (|s| s.mid, mean.mid, 0.08),
    ];
    let n = sigs.len() as f32;
    let mut dispersion = 0.0;
    for (get, mu, scale) in stats {
        let var = sigs.iter().map(|s| (get(s) - mu).powi(2)).sum::<f32>() / n;
        dispersion += var.sqrt() / scale;
    }
    dispersion /= stats.len() as f32;
    1.0 / (1.0 + CONSISTENCY_K * dispersion)
}
