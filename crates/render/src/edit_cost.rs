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
// Per-edit cost line: the interactive counterpart of the export `render ops`
// line (`pipeline::render_core`). One parsable line per slider gesture, always
// on, so per-lever time is read from `client.log`.
//
// This module owns the format only: operator micros come from the `timed!`
// sink, cache tiers and id from the session. The caller emits with
// `tracing::info!` (on Windows the GUI subsystem has no stderr).

use redlnx_common::DevelopSettings;

/// Operators named individually; the rest folds into `rest_us`. Past the fifth
/// the entries are noise against the top of the chain.
const TOP_OPS: usize = 5;

/// The GPU chains' transport split (`ChainTimings::fold_into`), under the export
/// line's names. It decomposes the operator rows: trailing fields, never part of
/// `total_us` / `top` / `rest_us`.
pub const TRANSPORT_ROWS: [&str; 4] = [
    "gpu_upload",
    "gpu_ops",
    "gpu_readback_wait",
    "gpu_readback_copy",
];

/// The develop total both lines report: operator rows, transport split
/// excluded. Keep this the only place that sums them; a second derivation once
/// printed 2701 ms for an export measured at 1582 ms.
pub fn operator_total_us(timings: &[(&'static str, u128)]) -> u128 {
    timings
        .iter()
        .filter(|(name, _)| !TRANSPORT_ROWS.contains(name))
        .map(|(_, us)| *us)
        .sum()
}

/// Which stage produced the line: the interactive frame at a reduced tier, or
/// the deferred full-native pass, whose `dt_ms` is the visible step.
pub enum EditKind {
    Provisional,
    Interactive,
    Reference,
    Full {
        /// Who asked for the second stage.
        trigger: &'static str,
        /// Milliseconds between the interactive line with this id and this one.
        dt_ms: u64,
    },
}

/// Everything the line says that is NOT a per-operator timing.
pub struct EditCost<'a> {
    /// Monotone per-session counter. The full-res pass reuses the id of the
    /// frame it refines, so `dt_ms` is a delta between two lines.
    pub id: u64,
    pub kind: EditKind,
    /// Adjustment fields that differ from the previous edit of the session
    /// ([`AdjustmentsSnapshot::changed_since`]).
    pub changed: &'a str,
    /// Checkpoint tier that held (`tonescale-hit` / `full-hit` / `econ-hit` /
    /// `miss`).
    pub cut: &'a str,
    /// Preview-base tier that served (`hit` / `derived-hit` / `derived-new` /
    /// `rebuild`).
    pub base: &'a str,
    /// Long side the chain ran at; interactive tiers render fewer pixels.
    pub max_dim: u32,
}

/// Actor + backend envelope joined to the per-operator identity. Every named
/// subcost is nested in `backend_total_us`: summing the fields gives a false
/// total.
pub struct EditEnvelope<'a> {
    pub generation: u64,
    pub outcome: &'a str,
    pub coalesced_before_start: u64,
    pub submit_to_start_us: u128,
    pub manual_lock_wait_us: u128,
    pub manual_lock_held_us: u128,
    pub base_clone_us: u128,
    pub derived_clone_us: u128,
    pub checkpoint_clone_us: u128,
    pub base_prepare_us: u128,
    pub develop_chain_us: u128,
    pub look_classify_us: u128,
    pub display_cm_us: u128,
    pub jpeg_encode_us: u128,
    pub backend_total_us: u128,
    pub emit_dispatch_us: u128,
    pub end_to_end_us: u128,
}

