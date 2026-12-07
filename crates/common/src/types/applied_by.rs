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

//! Provenance of a batch-journal row: which pack a batch commit applied to a
//! photo, and when. The develop itself carries what was written lever by
//! lever in its `DevelopRecord`.

use serde::{Deserialize, Serialize};

/// The provenance tuple of one journaled apply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AppliedByProvenance {
    /// The pack that produced the verdict (= the preset id in fixed-preset mode).
    pub pack_id: String,
    /// Canonical hash of the pack content (engine `canonical_pack_hash`):
    /// pins which revision of the pack wrote this, beyond its display id.
    pub pack_hash: String,
    /// The concrete style profile behind the pack (profile UUID).
    pub model_id: String,
    /// Version of the crs→RedLnx translation seam the written adjustments
    /// were expressed against: without it, a write-back cannot be read once
    /// the seam changes.
    pub seam_version: String,
    /// Commit batch this write belongs to, the journal key; the sidecar's
    /// record carries it too, so a crash between the sidecar write and the
    /// journal row is detectable and repairable.
    pub batch_id: String,
    /// Commit wall-clock, RFC3339. Set at commit time, never at plan time
    /// (the plan is a value with no clock in it).
    pub ts: String,
    /// The verdict's confidence at apply time (1.0 in fixed-preset mode).
    pub confidence: f32,
}
