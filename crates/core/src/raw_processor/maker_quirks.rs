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

//! Per-maker RAW decode quirks, resolved ONCE per file from
//! (maker, extension, decode metadata) into an explicit struct that
//! `extract_raw_linear_frame` consumes. One small constructor per maker; a new
//! maker is a new constructor here, not another layer in the extraction body.

use std::path::Path;

#[derive(Debug, Default)]
pub(crate) struct MakerQuirks {
    /// Sony ARW: rawler reads the conservative SR2 `WhiteLevel` (~-0.4 EV of
    /// real highlight signal); LibRaw uses the full ADC ceiling. Applied
    /// before `apply_scaling`. Source: the `white_level` oracle.
    pub(crate) white_level_override: Option<Vec<u32>>,
    /// Fuji RAF DR-mode exposure bias in EV (DR200/DR400 under-expose the
    /// sensor).
    pub(crate) raw_exposure_bias_ev: Option<f32>,
    /// Canon HTP under-exposes the RAW by -1 EV in hardware; recovered as a
    /// generic highlight-preservation lift. CR2/CR3 are Canon-only, so the
    /// extension is the maker guard. Disjoint from `raw_exposure_bias_ev`.
    pub(crate) highlight_preservation_ev: Option<f32>,
}

impl MakerQuirks {
    /// Resolve every quirk for one file. Sony keys on rawler's `clean_make`;
    /// Fuji/Canon key on the extension, a Fuji DNG on make and extension (RAF
    /// bias and HTP readers are fail-soft and mutually exclusive by format).
    pub(crate) fn resolve(
        path: &Path,
        ext: &str,
        clean_make: &str,
        is_cfa: bool,
        rawler_white: &[u32],
    ) -> Self {
        match (clean_make, ext) {
            ("Sony", _) => Self::sony(clean_make, is_cfa, rawler_white),
            (_, "raf") => Self::fujifilm(path),
            // A DNG converted from a RAF keeps the DR bias in its private data.
            (make, "dng") if make.to_ascii_lowercase().contains("fuji") => Self::fujifilm(path),
            (_, "cr2" | "cr3") => Self::canon(path),
            _ => Self::default(),
        }
    }

    fn sony(clean_make: &str, is_cfa: bool, rawler_white: &[u32]) -> Self {
        Self {
            white_level_override: super::white_level::libraw_faithful_white(
                clean_make,
                is_cfa,
                rawler_white,
            ),
            ..Self::default()
        }
    }

    fn fujifilm(path: &Path) -> Self {
        Self {
            raw_exposure_bias_ev: super::raf_exposure_bias::read_raw_exposure_bias_ev(path),
            ..Self::default()
        }
    }

    fn canon(path: &Path) -> Self {
        Self {
            highlight_preservation_ev: super::canon_htp::read_highlight_preservation_ev(path),
            ..Self::default()
        }
    }
}
