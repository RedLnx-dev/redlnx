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

//! Gated majority for the payloads a style bakes. A payload is applied only when
//! it clears the abstention gate ([`DecisionThresholds`]): enough support and a
//! dominant share. Absence is a counted outcome, so a payload carried by a
//! minority of the corpus cannot win by being the only one present. The
//! discrete choices clear the same gate, in `adaptive_model::gated_style`.

use std::collections::HashMap;

use redlnx_common::{CategoricalDecision, DecisionThresholds};
use serde::Serialize;

/// Gated majority over `values` with `samples` as the denominator: the
/// `samples - keyed` records that carried nothing tally as the absent outcome.
/// `None` = abstain, and the caller leaves its field at the catalog default.
pub(super) fn gated_dominant_by<T: Clone>(
    values: &[T],
    samples: usize,
    key: impl Fn(&T) -> Option<String>,
) -> Option<T> {
    let mut tally: HashMap<String, (usize, &T)> = HashMap::new();
    let mut keyed = 0usize;
    for value in values {
        let Some(key) = key(value) else {
            continue;
        };
        tally.entry(key).or_insert((0, value)).0 += 1;
        keyed += 1;
    }

    // `Option<String>` outcome = the film-sim axis shape: `None` is the absent
    // outcome and a decided absence flattens onto the same abstention.
    let mut global: Vec<(Option<String>, usize)> = tally
        .iter()
        .map(|(key, (count, _))| (Some(key.clone()), *count))
        .collect();
    let absent = samples.saturating_sub(keyed);
    if absent > 0 {
        global.push((None, absent));
    }

    let decided = CategoricalDecision {
        global,
        ..Default::default()
    }
    .decide(None, &DecisionThresholds::default())
    .flatten()?;
    tally.get(&decided).map(|(_, value)| (*value).clone())
}

/// Identity is the serialized form, so two payloads count as the same habit only
/// when every field matches.
pub(super) fn gated_dominant_by_json<T: Clone + Serialize>(
    values: &[T],
    samples: usize,
) -> Option<T> {
    gated_dominant_by(values, samples, |value| serde_json::to_string(value).ok())
}

/// Blank text is absence, not an outcome.
pub(super) fn gated_dominant_string(values: &[String], samples: usize) -> Option<String> {
    gated_dominant_by(values, samples, |value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
    .map(|value| value.trim().to_string())
}
