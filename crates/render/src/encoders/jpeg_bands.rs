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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Parallel JPEG entropy coding: horizontal bands encoded by the same `image`
// encoder on separate threads, stitched into one baseline JPEG with restart
// markers (DRI + RSTn, ITU-T T.81 §B.2.4.4), which reset the DC predictor and
// byte-align the stream so each band decodes on its own.
//
// Pixels are unchanged: the quantised coefficients are the single-shot ones,
// only entropy coding is split. Colour, ICC, EXIF and XMP are untouched; band
// 0's header is the file's.
//
// Bands cut on 16-row boundaries (the tallest MCU, 4:2:0); a cut inside an MCU
// would encode edge-extended pixels. All bands but the last have the same MCU
// count, as one restart interval requires.
//
// The stitch needs identical quantisation and Huffman tables in every band;
// `tables_agree` checks it per export and falls back to the single-shot encode.

use rayon::prelude::*;

use image::ImageEncoder;
use image::codecs::jpeg::{JpegEncoder, PixelDensity};

use crate::{PhysicalResolutionDpi, RenderError, Result};

/// Cut lines land on a multiple of this: the tallest MCU (4:2:0) is 16 rows.
const BAND_ROW_ALIGN: u32 = 16;

/// Under this many rows per band the split is not worth its own stream.
const MIN_BAND_ROWS: u32 = 128;

struct JpegOptions<'a> {
    quality: u8,
    icc: &'a [u8],
    exif: Option<Vec<u8>>,
    resolution_dpi: PhysicalResolutionDpi,
}

pub(super) fn encode(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    icc: &[u8],
    exif: Option<Vec<u8>>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<Vec<u8>> {
    let options = JpegOptions {
        quality,
        icc,
        exif,
        resolution_dpi,
    };
    encode_cuts(rgb, width, height, &options, &plan(width, height))
}

fn encode_cuts(
    rgb: &[u8],
    width: u32,
    height: u32,
    options: &JpegOptions<'_>,
    cuts: &[(u32, u32)],
) -> Result<Vec<u8>> {
    if cuts.len() < 2 {
        return encode_single(rgb, width, height, options);
    }
    let stride = width as usize * 3;
    let parts = cuts
        .par_iter()
        .enumerate()
        .map(|(index, &(y0, y1))| {
            let rows = &rgb[y0 as usize * stride..y1 as usize * stride];
            if index == 0 {
                encode_single(rows, width, y1 - y0, options)
            } else {
                encode_plain(rows, width, y1 - y0, options.quality)
            }
        })
        .collect::<Result<Vec<Vec<u8>>>>()?;

    if !tables_agree(&parts) {
        return encode_single(rgb, width, height, options);
    }
    let band_rows = cuts[0].1 - cuts[0].0;
    stitch(&parts, width, height, band_rows)
        .map_or_else(|| encode_single(rgb, width, height, options), Ok)
}

/// `(y0, y1)` of every band. One band means "encode it in one shot".
fn plan(width: u32, height: u32) -> Vec<(u32, u32)> {
    let threads = rayon::current_num_threads().max(1) as u32;
    let rows = (height / threads).next_multiple_of(BAND_ROW_ALIGN);
    if width == 0 || height == 0 || threads < 2 || rows < MIN_BAND_ROWS || rows >= height {
        return vec![(0, height)];
    }
    (0..height)
        .step_by(rows as usize)
        .map(|y0| (y0, (y0 + rows).min(height)))
        .collect()
}

fn encode_single(
    rgb: &[u8],
    width: u32,
    height: u32,
    options: &JpegOptions<'_>,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, options.quality);
    encoder.set_pixel_density(PixelDensity::dpi(options.resolution_dpi.get()));
    encoder
        .set_icc_profile(options.icc.to_vec())
        .map_err(|e| RenderError::Encode(format!("jpeg icc: {e}")))?;
    if let Some(exif) = options.exif.clone() {
        encoder
            .set_exif_metadata(exif)
            .map_err(|e| RenderError::Encode(format!("jpeg exif: {e}")))?;
    }
    encoder
        .write_image(rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| RenderError::Encode(format!("jpeg: {e}")))?;
    Ok(out)
}

fn encode_plain(rgb: &[u8], width: u32, height: u32, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| RenderError::Encode(format!("jpeg band: {e}")))?;
    Ok(out)
}

