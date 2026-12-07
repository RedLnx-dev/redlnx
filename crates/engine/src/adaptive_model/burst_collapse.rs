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

//! Burst collapse for the mining weights: a burst edited the
//! same way is one opinion about the look, not N. Each member's composite
//! training weight is multiplied by `1 / burst_size`, so a burst sums to one
//! sample.
//!
//! Grouping is [`crate::burst::group_bursts_by_timestamp`]: frames group when
//! they share a scope key and each sits within `max_gap_secs` of the previous
//! one. Samples without a capture time or scope key never group; samples with
//! weight <= 0 neither group nor count toward a burst's size, so an edited
//! frame is not discounted for its untouched burst-mates.

use std::path::PathBuf;

use crate::burst::{BurstFrame, group_bursts_by_timestamp};

/// Max capture-time gap between consecutive frames of one mining burst.
/// Same as the culling/import burst gap (`cull_bursts`): continuous shooting,
/// not a revisited scene.
pub const MINING_BURST_MAX_GAP_SECS: f64 = 2.0;

/// Result of [`burst_collapse_factors`]: per-sample multipliers plus counters
/// for the mining log.
#[derive(Debug, Clone, PartialEq)]
pub struct BurstCollapse {
    /// Multiplier per input sample, index-aligned: `1 / burst_size` for burst
    /// members, `1.0` for standalone samples.
    pub factors: Vec<f32>,
    /// Number of distinct bursts detected.
    pub bursts: u32,
    /// Total samples that belong to a burst (members, including the first).
    pub burst_members: u32,
}

/// Compute burst-collapse weight factors for a batch of mining samples.
///
/// `capture_times[i]` is the photo's EXIF capture time (unix seconds),
/// `scope_keys[i]` the provenance scope (folder/collection/event key) and
/// `weights[i]` the sample's composite weight before collapse. Inputs are
/// index-aligned; the factors multiply into the weights. Deterministic.
pub fn burst_collapse_factors(
    capture_times: &[Option<i64>],
    scope_keys: &[Option<String>],
    weights: &[f32],
    max_gap_secs: f64,
) -> BurstCollapse {
    assert_eq!(capture_times.len(), scope_keys.len());
    assert_eq!(capture_times.len(), weights.len());

    // The grouper scopes runs by parent directory and scope keys may contain
    // path separators, so each key maps to a numeric id in synthetic
    // `<scope_id>/<index>` paths: same parent ⇔ same scope key.
    let mut scope_ids: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let frames: Vec<BurstFrame> = (0..capture_times.len())
        .map(|idx| {
            let scope = scope_keys[idx].as_deref().map(|key| {
                let next_id = scope_ids.len();
                *scope_ids.entry(key).or_insert(next_id)
            });
            let groupable = weights[idx] > 0.0 && scope.is_some();
            BurstFrame {
                path: PathBuf::from(scope.unwrap_or(usize::MAX).to_string()).join(idx.to_string()),
                timestamp: if groupable {
                    capture_times[idx].map(|ts| ts as f64)
                } else {
                    // Untimed frames never group; the same mechanism excludes
                    // zero-weight and unscoped samples from bursts.
                    None
                },
            }
        })
        .collect();

    let mut factors = vec![1.0f32; frames.len()];
    let groups = group_bursts_by_timestamp(&frames, max_gap_secs);
    let mut burst_members = 0u32;
    for group in &groups {
        let size = group.members.len() as f32;
        for &member in &group.members {
            factors[member] = 1.0 / size;
            burst_members += 1;
        }
    }

    BurstCollapse {
        factors,
        bursts: groups.len() as u32,
        burst_members,
    }
}
