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

//! Canon Highlight Tone Priority (HTP) per-file reader.
//!
//! HTP underexposes the RAW by -1 EV in hardware (analog gain halved) to keep
//! a stop of highlight headroom, a real scene-linear deficit; the render adds
//! +1 EV of linear gain. The Auto Lighting Optimizer is a JPEG-only curve and
//! triggers no RAW correction.
//!
//! Sibling of [`super::raf_exposure_bias`]: a fail-soft maker-tag reader; any
//! structural surprise returns `None` and the per-maker fallback applies.
//!
//! ## Where HTP lives (checked with exiftool 13.59 on real Canon files)
//! Canon MakerNote `LightingOpt`, maker tag 0x4018, int32 index 3 (byte offset
//! 12): `[size, PeripheralIllumination, AutoLightingOptimizer, HTP,
//! LongExposureNR, HighISONR, …]`, `0 = Off`, `1 = On`, `2 = Enhanced`. EOS
//! bodies from ~2010 on; older ones keep HTP in body-specific `CameraInfo`
//! blocks, not read here (`None`).
//!
//! Checked on CR2 (EOS 6D) and CR3 (EOS R3 HTP On, R10/R5 Off). In a CR3 the
//! `CMT3` box (`moov` → Canon `uuid` → `CMT3`) holds the maker IFD as its
//! IFD0.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

const TIFF_LE: &[u8; 2] = b"II";
const TIFF_BE: &[u8; 2] = b"MM";
const EXIF_IFD_TAG: u16 = 0x8769;
const MAKERNOTE_TAG: u16 = 0x927C;
const CANON_LIGHTING_OPT_TAG: u16 = 0x4018;
/// HTP is the int32 at index 3 inside the `LightingOpt` block → 12 bytes in.
const HTP_BYTE_OFFSET_IN_LIGHTING_OPT: u64 = 12;
/// Canon CR3 maker `uuid` usertype (ISO-BMFF), holding the CMT1..CMT4 IFDs.
const CR3_CANON_UUID: [u8; 16] = [
    0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48,
];

/// Raw `HighlightTonePriority` value (`0 = Off`, `1 = On`, `2 = Enhanced`),
/// fail-soft. `None` means the tag is absent, the container is unsupported, or
/// the read failed — callers must keep the per-maker fallback in that case.
pub(crate) fn read_canon_highlight_tone_priority(path: &Path) -> Option<u8> {
    match read_htp_inner(path) {
        Ok(Some(htp)) => {
            tracing::debug!(
                "Canon HighlightTonePriority for {}: {}",
                path.display(),
                htp
            );
            Some(htp)
        }
        Ok(None) => {
            tracing::debug!("Canon HighlightTonePriority absent in {}", path.display());
            None
        }
        Err(err) => {
            tracing::debug!(
                "Canon HighlightTonePriority read failed for {}: {}",
                path.display(),
                err
            );
            None
        }
    }
}

/// HTP mapped to a generic scene-linear `highlight_preservation_ev` for the
/// RAW frame: HTP `On`/`Enhanced` → `Some(1.0)` (the -1 EV hardware deficit),
/// `Off`/absent → `None` (no lift, keep the per-maker baseline).
///
/// `Enhanced` (the "D+2" mode on recent bodies) reserves more than one stop;
/// it maps to +1.0 because no `Enhanced` sample exists to validate more.
pub(crate) fn read_highlight_preservation_ev(path: &Path) -> Option<f32> {
    match read_canon_highlight_tone_priority(path)? {
        0 => None,
        _ => Some(1.0),
    }
}

fn read_htp_inner(path: &Path) -> Result<Option<u8>, String> {
    let mut file = File::open(path).map_err(|err| err.to_string())?;
    let mut head = [0u8; 8];
    file.read_exact(&mut head).map_err(|err| err.to_string())?;

    // CR2 (and any TIFF-based Canon raw): read straight from file base 0.
    if let Some(little_endian) = tiff_byte_order(&head[0..2]) {
        return read_htp_from_tiff(&mut file, 0, little_endian);
    }
    // CR3 (ISO-BMFF): the maker IFD lives in the `CMT3` box; reuse the same
    // walk once we locate it. `ftyp` is the first box of every BMFF file.
    if &head[4..8] == b"ftyp" {
        return read_htp_from_cr3(&mut file);
    }
    Ok(None)
}

fn tiff_byte_order(magic: &[u8]) -> Option<bool> {
    if magic == TIFF_LE {
        Some(true)
    } else if magic == TIFF_BE {
        Some(false)
    } else {
        None
    }
}

