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

//! Single-tag reader for the root IFD of a TIFF-based container.
//!
//! Answers one tag from the header and the root entry table alone: the full
//! TIFF reader loads the whole container first, so a 49 MB ARW pays 30-55 ms
//! for one tag (measured with `preview_orientation_probe`). Root IFD only
//! (`In::PRIMARY`): a tag in a sub-IFD, or any tag of a non-TIFF container
//! (RAF, CR3), reads as absent, so a caller that needs those keeps the full
//! chain behind this.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const TAG_ORIENTATION: u16 = 0x0112;

/// Guards a corrupt count from turning into a multi-gigabyte read; the same
/// ceiling the container's preview-offset reader uses.
const MAX_ENTRIES: usize = 512;

/// The SHORT (or `u16`-representable LONG) value of `tag` in the root IFD.
///
/// `None` covers every "cannot say" case — not a TIFF container, tag absent,
/// unreadable, or a value no `u16` can hold — and never a default orientation.
pub fn read_root_short(path: &Path, tag: u16) -> Option<u16> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 8];
    file.read_exact(&mut header).ok()?;
    let little_endian = match header[..4] {
        [0x49, 0x49, 0x2A, 0x00] => true,
        [0x4D, 0x4D, 0x00, 0x2A] => false,
        _ => return None,
    };
    let read_u16 = |bytes: &[u8]| {
        let bytes = [bytes[0], bytes[1]];
        if little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    };
    let read_u32 = |bytes: &[u8]| {
        let bytes = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };

    file.seek(SeekFrom::Start(u64::from(read_u32(&header[4..8]))))
        .ok()?;
    let mut count = [0u8; 2];
    file.read_exact(&mut count).ok()?;
    let entries = usize::from(read_u16(&count));
    if entries == 0 || entries > MAX_ENTRIES {
        return None;
    }
    let mut table = vec![0u8; entries * 12];
    file.read_exact(&mut table).ok()?;

    table
        .as_chunks::<12>()
        .0
        .iter()
        .find(|entry| read_u16(&entry[0..2]) == tag)
        .filter(|entry| read_u32(&entry[4..8]) >= 1)
        .and_then(|entry| match read_u16(&entry[2..4]) {
            // A SHORT sits in the first two bytes of the 4-byte value field in
            // both byte orders; a LONG spans all four.
            3 => Some(read_u16(&entry[8..10])),
            4 => u16::try_from(read_u32(&entry[8..12])).ok(),
            _ => None,
        })
}

#[cfg(test)]
#[path = "tiff_ifd0_golden_tests.rs"]
mod golden_tests;