fn stitch(parts: &[Vec<u8>], width: u32, height: u32, band_rows: u32) -> Option<Vec<u8>> {
    let head = parts.first()?;
    let sof = marker(head, &[0xC0, 0xC1])?;
    let sos = marker(head, &[0xDA])?;
    let sos_end = sos + 2 + segment_len(head, sos)?;
    let (h_samp, v_samp) = sampling(head, sof)?;
    let mcu_cols = width.div_ceil(8 * h_samp as u32);
    let restart = mcu_cols * (band_rows / (8 * v_samp as u32));
    if restart == 0 || restart > u16::MAX as u32 {
        return None;
    }

    let mut out = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    out.extend_from_slice(&head[..sos]);
    out.extend_from_slice(&[0xFF, 0xDD, 0x00, 0x04, (restart >> 8) as u8, restart as u8]);
    out.extend_from_slice(&head[sos..sos_end]);
    // Band 0's SOF describes band 0; the frame is the whole image.
    out[sof + 5] = (height >> 8) as u8;
    out[sof + 6] = height as u8;

    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.extend_from_slice(&[0xFF, 0xD0 + ((index as u8 - 1) % 8)]);
        }
        let start =
            marker(part, &[0xDA]).map(|sos| sos + 2 + segment_len(part, sos).unwrap_or(0))?;
        let end = part.len().checked_sub(2)?;
        if end < start || part[end] != 0xFF || part[end + 1] != 0xD9 {
            return None;
        }
        out.extend_from_slice(&part[start..end]);
    }
    out.extend_from_slice(&[0xFF, 0xD9]);
    Some(out)
}

/// Offset of the first marker in `wanted`, walking the segment chain (so a
/// 0xFF byte inside entropy data is never mistaken for one).
fn marker(jpeg: &[u8], wanted: &[u8]) -> Option<usize> {
    let mut i = 2;
    while i + 4 <= jpeg.len() {
        let code = *jpeg.get(i + 1)?;
        if jpeg[i] != 0xFF {
            return None;
        }
        if wanted.contains(&code) {
            return Some(i);
        }
        if code == 0xDA {
            return None;
        }
        i += 2 + segment_len(jpeg, i)?;
    }
    None
}

fn segment_len(jpeg: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]) as usize)
}

/// Luma sampling factors, from `SOF: len(2) prec(1) h(2) w(2) ncomp(1) |
/// id(1) HV(1) tq(1)`.
fn sampling(jpeg: &[u8], sof: usize) -> Option<(u8, u8)> {
    let hv = *jpeg.get(sof + 11)?;
    let (h, v) = (hv >> 4, hv & 0x0F);
    (h > 0 && v > 0).then_some((h, v))
}

/// Every band must have coded against the same tables, or the stitched stream
/// decodes to garbage: compare the quantisation and Huffman segments.
fn tables_agree(parts: &[Vec<u8>]) -> bool {
    let Some(reference) = parts.first().map(|p| tables(p)) else {
        return false;
    };
    !reference.is_empty() && parts[1..].iter().all(|part| tables(part) == reference)
}

fn tables(jpeg: &[u8]) -> Vec<u8> {
    let mut collected = Vec::new();
    let mut i = 2;
    while i + 4 <= jpeg.len() && jpeg[i] == 0xFF {
        let code = jpeg[i + 1];
        let Some(len) = segment_len(jpeg, i) else {
            break;
        };
        if code == 0xDB || code == 0xC4 {
            collected.extend_from_slice(&jpeg[i..i + 2 + len]);
        }
        if code == 0xC0 || code == 0xC1 {
            // Component spec only: the height differs between bands by design.
            collected.extend_from_slice(&jpeg[i + 9..i + 2 + len]);
        }
        if code == 0xDA {
            break;
        }
        i += 2 + len;
    }
    collected
}

#[cfg(test)]
#[path = "jpeg_bands_tests.rs"]
mod tests;
