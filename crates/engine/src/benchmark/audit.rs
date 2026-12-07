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

//! Offline benchmark audit: minimum gates with a PASS/FAIL verdict per
//! benchmark, on the frozen manifests only; the live catalog mutates under it.
//!
//! The gates cover observed failure modes: singleton and pseudo-events, one
//! shoot dominating a verdict, correlated bursts counted as independent, the
//! same artifact on both sides of a fit, and holdouts without a usable
//! response label. The audit reports a FAIL; it never fixes the data.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::dataset::{BenchmarkStatus, DatasetManifest};

/// G1 — an event below this many items is a singleton/pseudo-event.
pub const MIN_EVENT_ITEMS: usize = 2;
/// G2 — the largest event may hold at most this share of the items.
pub const MAX_DOMINANT_EVENT_SHARE: f64 = 0.40;
/// G3 — capture-time window (seconds) within which same-event items with an
/// identical edit revision count as one correlated burst, not N opinions.
pub const BURST_WINDOW_SECONDS: i64 = 2;
/// G3 — at most this share of items may sit inside correlated bursts.
pub const MAX_CORRELATED_BURST_SHARE: f64 = 0.30;
/// G5 — minimum share of response-class items (adjusted edits) among the
/// train-side roles; a fit dominated by non-response rows is not a fit.
pub const MIN_TRAIN_RESPONSE_SHARE: f64 = 0.50;

/// One gate's outcome, with the real numbers in `detail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateResult {
    pub gate: String,
    pub pass: bool,
    pub detail: String,
}

impl GateResult {
    fn new(gate: &str, pass: bool, detail: String) -> Self {
        Self {
            gate: gate.to_string(),
            pass,
            detail,
        }
    }
}

/// The audit verdict for one benchmark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchmarkAuditReport {
    pub benchmark_id: String,
    pub manifest_hash: String,
    pub item_count: usize,
    pub event_count: usize,
    pub gates: Vec<GateResult>,
    pub pass: bool,
}

/// Provenance classes that carry a usable per-photo response label.
fn is_response_class(class: &str) -> bool {
    class == "adjusted" || class == "adjusted_delta_from_preset"
}

/// Audit one frozen manifest against the minimum gates.
pub fn audit_manifest(manifest: &DatasetManifest) -> BenchmarkAuditReport {
    let manifest_hash = manifest.manifest_hash();
    if let BenchmarkStatus::NonReconstructible { cause } = &manifest.status {
        let gate = GateResult::new(
            "reconstructible",
            false,
            format!("benchmark registered as lost: {cause}"),
        );
        return BenchmarkAuditReport {
            benchmark_id: manifest.benchmark_id.clone(),
            manifest_hash,
            item_count: 0,
            event_count: 0,
            gates: vec![gate],
            pass: false,
        };
    }

    let gates = vec![
        gate_singleton_events(manifest),
        gate_dominant_event(manifest),
        gate_duplicates_and_bursts(manifest),
        gate_role_leakage(manifest),
        gate_label_coverage(manifest),
    ];
    let pass = gates.iter().all(|gate| gate.pass);
    BenchmarkAuditReport {
        benchmark_id: manifest.benchmark_id.clone(),
        manifest_hash,
        item_count: manifest.items.len(),
        event_count: manifest.events.len(),
        gates,
        pass,
    }
}

fn items_per_event(manifest: &DatasetManifest) -> BTreeMap<&str, usize> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &manifest.items {
        *counts.entry(item.event_id.as_str()).or_default() += 1;
    }
    counts
}

