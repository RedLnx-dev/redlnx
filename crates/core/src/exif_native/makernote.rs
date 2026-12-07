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

//! Bounded TIFF IFD lookup for vendor MakerNotes in files and in-memory blobs.

use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

/// Validate the complete IFD table, including the four-byte next-IFD slot.
pub(crate) fn validate_ifd(blob: &[u8], offset: usize) -> Option<()> {
    let count = usize::from(u16::from_le_bytes(
        blob.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ));
    let end = offset
        .checked_add(2)?
        .checked_add(count.checked_mul(12)?)?
        .checked_add(4)?;
    (count <= 4096 && end <= blob.len()).then_some(())
}

/// Returns the raw four-byte value/offset slot after validating the entry's
/// type, count and referenced range. Offsets are relative to `region.start`;
/// `region.end` is the exclusive end of the containing TIFF/MakerNote region.
/// Caller interprets inline SHORTs and offset-bearing LONG arrays separately.
pub(crate) fn find_entry<R: Read + Seek>(
    reader: &mut R,
    region: Range<u64>,
    ifd: u64,
    little_endian: bool,
    tag: u16,
    expected_type: u16,
    min_count: u32,
) -> Option<[u8; 4]> {
    let base = region.start;
    let end = region.end;
    fn read_at<R: Read + Seek, const N: usize>(
        reader: &mut R,
        at: u64,
        end: u64,
    ) -> Option<[u8; N]> {
        if at.checked_add(N as u64)? > end {
            return None;
        }
        reader.seek(SeekFrom::Start(at)).ok()?;
        let mut buf = [0; N];
        reader.read_exact(&mut buf).ok()?;
        Some(buf)
    }
    let u16_at = |v: [u8; 2]| {
        if little_endian {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        }
    };
    let u32_at = |v: [u8; 4]| {
        if little_endian {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        }
    };
    let count = u64::from(u16_at(read_at::<_, 2>(reader, ifd, end)?));
    if ifd < base || count > 4096 || ifd.checked_add(2 + count * 12 + 4)? > end {
        return None;
    }
    for index in 0..count {
        let entry = ifd + 2 + index * 12;
        if u16_at(read_at::<_, 2>(reader, entry, end)?) != tag {
            continue;
        }
        let kind = u16_at(read_at::<_, 2>(reader, entry + 2, end)?);
        let items = u32_at(read_at::<_, 4>(reader, entry + 4, end)?);
        if kind != expected_type || items < min_count {
            return None;
        }
        let unit = match kind {
            1 | 7 => 1u64, // BYTE / UNDEFINED
            3 => 2,        // SHORT
            4 => 4,        // LONG
            _ => return None,
        };
        let length = u64::from(items).checked_mul(unit)?;
        let value = read_at::<_, 4>(reader, entry + 8, end)?;
        if length > 4 {
            let absolute = base.checked_add(u64::from(u32_at(value)))?;
            if absolute < base || absolute.checked_add(length)? > end {
                return None;
            }
        }
        return Some(value);
    }
    None
}
