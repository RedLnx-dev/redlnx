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

use super::*;

/// Oracle: the reader must match exiftool's `HighlightTonePriority` on
/// real Canon files. Spec via env to keep gitignored field RAWs out of
/// the committed suite, mirroring `raf_exposure_bias`'s oracle.
///
/// `REDLNX_CANON_HTP_ORACLE="<path>=<0|1|2>|<path>=<…>"`.
///
/// Verified corpus (reader == exiftool 13.59), both containers + a real
/// HTP-on sample. NB Windows/MSYS: pass `C:/…` paths and ONE per run (the
/// `|`-joined form only converts the first POSIX path).
///   CR2  EOS 6D  two field samples                    = 0 (Off)
///   CR3  EOS R3  "Canon - EOS R3 - 3_2.CR3"           = 1 (On)
///   CR3  EOS R10 "Canon - EOS R10 - 3_2.CR3"          = 0 (Off)
///   CR3  EOS R5  "Canon - EOS R5 - 3_2.CR3"           = 0 (Off)
#[test]
fn oracle_paths_match_expected_htp() {
    let Ok(spec) = std::env::var("REDLNX_CANON_HTP_ORACLE") else {
        return;
    };
    for entry in spec.split('|').filter(|entry| !entry.trim().is_empty()) {
        let (path, expected) = entry
            .rsplit_once('=')
            .expect("oracle entry must be <path>=<htp>");
        let expected: u8 = expected.trim().parse().expect("oracle HTP must parse");
        let actual = read_canon_highlight_tone_priority(Path::new(path.trim()));
        assert_eq!(actual, Some(expected), "{path}");
    }
}