/// G1 — singleton/pseudo-events: folder- or collection-derived grouping that
/// produced events too small to be an independent opinion.
fn gate_singleton_events(manifest: &DatasetManifest) -> GateResult {
    let counts = items_per_event(manifest);
    let singletons: Vec<String> = counts
        .iter()
        .filter(|&(_, &count)| count < MIN_EVENT_ITEMS)
        .map(|(event, &count)| format!("{event}({count})"))
        .collect();
    GateResult::new(
        "singleton_events",
        singletons.is_empty(),
        format!(
            "{}/{} events below {} items{}{}",
            singletons.len(),
            counts.len(),
            MIN_EVENT_ITEMS,
            if singletons.is_empty() { "" } else { ": " },
            singletons.join(", ")
        ),
    )
}

/// G2 — dominant-group quota: no single shoot may carry the verdict.
fn gate_dominant_event(manifest: &DatasetManifest) -> GateResult {
    let counts = items_per_event(manifest);
    let total = manifest.items.len().max(1);
    let (event, largest) = counts
        .iter()
        .max_by_key(|&(_, &count)| count)
        .map(|(event, &count)| (event.to_string(), count))
        .unwrap_or(("none".to_string(), 0));
    let share = largest as f64 / total as f64;
    GateResult::new(
        "dominant_event_share",
        share <= MAX_DOMINANT_EVENT_SHARE,
        format!(
            "largest event {event} holds {largest}/{total} items ({:.1}%, cap {:.0}%)",
            share * 100.0,
            MAX_DOMINANT_EVENT_SHARE * 100.0
        ),
    )
}

/// G3 — duplicates (same content fingerprint twice) and correlated bursts
/// (same event, identical edit revision, captures within the burst window).
fn gate_duplicates_and_bursts(manifest: &DatasetManifest) -> GateResult {
    let mut by_fingerprint: HashMap<&str, usize> = HashMap::new();
    for item in &manifest.items {
        if let Some(fingerprint) = item.content_fingerprint.as_deref() {
            *by_fingerprint.entry(fingerprint).or_default() += 1;
        }
    }
    let duplicate_items: usize = by_fingerprint
        .values()
        .filter(|&&count| count > 1)
        .copied()
        .sum();

    // Correlated bursts: per event, sort by capture time, chain neighbors
    // within the window that share the exact target revision.
    let mut per_event: BTreeMap<&str, Vec<(&i64, &str)>> = BTreeMap::new();
    for item in &manifest.items {
        if let Some(time) = item.capture_time_seconds.as_ref() {
            per_event
                .entry(item.event_id.as_str())
                .or_default()
                .push((time, item.target_revision.as_str()));
        }
    }
    let mut correlated_items = 0usize;
    for entries in per_event.values_mut() {
        entries.sort();
        let mut run = 1usize;
        for window in entries.windows(2) {
            let (prev_time, prev_rev) = window[0];
            let (time, rev) = window[1];
            if time - prev_time <= BURST_WINDOW_SECONDS && rev == prev_rev {
                run += 1;
            } else {
                if run >= 2 {
                    correlated_items += run;
                }
                run = 1;
            }
        }
        if run >= 2 {
            correlated_items += run;
        }
    }
    let total = manifest.items.len().max(1);
    let burst_share = correlated_items as f64 / total as f64;
    let pass = duplicate_items == 0 && burst_share <= MAX_CORRELATED_BURST_SHARE;
    GateResult::new(
        "duplicates_and_bursts",
        pass,
        format!(
            "{duplicate_items} duplicate-fingerprint items; {correlated_items}/{total} items in correlated bursts ({:.1}%, cap {:.0}%)",
            burst_share * 100.0,
            MAX_CORRELATED_BURST_SHARE * 100.0
        ),
    )
}

