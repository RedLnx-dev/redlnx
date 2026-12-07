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

const RAF_SIGNATURE: &[u8; 8] = b"FUJIFILM";
const RAF_TAGS_PTR_OFFSET: u64 = 92;
const RAW_EXPOSURE_BIAS_TAG: u16 = 0x9650;
const MAX_RAF_TAGS: u32 = 4000;

pub(crate) fn read_raw_exposure_bias_ev(path: &Path) -> Option<f32> {
    match read_raw_exposure_bias_ev_inner(path) {
        Ok(Some(ev)) => {
            tracing::debug!("RAF RawExposureBias for {}: {:.3} EV", path.display(), ev);
            Some(ev)
        }
        Ok(None) => {
            tracing::debug!("RAF RawExposureBias tag absent in {}", path.display());
            None
        }
        Err(err) => {
            tracing::debug!(
                "RAF RawExposureBias read failed for {}: {}",
                path.display(),
                err
            );
            None
        }
    }
}

fn read_raw_exposure_bias_ev_inner(path: &Path) -> Result<Option<f32>, String> {
    let mut file = File::open(path).map_err(|err| err.to_string())?;
    let mut signature = [0u8; 8];
    file.read_exact(&mut signature)
        .map_err(|err| err.to_string())?;
    if &signature != RAF_SIGNATURE {
        return read_dng_private_raf_bias(path);
    }

    file.seek(SeekFrom::Start(RAF_TAGS_PTR_OFFSET))
        .map_err(|err| err.to_string())?;
    let tags_offset = read_u32_be(&mut file)? as u64;
    file.seek(SeekFrom::Start(tags_offset))
        .map_err(|err| err.to_string())?;
    read_exposure_bias_tag(&mut file)
}

/// A DNG converted from a RAF by another converter (an enhance or denoise pass) keeps
/// the RAF tag directory in its `DNGPrivateData` block "RAF ": "MM", u32 header
/// length, header copy, u32 directory length, then the directory a RAF points to
/// at offset 92. DNGs without that block (DxO) carry no bias.
fn read_dng_private_raf_bias(path: &Path) -> Result<Option<f32>, String> {
    let source = rawler::rawsource::RawSource::new(path).map_err(|err| err.to_string())?;
    let decoder = rawler::get_decoder(&source).map_err(|err| err.to_string())?;
    let Some(ifd) = decoder
        .ifd(rawler::decoders::WellKnownIFD::Root)
        .map_err(|err| err.to_string())?
    else {
        return Ok(None);
    };
    let Some(entry) = ifd.get_entry(rawler::tags::DngTag::DNGPrivateData) else {
        return Ok(None);
    };
    let (rawler::formats::tiff::Value::Byte(data) | rawler::formats::tiff::Value::Undefined(data)) =
        &entry.value
    else {
        return Ok(None);
    };
    let Some(mut blocks) = data.strip_prefix(b"Adobe\0") else {
        return Ok(None);
    };
    while let [a, b, c, d, e, f, g, h, rest @ ..] = blocks {
        let size = u32::from_be_bytes([*e, *f, *g, *h]) as usize;
        let body = rest.get(..size).ok_or("truncated DNGPrivateData block")?;
        if [*a, *b, *c, *d] == *b"RAF " {
            let mut reader = Cursor::new(body);
            if read_u16_be(&mut reader)? != u16::from_be_bytes(*b"MM") {
                return Ok(None);
            }
            let header_len = read_u32_be(&mut reader)?;
            reader
                .seek(SeekFrom::Current(i64::from(header_len) + 4))
                .map_err(|err| err.to_string())?;
            return read_exposure_bias_tag(&mut reader);
        }
        blocks = &rest[size..];
    }
    Ok(None)
}

fn read_exposure_bias_tag<R: Read + Seek>(reader: &mut R) -> Result<Option<f32>, String> {
    let tag_count = read_u32_be(reader)?;
    if tag_count > MAX_RAF_TAGS {
        return Err(format!("too many RAF tags ({tag_count})"));
    }

    for _ in 0..tag_count {
        let tag = read_u16_be(reader)?;
        let len = read_u16_be(reader)?;
        if tag == RAW_EXPOSURE_BIAS_TAG {
            return read_exposure_bias_value(reader, len);
        }
        reader
            .seek(SeekFrom::Current(i64::from(len)))
            .map_err(|err| err.to_string())?;
    }
    Ok(None)
}

fn read_exposure_bias_value<R: Read>(file: &mut R, len: u16) -> Result<Option<f32>, String> {
    let ev = match len {
        4 => {
            let numerator = read_i16_be(file)?;
            let denominator = read_u16_be(file)?;
            if denominator == 0 {
                return Ok(None);
            }
            numerator as f32 / denominator as f32
        }
        len if len >= 8 => {
            let numerator = read_i32_be(file)?;
            let denominator = read_i32_be(file)?;
            if denominator == 0 {
                return Ok(None);
            }
            numerator as f32 / denominator as f32
        }
        _ => return Ok(None),
    };
    if ev.is_finite() {
        Ok(Some((ev * 10.0).round() / 10.0))
    } else {
        Ok(None)
    }
}

fn read_u16_be<R: Read>(file: &mut R) -> Result<u16, String> {
    let mut buf = [0u8; 2];
    file.read_exact(&mut buf).map_err(|err| err.to_string())?;
    Ok(u16::from_be_bytes(buf))
}

fn read_u32_be<R: Read>(file: &mut R) -> Result<u32, String> {
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf).map_err(|err| err.to_string())?;
    Ok(u32::from_be_bytes(buf))
}

fn read_i16_be<R: Read>(file: &mut R) -> Result<i16, String> {
    let mut buf = [0u8; 2];
    file.read_exact(&mut buf).map_err(|err| err.to_string())?;
    Ok(i16::from_be_bytes(buf))
}

fn read_i32_be<R: Read>(file: &mut R) -> Result<i32, String> {
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf).map_err(|err| err.to_string())?;
    Ok(i32::from_be_bytes(buf))
}

#[cfg(test)]
#[path = "raf_exposure_bias_tests.rs"]
mod tests;