/// Walk a CR2 TIFF tree (`base` = byte position of the TIFF header) to the
/// Canon maker IFD, then pull HTP. All TIFF offsets are relative to `base`.
/// CR2 stores the chain IFD0 → ExifIFD (0x8769) → MakerNote (0x927C) → maker
/// IFD; a CR3 holds the maker IFD directly (see `read_htp_from_cr3`).
fn read_htp_from_tiff(file: &mut File, base: u64, le: bool) -> Result<Option<u8>, String> {
    let ifd0_off = read_u32(file, base + 4, le)?;
    let ifd0 = base + u64::from(ifd0_off);

    let end = file.metadata().map_err(|err| err.to_string())?.len();
    let Some(exif_off) = maker_entry(file, base..end, ifd0, le, EXIF_IFD_TAG, 4, 1) else {
        return Ok(None);
    };
    let exif_ifd = base + u64::from(exif_off);

    let Some(mn_off) = maker_entry(file, base..end, exif_ifd, le, MAKERNOTE_TAG, 7, 2) else {
        return Ok(None);
    };
    let maker_ifd = base + u64::from(mn_off);

    read_htp_from_maker_ifd(file, base, maker_ifd, le, end)
}

/// Pull HTP from a Canon maker IFD: find `LightingOpt` (0x4018) and read the
/// int32 at index 3. `maker_ifd` is the absolute byte position of the IFD;
/// `base` is the TIFF header the IFD's value-offsets are relative to (file
/// base 0 for CR2, the CMT3 box start for CR3). The `LightingOpt` block is
/// `LONG[7]` on older bodies (EOS 6D) and `LONG[15]` on recent ones (EOS R3);
/// HTP is at index 3 in both, so the block size is not checked.
fn read_htp_from_maker_ifd(
    file: &mut File,
    base: u64,
    maker_ifd: u64,
    le: bool,
    end: u64,
) -> Result<Option<u8>, String> {
    let Some(lopt_off) = maker_entry(file, base..end, maker_ifd, le, CANON_LIGHTING_OPT_TAG, 4, 4)
    else {
        return Ok(None);
    };
    let lighting_opt = base + u64::from(lopt_off);

    let htp = read_i32(file, lighting_opt + HTP_BYTE_OFFSET_IN_LIGHTING_OPT, le)?;
    // Only the documented enum range is trusted; anything else is treated as
    // "unknown" so a misparse can never inject a bogus exposure lift.
    Ok((0..=2).contains(&htp).then_some(htp as u8))
}

/// Find a validated MakerNote IFD entry's four-byte slot.
fn maker_entry(
    file: &mut File,
    region: Range<u64>,
    ifd: u64,
    le: bool,
    tag: u16,
    kind: u16,
    min_count: u32,
) -> Option<u32> {
    let bytes =
        crate::exif_native::makernote::find_entry(file, region, ifd, le, tag, kind, min_count)?;
    Some(if le {
        u32::from_le_bytes(bytes)
    } else {
        u32::from_be_bytes(bytes)
    })
}

/// Locate the `CMT3` maker-note TIFF inside a CR3 (`moov` → Canon `uuid` →
/// `CMT3`) and read HTP from it. CR3 splits the IFDs into boxes (CMT1=IFD0,
/// CMT2=ExifIFD, CMT3=MakerNote, CMT4=GPS), so CMT3's IFD0 is the Canon maker
/// IFD and 0x4018 is read directly. Fail-soft on any mismatch.
fn read_htp_from_cr3(file: &mut File) -> Result<Option<u8>, String> {
    let file_len = file.metadata().map_err(|err| err.to_string())?.len();
    let Some((moov_start, moov_end)) = bmff_find_box(file, 0, file_len, b"moov", false)? else {
        return Ok(None);
    };
    let Some((uuid_children, uuid_end)) =
        bmff_find_canon_uuid(file, moov_start, moov_end.min(file_len))?
    else {
        return Ok(None);
    };
    let Some((cmt3_start, cmt3_end)) =
        bmff_find_box(file, uuid_children, uuid_end.min(file_len), b"CMT3", false)?
    else {
        return Ok(None);
    };

    // CMT3 payload is itself a standalone TIFF block; offsets inside are
    // relative to its start. Its IFD0 is the Canon maker IFD directly.
    let mut magic = [0u8; 2];
    file.seek(SeekFrom::Start(cmt3_start))
        .map_err(|err| err.to_string())?;
    file.read_exact(&mut magic).map_err(|err| err.to_string())?;
    let Some(le) = tiff_byte_order(&magic) else {
        return Ok(None);
    };
    let ifd0_off = read_u32(file, cmt3_start + 4, le)?;
    let maker_ifd = cmt3_start + u64::from(ifd0_off);
    read_htp_from_maker_ifd(file, cmt3_start, maker_ifd, le, cmt3_end)
}