/// The four [`TRANSPORT_ROWS`] as trailing ` name=us` fields, empty when the
/// frame took no chain run.
fn transport_fields(timings: &[(&'static str, u128)]) -> String {
    let split: Vec<u128> = TRANSPORT_ROWS
        .iter()
        .map(|row| {
            timings
                .iter()
                .find(|(name, _)| name == row)
                .map_or(0, |(_, us)| *us)
        })
        .collect();
    if split.iter().all(|us| *us == 0) {
        return String::new();
    }
    TRANSPORT_ROWS
        .iter()
        .zip(split)
        .map(|(row, us)| format!(" {row}={us}"))
        .collect()
}

/// Render the one-line record. `timings` is read, never reordered in place:
/// the caller's sink stays in chain order for any other consumer.
pub fn format_line(
    cost: &EditCost,
    timings: &[(&'static str, u128)],
    envelope: &EditEnvelope<'_>,
) -> String {
    let mut sorted: Vec<(&'static str, u128)> = timings
        .iter()
        .copied()
        .filter(|(name, _)| !TRANSPORT_ROWS.contains(name))
        .collect();
    sorted.sort_by_key(|t| std::cmp::Reverse(t.1));
    let total_us: u128 = operator_total_us(&sorted);
    let top: Vec<String> = sorted
        .iter()
        .take(TOP_OPS)
        .map(|(name, us)| format!("{name}:{us}"))
        .collect();
    let top_us: u128 = sorted.iter().take(TOP_OPS).map(|(_, us)| *us).sum();
    let rest_us = total_us - top_us;
    let kind = match cost.kind {
        EditKind::Provisional => "kind=provisional".to_string(),
        EditKind::Interactive => "kind=interactive".to_string(),
        EditKind::Reference => "kind=reference".to_string(),
        EditKind::Full { trigger, dt_ms } => {
            format!("kind=full trigger={trigger} dt_ms={dt_ms}")
        }
    };
    debug_assert!(
        [
            envelope.submit_to_start_us,
            envelope.manual_lock_wait_us,
            envelope.manual_lock_held_us,
            envelope.base_clone_us,
            envelope.derived_clone_us,
            envelope.checkpoint_clone_us,
            envelope.base_prepare_us,
            envelope.develop_chain_us,
            envelope.look_classify_us,
            envelope.display_cm_us,
            envelope.jpeg_encode_us,
            envelope.backend_total_us,
            envelope.emit_dispatch_us,
        ]
        .into_iter()
        .all(|value| envelope.end_to_end_us >= value),
        "end-to-end envelope cannot be shorter than a nested subcost"
    );
    format!(
        "edit-cost generation={generation} id={id} changed={changed} cut={cut} \
         total_us={total_us} top=[{top}] rest_us={rest_us} {kind} base={base} \
         max_dim={max_dim} outcome={outcome} \
         coalesced_before_start={coalesced_before_start} \
         submit_to_start_us={submit_to_start_us} manual_lock_wait_us={manual_lock_wait_us} \
         manual_lock_held_us={manual_lock_held_us} base_clone_us={base_clone_us} \
         derived_clone_us={derived_clone_us} checkpoint_clone_us={checkpoint_clone_us} \
         base_prepare_us={base_prepare_us} develop_chain_us={develop_chain_us} \
         look_classify_us={look_classify_us} display_cm_us={display_cm_us} \
         jpeg_encode_us={jpeg_encode_us} backend_total_us={backend_total_us} \
         emit_dispatch_us={emit_dispatch_us} end_to_end_us={end_to_end_us} \
         subcost_semantics=nested_in_backend{transport}",
        generation = envelope.generation,
        id = cost.id,
        changed = cost.changed,
        cut = cost.cut,
        top = top.join(","),
        base = cost.base,
        max_dim = cost.max_dim,
        outcome = envelope.outcome,
        coalesced_before_start = envelope.coalesced_before_start,
        submit_to_start_us = envelope.submit_to_start_us,
        manual_lock_wait_us = envelope.manual_lock_wait_us,
        manual_lock_held_us = envelope.manual_lock_held_us,
        base_clone_us = envelope.base_clone_us,
        derived_clone_us = envelope.derived_clone_us,
        checkpoint_clone_us = envelope.checkpoint_clone_us,
        base_prepare_us = envelope.base_prepare_us,
        develop_chain_us = envelope.develop_chain_us,
        look_classify_us = envelope.look_classify_us,
        display_cm_us = envelope.display_cm_us,
        jpeg_encode_us = envelope.jpeg_encode_us,
        backend_total_us = envelope.backend_total_us,
        emit_dispatch_us = envelope.emit_dispatch_us,
        end_to_end_us = envelope.end_to_end_us,
        transport = transport_fields(timings),
    )
}

/// The `changed=` value for the first edit of a session, which has nothing to
/// diff against.
const CHANGED_ALL: &str = "all";
/// The `changed=` value for a re-render of an unchanged adjustment set (a tier
/// change, a republish after a raster bind, the full-res refine).
const CHANGED_NONE: &str = "none";

/// A serialized adjustment set, kept by the session so the next edit can name
/// the moved fields. Serde diffs the 100+ fields so new fields are never
/// missed. Granularity is the top-level field: a lever reports its name, a panel
/// struct (`lens_corrections`, `noise_reduction`, …) the panel.
pub struct AdjustmentsSnapshot(serde_json::Map<String, serde_json::Value>);

impl AdjustmentsSnapshot {
    pub fn of(adj: &DevelopSettings) -> Self {
        match serde_json::to_value(adj) {
            Ok(serde_json::Value::Object(map)) => Self(map),
            // `DevelopSettings` is a plain struct, so this is unreachable; an
            // empty map degrades the line to `changed=all`.
            _ => Self(serde_json::Map::new()),
        }
    }

    /// Comma-separated names of the fields that differ from `prev`, or
    /// `all` / `none`. `serde_json` keeps them alphabetical, so the same moved
    /// set always prints the same string.
    pub fn changed_since(&self, prev: Option<&Self>) -> String {
        let Some(prev) = prev else {
            return CHANGED_ALL.to_string();
        };
        let changed: Vec<&str> = self
            .0
            .iter()
            .filter(|(key, value)| prev.0.get(*key) != Some(*value))
            .map(|(key, _)| key.as_str())
            .collect();
        if changed.is_empty() {
            return CHANGED_NONE.to_string();
        }
        changed.join(",")
    }
}
