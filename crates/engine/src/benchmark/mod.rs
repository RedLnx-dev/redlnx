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

//! Immutable benchmark manifests.
//!
//! A benchmark that lives only in the live catalog can be lost. The
//! experimental ground truth is a file instead: a versioned dataset manifest
//! (content fingerprints, frozen edit revisions, assigned event identity,
//! exclusive pre-fit roles), a feature/model manifest pinning the extractor
//! stack an evaluation ran against, the typed guided-calibration pick schema
//! (no UI yet), and an offline audit over the frozen manifests, never the
//! live catalog.
//!
//! Design notes:
//! - "a frozen pick is not a valid benchmark" (exclusive roles),
//! - fingerprints are BLAKE3-256 tagged, reused via
//!   `redlnx_core::content_identity`.
//!
//! Instantiated manifests (which carry user paths/labels) live on the local
//! disk next to the sample dumps; only schema/code/tests belong to the repo.

pub mod audit;
pub mod dataset;
pub mod feature_manifest;
pub mod picks;

pub use audit::{BenchmarkAuditReport, GateResult, audit_cross_benchmark, audit_manifest};
pub use dataset::{
    BenchmarkStatus, BenchmarkTaxonomy, DatasetManifest, EventRecord, FreezeInput, FreezeItem,
    ItemRole, ManifestItem, SourceDump, freeze_dataset_manifest, non_reconstructible_manifest,
    provenance_class, target_revision,
};
pub use feature_manifest::{
    Comparability, EvaluationRecord, FeatureModelManifest, ModelRef, comparability,
    const_feature_columns,
};
pub use picks::{PickCandidate, PickRecord, PickSemantics, candidate_pool_hash};

/// Canonical serialization shared by every manifest hash in this module:
/// through `serde_json::Value` first, so every map (struct fields and
/// HashMap contents alike) serializes with sorted keys, as in
/// `pack_hash::canonical_pack_bytes`; tagged BLAKE3 as in D4.
pub(crate) fn canonical_hash<T: serde::Serialize>(value: &T) -> String {
    let canonical =
        serde_json::to_value(value).expect("benchmark manifest serialization is infallible");
    let bytes = serde_json::to_vec(&canonical).expect("canonical JSON serialization is infallible");
    redlnx_core::content_identity::fingerprint_bytes_tagged(&bytes)
}
