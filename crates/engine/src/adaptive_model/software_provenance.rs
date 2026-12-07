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
// Provenance of JPEG-only material (no lrcat, no XMP) from the EXIF
// `Software`/`ProcessingSoftware` stamp. A known editor signature = edited;
// any other non-empty string = camera firmware, so SOOC; no stamp =
// unknown, de-weighted. A heuristic, not a certain filter: consumers report
// it as such.

use serde::{Deserialize, Serialize};

/// Editor signatures recognized in the EXIF software stamp
/// (case-insensitive substring match). Nominal, extendable list.
const EDITOR_SIGNATURES: &[&str] = &[
    "lightroom",
    "photoshop",
    "camera raw",
    "capture one",
    "snapseed",
    "gimp",
    "darktable",
    "rawtherapee",
    "luminar",
    "dxo",
    "photolab",
    "affinity",
    "on1 photo",
    "pixelmator",
    "vsco",
    "polarr",
    "acdsee",
    "paintshop",
    "aftershot",
    "nik collection",
    "redlnx",
];

/// Provenance of a photo's pixels as told by its EXIF software stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoftwareProvenance {
    /// A known editor wrote the file: this IS an edit.
    Edited,
    /// A non-editor stamp (camera firmware): straight out of camera.
    Sooc,
    /// No stamp: indeterminate, reduced weight.
    Unknown,
}

impl SoftwareProvenance {
    /// Weight of the photo as look material in C2/C3 mining. An edit is full
    /// signal; a SOOC file carries the camera's rendering (C2: the input side
    /// of a pair; C3: contamination) and contributes nothing; unknown is half,
    /// as `TouchState::Unknown` is de-weighted rather than dropped.
    pub fn look_weight(self) -> f32 {
        match self {
            SoftwareProvenance::Edited => 1.0,
            SoftwareProvenance::Sooc => 0.0,
            SoftwareProvenance::Unknown => 0.5,
        }
    }
}

/// Classify an EXIF `Software`/`ProcessingSoftware` value.
pub fn classify_software(software: Option<&str>) -> SoftwareProvenance {
    let Some(stamp) = software.map(str::trim).filter(|s| !s.is_empty()) else {
        return SoftwareProvenance::Unknown;
    };
    let lower = stamp.to_lowercase();
    if EDITOR_SIGNATURES
        .iter()
        .any(|signature| lower.contains(signature))
    {
        SoftwareProvenance::Edited
    } else {
        SoftwareProvenance::Sooc
    }
}

/// Per-pack counters for the honesty block (`ProvenanceSummary`, F12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SoftwareProvenanceCounts {
    pub edited: u32,
    pub sooc: u32,
    pub unknown: u32,
}

impl SoftwareProvenanceCounts {
    pub fn add(&mut self, provenance: SoftwareProvenance) {
        match provenance {
            SoftwareProvenance::Edited => self.edited += 1,
            SoftwareProvenance::Sooc => self.sooc += 1,
            SoftwareProvenance::Unknown => self.unknown += 1,
        }
    }
}
