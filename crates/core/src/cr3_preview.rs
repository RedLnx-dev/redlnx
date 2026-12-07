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

//! CR3 stores images in ISO-BMFF: length-delimited boxes with big-endian fields.
//! Read Canon's preview UUID/PRVW and moov/trak/mdia/minf/stbl sample tables,
//! accepting only the measured single-sample CRAW/JPEG description. The JPEG
//! track must reside in mdat. This does not decode CRX sensor data, interpret
//! metadata, support movies/multi-sample tracks, or scan for JPEG markers.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PREVIEW_UUID: [u8; 16] = [
    0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d, 0x16,
];
const MAX_PREVIEW_BYTES: u64 = 250 * 1024 * 1024;

#[derive(Clone, Copy)]
struct BoxSpan {
    kind: [u8; 4],
    payload: u64,
    end: u64,
}

fn read_at<const N: usize>(file: &mut File, offset: u64, end: u64) -> Option<[u8; N]> {
    if offset.checked_add(N as u64)? > end {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = [0; N];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn boxes(file: &mut File, mut at: u64, end: u64) -> Option<Vec<BoxSpan>> {
    if at > end {
        return None;
    }
    let mut result = Vec::new();
    while at < end {
        if result.len() == 4096 {
            return None;
        }
        let header = read_at::<8>(file, at, end)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?);
        let (size, header_len) = match size {
            0 => (end.checked_sub(at)?, 8),
            1 => (
                u64::from_be_bytes(read_at::<8>(file, at.checked_add(8)?, end)?),
                16,
            ),
            size => (u64::from(size), 8),
        };
        let box_end = at.checked_add(size)?;
        if size < header_len || box_end > end {
            return None;
        }
        result.push(BoxSpan {
            kind: header[4..8].try_into().ok()?,
            payload: at.checked_add(header_len)?,
            end: box_end,
        });
        at = box_end;
    }
    Some(result)
}

fn child(file: &mut File, parent: BoxSpan, kind: &[u8; 4]) -> Option<BoxSpan> {
    boxes(file, parent.payload, parent.end)?
        .into_iter()
        .find(|b| &b.kind == kind)
}

fn track_jpeg_span(file: &mut File, track: BoxSpan, mdats: &[BoxSpan]) -> Option<(u64, u64)> {
    let mdia = child(file, track, b"mdia")?;
    let minf = child(file, mdia, b"minf")?;
    let stbl = child(file, minf, b"stbl")?;
    let tables = boxes(file, stbl.payload, stbl.end)?;
    let table = |kind: &[u8; 4]| tables.iter().find(|b| &b.kind == kind).copied();
    let stsd = table(b"stsd")?;
    if read_at::<8>(file, stsd.payload, stsd.end)? != [0, 0, 0, 0, 0, 0, 0, 1] {
        return None;
    }
    let descriptions = boxes(file, stsd.payload.checked_add(8)?, stsd.end)?;
    if descriptions.len() != 1 || descriptions[0].kind != *b"CRAW" {
        return None;
    }
    // Measured in all 63 CR3s: CRAW's 82-byte visual description is followed
    // by a JPEG child for the RGB track; sensor CRAW descriptions lack it.
    let description = descriptions[0];
    let extensions = boxes(file, description.payload.checked_add(82)?, description.end)?;
    let jpeg = extensions.iter().find(|b| b.kind == *b"JPEG")?;
    if read_at::<4>(file, jpeg.payload, jpeg.end)? != [0; 4] {
        return None;
    }
    let stsc = table(b"stsc")?;
    if stsc.end.checked_sub(stsc.payload)? != 20
        || read_at::<20>(file, stsc.payload, stsc.end)?
            != [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]
    {
        return None;
    }
    let stsz = table(b"stsz")?;
    let sizes = read_at::<12>(file, stsz.payload, stsz.end)?;
    if sizes[..4] != [0; 4] || sizes[8..12] != [0, 0, 0, 1] {
        return None;
    }
    let fixed_size = u32::from_be_bytes(sizes[4..8].try_into().ok()?);
    let length = if fixed_size == 0 {
        if stsz.end.checked_sub(stsz.payload)? != 16 {
            return None;
        }
        u32::from_be_bytes(read_at::<4>(file, stsz.payload.checked_add(12)?, stsz.end)?)
    } else {
        if stsz.end.checked_sub(stsz.payload)? != 12 {
            return None;
        }
        fixed_size
    };
    let co64 = table(b"co64")?;
    if co64.end.checked_sub(co64.payload)? != 16
        || read_at::<8>(file, co64.payload, co64.end)? != [0, 0, 0, 0, 0, 0, 0, 1]
    {
        return None;
    }
    let offset = u64::from_be_bytes(read_at::<8>(file, co64.payload.checked_add(8)?, co64.end)?);
    let length = u64::from(length);
    let end = offset.checked_add(length)?;
    mdats
        .iter()
        .any(|b| offset >= b.payload && end <= b.end)
        .then_some((offset, length))
}

/// JPEG-header ordered candidates; the caller validates actual decoding.
pub(crate) fn read_preview_candidates(path: &Path) -> Option<Vec<Vec<u8>>> {
    let mut file = File::open(path).ok()?;
    let end = file.metadata().ok()?.len();
    // Avoid walking TIFF/RAF files before their existing readers succeed.
    let header = read_at::<8>(&mut file, 0, end)?;
    if &header[4..8] != b"ftyp" {
        return None;
    }
    let top = boxes(&mut file, 0, end)?;
    if read_at::<8>(&mut file, top.first()?.payload, top.first()?.end)?[..4] != *b"crx " {
        return None;
    }
    let mdats: Vec<_> = top.iter().filter(|b| b.kind == *b"mdat").copied().collect();
    let mut spans = Vec::new();
    for b in top {
        if b.kind == *b"uuid" && read_at::<16>(&mut file, b.payload, b.end)? == PREVIEW_UUID {
            // Canon's preview UUID contains eight preamble bytes before PRVW.
            for preview in boxes(&mut file, b.payload.checked_add(24)?, b.end)? {
                if preview.kind == *b"PRVW" {
                    let header = read_at::<16>(&mut file, preview.payload, preview.end)?;
                    let offset = preview.payload.checked_add(16)?;
                    let length = u64::from(u32::from_be_bytes(header[12..16].try_into().ok()?));
                    if offset.checked_add(length)? <= preview.end {
                        spans.push((offset, length));
                    }
                }
            }
        } else if b.kind == *b"moov" {
            for track in boxes(&mut file, b.payload, b.end)? {
                if track.kind == *b"trak"
                    && let Some(span) = track_jpeg_span(&mut file, track, &mdats)
                {
                    spans.push(span);
                }
            }
        }
    }
    if spans.len() > 64 {
        return None;
    }
    let mut total = 0u64;
    let mut candidates = Vec::new();
    for (offset, length) in spans {
        total = total.checked_add(length)?;
        if length == 0 || total > MAX_PREVIEW_BYTES {
            return None;
        }
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut bytes = vec![0; usize::try_from(length).ok()?];
        file.read_exact(&mut bytes).ok()?;
        if !bytes.starts_with(&[0xff, 0xd8]) {
            continue;
        }
        let mut decoder = jpeg_decoder::Decoder::new(std::io::Cursor::new(&bytes));
        if decoder.read_info().is_ok()
            && let Some(info) = decoder.info()
        {
            candidates.push((u64::from(info.width) * u64::from(info.height), bytes));
        }
    }
    candidates.sort_by_key(|(area, _)| std::cmp::Reverse(*area));
    Some(candidates.into_iter().map(|(_, bytes)| bytes).collect())
}

#[cfg(test)]
#[path = "cr3_preview_tests.rs"]
mod tests;