/// G4 — dual-use: the same event (or the same content) on both the fit side
/// and the holdout side of the SAME benchmark.
fn gate_role_leakage(manifest: &DatasetManifest) -> GateResult {
    let mut event_sides: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for item in &manifest.items {
        let entry = event_sides.entry(item.event_id.as_str()).or_default();
        entry.0 |= item.role.is_train_side();
        entry.1 |= item.role.is_holdout_side();
    }
    let leaking_events: Vec<&str> = event_sides
        .iter()
        .filter(|&(_, &(train, holdout))| train && holdout)
        .map(|(event, _)| *event)
        .collect();

    let mut fingerprint_roles: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for item in &manifest.items {
        if let Some(fingerprint) = item.content_fingerprint.as_deref() {
            fingerprint_roles
                .entry(fingerprint)
                .or_default()
                .insert(item.event_id.as_str());
        }
    }
    let cross_event_duplicates = fingerprint_roles
        .values()
        .filter(|events| events.len() > 1)
        .count();

    let pass = leaking_events.is_empty() && cross_event_duplicates == 0;
    GateResult::new(
        "role_leakage",
        pass,
        format!(
            "{} events on both fit and holdout side{}{}; {} fingerprints spanning multiple events",
            leaking_events.len(),
            if leaking_events.is_empty() { "" } else { ": " },
            leaking_events.join(", "),
            cross_event_duplicates
        ),
    )
}

/// G5 — label coverage: the fit side must be response-dominated and every
/// holdout must contain at least one response-class item to judge against.
fn gate_label_coverage(manifest: &DatasetManifest) -> GateResult {
    let mut train_total = 0usize;
    let mut train_response = 0usize;
    let mut holdout_total = 0usize;
    let mut holdout_response = 0usize;
    for item in &manifest.items {
        if item.role.is_train_side() {
            train_total += 1;
            if is_response_class(&item.provenance_class) {
                train_response += 1;
            }
        }
        if item.role.is_holdout_side() {
            holdout_total += 1;
            if is_response_class(&item.provenance_class) {
                holdout_response += 1;
            }
        }
    }
    let train_share = if train_total == 0 {
        1.0 // evaluation-only benchmark: nothing to gate on the fit side
    } else {
        train_response as f64 / train_total as f64
    };
    let holdout_ok = holdout_total == 0 || holdout_response > 0;
    let pass = train_share >= MIN_TRAIN_RESPONSE_SHARE && holdout_ok;
    GateResult::new(
        "label_coverage",
        pass,
        format!(
            "train-side response {train_response}/{train_total} ({:.1}%, floor {:.0}%); holdout response {holdout_response}/{holdout_total}",
            train_share * 100.0,
            MIN_TRAIN_RESPONSE_SHARE * 100.0
        ),
    )
}

/// Cross-benchmark dual-use: the same content on the fit side of one
/// benchmark and the holdout side of another (the wedding/Katatonia case).
/// Keys are content fingerprints when present, path hints otherwise.
pub fn audit_cross_benchmark(manifests: &[&DatasetManifest]) -> Vec<GateResult> {
    let key_of = |item: &super::dataset::ManifestItem| -> String {
        item.content_fingerprint
            .clone()
            .unwrap_or_else(|| format!("path:{}", item.raw_path_hint))
    };
    let mut results = Vec::new();
    for train_manifest in manifests {
        let train_keys: BTreeSet<String> = train_manifest
            .items
            .iter()
            .filter(|item| item.role.is_train_side())
            .map(key_of)
            .collect();
        if train_keys.is_empty() {
            continue;
        }
        for holdout_manifest in manifests {
            if std::ptr::eq(*train_manifest, *holdout_manifest) {
                continue;
            }
            let shared = holdout_manifest
                .items
                .iter()
                .filter(|item| item.role.is_holdout_side())
                .map(key_of)
                .filter(|key| train_keys.contains(key))
                .count();
            results.push(GateResult::new(
                &format!(
                    "cross_leakage:{}->{}",
                    train_manifest.benchmark_id, holdout_manifest.benchmark_id
                ),
                shared == 0,
                format!(
                    "{shared} items sit on the fit side of '{}' and the holdout side of '{}'",
                    train_manifest.benchmark_id, holdout_manifest.benchmark_id
                ),
            ));
        }
    }
    results
}

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
