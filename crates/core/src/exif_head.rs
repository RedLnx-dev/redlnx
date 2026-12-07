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

//! Head-bounded first attempt at the TIFF EXIF parse.
//!
//! The native TIFF reader bounds-checks every IFD offset and value before
//! returning any fields. A head parse either fails or holds exactly the fields
//! the full parse holds; the full reader handles EXIF located beyond the head.

use std::io::Read;
use std::path::Path;
use std::sync::Once;

/// The knee measured over the 26 TIFF containers of `tests/wb` (09-08): 64 KiB
/// resolves 14, 128 KiB resolves 20, 256 KiB resolves 25, and 512 KiB adds
/// nothing. The 26th is a Leica DNG whose EXIF sits in the file's tail — it
/// needs 24 of its 24.5 MB, so no head worth reading would save it.
const HEAD_BYTES: u64 = 256 * 1024;

/// Only raw TIFF headers can take this path; JPEG and ISO-BMFF use the demuxer.
const TIFF_SIGNATURES: [[u8; 4]; 2] = [[0x49, 0x49, 0x2A, 0x00], [0x4D, 0x4D, 0x00, 0x2A]];

/// EXIF of a TIFF container parsed from its head alone.
///
/// `None` hands the file back to the full reader: not a TIFF container, or an
/// IFD chain that reaches past the head.
pub(crate) fn parse_tiff_head(path: &Path) -> Option<crate::exif_native::Exif> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = vec![0u8; TIFF_SIGNATURES[0].len()];
    file.read_exact(&mut head).ok()?;
    if !is_tiff_container(&head) {
        return None;
    }
    file.take(HEAD_BYTES - head.len() as u64)
        .read_to_end(&mut head)
        .ok()?;

    match crate::exif_native::parse_tiff(&head) {
        Ok(exif) => Some(exif),
        Err(err) => {
            report_first_fallback(path, &err);
            None
        }
    }
}

pub(crate) fn is_tiff_container(head: &[u8]) -> bool {
    TIFF_SIGNATURES
        .iter()
        .any(|signature| head.starts_with(signature))
}

/// Once per process: the fact worth surfacing is that the head is not always
/// enough, and a line per file would flood an ingest.
fn report_first_fallback(path: &Path, err: &crate::exif_native::Error) {
    static REPORTED: Once = Once::new();
    REPORTED.call_once(|| {
        tracing::debug!(
            "EXIF head parse over {} B fell back to the full read for {}: {}",
            HEAD_BYTES,
            path.display(),
            err,
        );
    });
}

#[cfg(test)]
#[path = "exif_head_golden_tests.rs"]
mod golden_tests;
