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

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::exif_native::{self, Value, tag};
use redlnx_common::FilmSimulation;

const RAF_SIGNATURE: &[u8; 16] = b"FUJIFILMCCD-RAW ";
const RAF_JPEG_OFFSET_PTR: u64 = 84;
const RAF_JPEG_LENGTH_PTR: u64 = 88;
const FUJI_MAKERNOTE_SIGNATURE: &[u8; 8] = b"FUJIFILM";
const TAG_FILM_MODE: u16 = 0x1401;
const TAG_SATURATION: u16 = 0x1003;

/// Fujifilm film-simulation provenance from RAF or rendered JPEG/TIFF MakerNotes.
///
/// Fallback source only: the XMP sidecar and the lrcat catalog win; this fills
/// in a bare RAF with no companion metadata. A structural surprise yields
/// `None`, never a panic.
pub fn read_raf_film_simulation(path: &Path) -> Option<FilmSimulation> {
    match read_film_simulation_inner(path) {
        Ok(Some(sim)) => {
            tracing::debug!("RAF FilmSimulation for {}: {:?}", path.display(), sim);
            Some(sim)
        }
        Ok(None) => None,
        Err(err) => {
            tracing::debug!(
                "RAF FilmSimulation read failed for {}: {}",
                path.display(),
                err
            );
            None
        }
    }
}

// FilmMode (0x1401) and Saturation (0x1003) live in the Fujifilm EXIF
// MakerNote — a self-contained little-endian mini-TIFF that opens with the
// 8-byte "FUJIFILM" tag, carried inside the RAF preview JPEG's EXIF (offset
// 84/88 in the RAF header point at that JPEG). The native reader walks the
// JPEG/APP1/EXIF and returns the raw MakerNote blob without descending into
// the vendor IFD, so that sub-IFD is parsed by hand below.
fn read_film_simulation_inner(path: &Path) -> Result<Option<FilmSimulation>, String> {
    let mut file = File::open(path).map_err(|err| err.to_string())?;
    let mut signature = [0u8; 16];
    file.read_exact(&mut signature)
        .map_err(|err| err.to_string())?;
    if &signature != RAF_SIGNATURE {
        let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
        if !matches!(
            extension.to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "tif" | "tiff"
        ) {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(0))
            .map_err(|err| err.to_string())?;
        // Provenance only: never read a full rendered TIFF to find a MakerNote.
        let mut header = Vec::new();
        file.take(256 * 1024)
            .read_to_end(&mut header)
            .map_err(|err| err.to_string())?;
        let exif = exif_native::parse_container(&header).map_err(|err| err.to_string())?;
        return Ok(exif
            .get(tag::MAKER_NOTE)
            .and_then(|field| match &field.value {
                Value::Undefined(bytes, _) => parse_fuji_makernote(bytes, path),
                _ => None,
            }));
    }

    let jpeg_offset = u64::from(read_u32_be_at(&mut file, RAF_JPEG_OFFSET_PTR)?);
    let jpeg_length = read_u32_be_at(&mut file, RAF_JPEG_LENGTH_PTR)? as usize;
    if jpeg_length == 0 {
        return Ok(None);
    }
    let mut jpeg = vec![0u8; jpeg_length];
    file.seek(SeekFrom::Start(jpeg_offset))
        .map_err(|err| err.to_string())?;
    file.read_exact(&mut jpeg).map_err(|err| err.to_string())?;

    let exif = exif_native::parse_container(&jpeg).map_err(|err| err.to_string())?;
    let makernote = match exif.get(tag::MAKER_NOTE).map(|f| &f.value) {
        Some(Value::Undefined(bytes, _)) => bytes,
        _ => return Ok(None),
    };
    Ok(parse_fuji_makernote(makernote, path))
}

fn parse_fuji_makernote(blob: &[u8], path: &Path) -> Option<FilmSimulation> {
    if blob.len() < 12 || &blob[0..8] != FUJI_MAKERNOTE_SIGNATURE {
        return None;
    }
    let ifd_offset = u32::from_le_bytes(blob[8..12].try_into().ok()?) as usize;
    crate::exif_native::makernote::validate_ifd(blob, ifd_offset)?;
    let film_mode = read_ifd_short(blob, ifd_offset, TAG_FILM_MODE);
    let saturation = read_ifd_short(blob, ifd_offset, TAG_SATURATION);
    map_film_simulation(film_mode, saturation, path)
}

// Both vendor readers use the same bounded IFD lookup; Fuji's SHORT is inline.
fn read_ifd_short(blob: &[u8], ifd_offset: usize, want_tag: u16) -> Option<u16> {
    let mut reader = Cursor::new(blob);
    let slot = crate::exif_native::makernote::find_entry(
        &mut reader,
        0..blob.len() as u64,
        ifd_offset as u64,
        true,
        want_tag,
        3,
        1,
    )?;
    Some(u16::from_le_bytes([slot[0], slot[1]]))
}

fn map_film_simulation(
    film_mode: Option<u16>,
    saturation: Option<u16>,
    path: &Path,
) -> Option<FilmSimulation> {
    if let Some(bw) = saturation.and_then(film_simulation_from_saturation) {
        return Some(bw);
    }
    if let Some(sim) = film_mode.and_then(film_simulation_from_film_mode) {
        return Some(sim);
    }
    // A valid Fuji MakerNote whose FilmMode/Saturation code is unmapped or
    // absent (an older body outside the tables): Provia, Fuji's base look,
    // rather than None, so a bare RAF keeps a film simulation. XMP and the
    // catalog still override it.
    tracing::debug!(
        "RAF film-sim unresolved (FilmMode {:?}, Saturation {:?}) in {} — fallback Provia",
        film_mode,
        saturation,
        path.display()
    );
    Some(FilmSimulation::Provia)
}

// Value→enum tables ported as DATA from ExifTool `Image::ExifTool::FujiFilm`
// (FilmMode 0x1401 + Saturation 0x1003 PrintConv). ExifTool is licensed under
// the Perl Artistic License / GPL-1.0-or-later; folding its numeric lookup
// tables into this AGPL-3.0 project is one-way license-compatible.
fn film_simulation_from_film_mode(mode: u16) -> Option<FilmSimulation> {
    use FilmSimulation::*;
    Some(match mode {
        0x000 => Provia,
        0x120 => Astia,
        0x200 | 0x400 => Velvia,
        0x500 => ProNegStd,
        0x501 => ProNegHi,
        0x600 => ClassicChrome,
        0x700 => Eterna,
        0x800 => ClassicNeg,
        0x900 => EternaBleachBypass,
        0xa00 => NostalgicNeg,
        0xb00 => RealaAce,
        _ => return None,
    })
}

fn film_simulation_from_saturation(saturation: u16) -> Option<FilmSimulation> {
    use FilmSimulation::*;
    Some(match saturation {
        0x300 => Monochrome,
        0x301 => MonochromeRed,
        0x302 => MonochromeYellow,
        0x303 => MonochromeGreen,
        0x310 => Sepia,
        0x500 => Acros,
        0x501 => AcrosRed,
        0x502 => AcrosYellow,
        0x503 => AcrosGreen,
        _ => return None,
    })
}

fn read_u32_be_at(file: &mut File, position: u64) -> Result<u32, String> {
    file.seek(SeekFrom::Start(position))
        .map_err(|err| err.to_string())?;
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf).map_err(|err| err.to_string())?;
    Ok(u32::from_be_bytes(buf))
}

#[cfg(test)]
#[path = "raf_film_simulation_tests.rs"]
mod tests;