/// Scan ISO-BMFF boxes in `[start, end)` for the first box of `want` type.
/// Returns `(payload_start, box_end)`. `_is_uuid` is unused: the Canon `uuid`
/// box goes through `bmff_find_canon_uuid`, which skips its 16-byte usertype.
fn bmff_find_box(
    file: &mut File,
    start: u64,
    end: u64,
    want: &[u8; 4],
    _is_uuid: bool,
) -> Result<Option<(u64, u64)>, String> {
    let mut pos = start;
    while pos + 8 <= end {
        let size32 = u64::from(read_u32_be(file, pos)?);
        let mut typ = [0u8; 4];
        file.seek(SeekFrom::Start(pos + 4))
            .map_err(|err| err.to_string())?;
        file.read_exact(&mut typ).map_err(|err| err.to_string())?;

        let (header_len, box_size) = match size32 {
            1 => (16u64, read_u64_be(file, pos + 8)?),
            0 => (8u64, end - pos),
            n => (8u64, n),
        };
        if box_size < header_len || pos + box_size > end {
            return Ok(None);
        }
        if &typ == want {
            return Ok(Some((pos + header_len, pos + box_size)));
        }
        pos += box_size;
    }
    Ok(None)
}

/// Find the Canon maker `uuid` box inside `moov` and return its child region
/// `(children_start, box_end)` (i.e. payload past the 16-byte usertype).
fn bmff_find_canon_uuid(
    file: &mut File,
    start: u64,
    end: u64,
) -> Result<Option<(u64, u64)>, String> {
    let mut pos = start;
    while pos + 8 <= end {
        let size32 = u64::from(read_u32_be(file, pos)?);
        let mut typ = [0u8; 4];
        file.seek(SeekFrom::Start(pos + 4))
            .map_err(|err| err.to_string())?;
        file.read_exact(&mut typ).map_err(|err| err.to_string())?;
        let (header_len, box_size) = match size32 {
            1 => (16u64, read_u64_be(file, pos + 8)?),
            0 => (8u64, end - pos),
            n => (8u64, n),
        };
        if box_size < header_len || pos + box_size > end {
            return Ok(None);
        }
        if &typ == b"uuid" && pos + header_len + 16 <= end {
            let mut usertype = [0u8; 16];
            file.seek(SeekFrom::Start(pos + header_len))
                .map_err(|err| err.to_string())?;
            file.read_exact(&mut usertype)
                .map_err(|err| err.to_string())?;
            if usertype == CR3_CANON_UUID {
                return Ok(Some((pos + header_len + 16, pos + box_size)));
            }
        }
        pos += box_size;
    }
    Ok(None)
}

fn read_u32(file: &mut File, off: u64, le: bool) -> Result<u32, String> {
    let mut buf = [0u8; 4];
    read_exact_at(file, off, &mut buf)?;
    Ok(if le {
        u32::from_le_bytes(buf)
    } else {
        u32::from_be_bytes(buf)
    })
}

fn read_i32(file: &mut File, off: u64, le: bool) -> Result<i32, String> {
    let mut buf = [0u8; 4];
    read_exact_at(file, off, &mut buf)?;
    Ok(if le {
        i32::from_le_bytes(buf)
    } else {
        i32::from_be_bytes(buf)
    })
}

fn read_u32_be(file: &mut File, off: u64) -> Result<u32, String> {
    read_u32(file, off, false)
}

fn read_u64_be(file: &mut File, off: u64) -> Result<u64, String> {
    let mut buf = [0u8; 8];
    read_exact_at(file, off, &mut buf)?;
    Ok(u64::from_be_bytes(buf))
}

fn read_exact_at(file: &mut File, off: u64, buf: &mut [u8]) -> Result<(), String> {
    file.seek(SeekFrom::Start(off))
        .map_err(|err| err.to_string())?;
    file.read_exact(buf).map_err(|err| err.to_string())
}

#[cfg(test)]
#[path = "canon_htp_tests.rs"]
mod tests;
