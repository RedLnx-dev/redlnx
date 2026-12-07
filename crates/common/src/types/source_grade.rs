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

//! Source C grades (jpg-only / non-raw training material), decision
//! `style-source-c-jpg-only`: one Source C, three grades detected at ingest,
//! never chosen by the user.
//!
//! - `C1` — lrcat/XMP catalog whose photos are non-raw: sliders exist,
//!   grammar partially different (relative WB).
//! - `C2` — folder of SOOC→edited JPEG pairs (same stem + edit suffix):
//!   pixel pairs, zero sliders.
//! - `C3` — finished JPEGs only: distributional bake, fidelity not
//!   measurable.
//!
//! Absent grade (`None` on [`super::alter_ego::ProvenanceSummary`]) = legacy
//! pack / RAW source (Source A/B).

use serde::{Deserialize, Serialize};

use crate::media::RAW_EXTENSIONS;

/// Extended `ProvenanceSummary.source` value: lrcat catalog of non-raw photos.
pub const TRAIN_SOURCE_LRCAT_JPG: &str = "lrcat-jpg";
/// Extended `ProvenanceSummary.source` value: JPEG folder with SOOC→edit pairs.
pub const TRAIN_SOURCE_JPG_PAIRS: &str = "jpg-pairs";
/// Extended `ProvenanceSummary.source` value: JPEG folder, finished photos only.
pub const TRAIN_SOURCE_JPG_ONLY: &str = "jpg-only";
/// Style-pack `provenance.kind` of a pack distilled from a folder of finished
/// JPEGs: it carries a look and no per-photo answer. The Styles badge reads it.
/// The manifest `kind` stays inside the scanner's closed vocabulary.
pub const STYLE_PACK_KIND_LOOK_ONLY_JPG: &str = "look-only-jpg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceGrade {
    C1,
    C2,
    C3,
}

impl SourceGrade {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceGrade::C1 => "c1",
            SourceGrade::C2 => "c2",
            SourceGrade::C3 => "c3",
        }
    }
}

impl std::fmt::Display for SourceGrade {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn is_raw_ext(ext: &str) -> bool {
    let lower = ext.to_ascii_lowercase();
    RAW_EXTENSIONS.contains(&lower.as_str())
}

/// Grade of a catalog-backed source (lrcat or XMP folder) from the file
/// extensions of the ingested photos: `C1` when every photo is non-raw,
/// `None` when any RAW is present (Source A/B territory) or nothing came in.
pub fn detect_catalog_grade<'a>(
    extensions: impl IntoIterator<Item = &'a str>,
) -> Option<SourceGrade> {
    let mut any = false;
    for ext in extensions {
        if is_raw_ext(ext) {
            return None;
        }
        any = true;
    }
    any.then_some(SourceGrade::C1)
}

/// The SOOC base stem of an edited-JPEG stem, when the stem carries a
/// recognized edit suffix: `IMG_1234-Edit` / `IMG_1234_edit` /
/// `IMG_1234-Edit-2` → `IMG_1234`. Case-insensitive. Public: the C2
/// pair-fit builds its SOOC→edit pairs on it.
pub fn sooc_base_stem(stem: &str) -> Option<&str> {
    let lower = stem.to_ascii_lowercase();
    for pat in ["-edit", "_edit"] {
        if let Some(pos) = lower.rfind(pat) {
            let tail = &lower[pos + pat.len()..];
            let numbered = tail
                .strip_prefix('-')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            if tail.is_empty() || numbered {
                return Some(&stem[..pos]);
            }
        }
    }
    None
}

/// Grade of a plain JPEG-folder source from its file stems: `C2` when at
/// least one SOOC→edit pair exists (same stem + edit suffix), `C3` otherwise.
pub fn detect_jpg_folder_grade<'a>(stems: impl IntoIterator<Item = &'a str>) -> SourceGrade {
    let stems: Vec<String> = stems.into_iter().map(|s| s.to_ascii_lowercase()).collect();
    let has_pair = stems.iter().any(|stem| {
        sooc_base_stem(stem).is_some_and(|base| stems.iter().any(|other| other == base))
    });
    if has_pair {
        SourceGrade::C2
    } else {
        SourceGrade::C3
    }
}
