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
// Parallel JPEG encoding on top of libjpeg-turbo (`turbojpeg`): when optimal
// Huffman tables are off, horizontal bands encode on separate threads and
// stitch into one baseline JPEG with restart markers (DRI + RSTn, ITU-T T.81
// §B.2.4.4), resetting the DC predictor and byte-aligning each band.
//
// Pixels are unchanged: the quantised coefficients are the single-shot ones,
// only entropy coding is split. Colour, JFIF DPI, ICC, EXIF and XMP stay
// intact. Optimal Huffman (`optimize = true`) encodes in one shot so the
// image-wide frequency tables are computed once over the whole frame.
//
// Bands cut on 16-row boundaries (the tallest MCU, 4:2:0); a cut inside an MCU
// would encode edge-extended pixels. All bands but the last have the same MCU
// count, as one restart interval requires.
//
// The stitch needs identical quantisation and Huffman tables in every band;
// `tables_agree` checks it per export and falls back to the single-shot encode.

use rayon::prelude::*;

use crate::{PhysicalResolutionDpi, RenderError, Result};

/// Cut lines land on a multiple of this: the tallest MCU (4:2:0) is 16 rows.
const BAND_ROW_ALIGN: u32 = 16;

/// Under this many rows per band the split is not worth its own stream.
const MIN_BAND_ROWS: u32 = 128;

/// Maximum bytes of ICC data carried in one APP2 segment (`65535 - 2 - 14`).
const ICC_MAX_CHUNK: usize = 65_519;

pub(super) struct JpegOptions<'a> {
    pub(super) quality: u8,
    pub(super) subsamp: turbojpeg::Subsamp,
    pub(super) optimize: bool,
    pub(super) icc: &'a [u8],
    pub(super) exif: Option<&'a [u8]>,
    pub(super) resolution_dpi: PhysicalResolutionDpi,
}

pub(super) fn encode(
    rgb: &[u8],
    width: u32,
    height: u32,
    options: &JpegOptions<'_>,
) -> Result<Vec<u8>> {
    let cuts = if options.optimize {
        vec![(0, height)]
    } else {
        plan(width, height)
    };
    encode_cuts(rgb, width, height, options, &cuts)
}

fn encode_cuts(
    rgb: &[u8],
    width: u32,
    height: u32,
    options: &JpegOptions<'_>,
    cuts: &[(u32, u32)],
) -> Result<Vec<u8>> {
    let raw = if cuts.len() < 2 {
        encode_raw(
            rgb,
            width,
            height,
            options.quality,
            options.subsamp,
            options.optimize,
        )?
    } else {
        let stride = width as usize * 3;
        let parts = cuts
            .par_iter()
            .map(|&(y0, y1)| {
                let rows = &rgb[y0 as usize * stride..y1 as usize * stride];
                encode_raw(
                    rows,
                    width,
                    y1 - y0,
                    options.quality,
                    options.subsamp,
                    false,
                )
            })
            .collect::<Result<Vec<Vec<u8>>>>()?;

        if !tables_agree(&parts) {
            encode_raw(
                rgb,
                width,
                height,
                options.quality,
                options.subsamp,
                options.optimize,
            )?
        } else {
            let band_rows = cuts[0].1 - cuts[0].0;
            match stitch(&parts, width, height, band_rows) {
                Some(stitched) => stitched,
                None => encode_raw(
                    rgb,
                    width,
                    height,
                    options.quality,
                    options.subsamp,
                    options.optimize,
                )?,
            }
        }
    };
    wrap_headers(&raw, options)
}

/// `(y0, y1)` of every band. One band means "encode it in one shot".
fn plan(width: u32, height: u32) -> Vec<(u32, u32)> {
    let threads = rayon::current_num_threads().max(1) as u32;
    if width == 0 || height == 0 || threads < 2 {
        return vec![(0, height)];
    }
    // Keep the worst-case 4:4:4 restart interval inside DRI's 16-bit counter
    // so high-MP frames on fewer cores never overflow `stitch` and re-encode.
    let mcu_cols_444 = width.div_ceil(8);
    let max_rows = ((u16::MAX as u32 / mcu_cols_444) * 8) & !(BAND_ROW_ALIGN - 1);
    let rows = (height / threads)
        .next_multiple_of(BAND_ROW_ALIGN)
        .min(max_rows);
    if rows < MIN_BAND_ROWS || rows >= height {
        return vec![(0, height)];
    }
    (0..height)
        .step_by(rows as usize)
        .map(|y0| (y0, (y0 + rows).min(height)))
        .collect()
}

fn encode_raw(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    subsamp: turbojpeg::Subsamp,
    optimize: bool,
) -> Result<Vec<u8>> {
    let width = usize::try_from(width)
        .map_err(|_| RenderError::Encode("jpeg width overflow".to_string()))?;
    let height = usize::try_from(height)
        .map_err(|_| RenderError::Encode("jpeg height overflow".to_string()))?;
    let pitch = width
        .checked_mul(3)
        .ok_or_else(|| RenderError::Encode("jpeg row overflow".to_string()))?;
    let mut compressor =
        turbojpeg::Compressor::new().map_err(|e| RenderError::Encode(format!("jpeg init: {e}")))?;
    compressor
        .set_quality(i32::from(quality.clamp(1, 100)))
        .map_err(|e| RenderError::Encode(format!("jpeg quality: {e}")))?;
    compressor
        .set_subsamp(subsamp)
        .map_err(|e| RenderError::Encode(format!("jpeg subsamp: {e}")))?;
    compressor
        .set_optimize(optimize)
        .map_err(|e| RenderError::Encode(format!("jpeg optimize: {e}")))?;
    compressor
        .compress_to_vec(turbojpeg::Image {
            pixels: rgb,
            width,
            pitch,
            height,
            format: turbojpeg::PixelFormat::RGB,
        })
        .map_err(|e| RenderError::Encode(format!("jpeg: {e}")))
}

/// Patch the JFIF APP0 pixel density and insert EXIF APP1 and ICC APP2
/// segments right after APP0 (per JFIF 1.02).
fn wrap_headers(jpeg: &[u8], options: &JpegOptions<'_>) -> Result<Vec<u8>> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return Err(RenderError::Encode("jpeg stream missing SOI".to_string()));
    }
    let dpi = options.resolution_dpi.get().to_be_bytes();
    let has_jfif = jpeg.len() >= 20
        && jpeg[2] == 0xFF
        && jpeg[3] == 0xE0
        && jpeg[4] == 0x00
        && jpeg[5] == 0x10
        && &jpeg[6..11] == b"JFIF\0";
    let body_start = if has_jfif { 20 } else { 2 };

    let exif_extra = options
        .exif
        .map_or(0, |e| if e.is_empty() { 0 } else { 10 + e.len() });
    let icc_chunks = if options.icc.is_empty() {
        0
    } else {
        options.icc.len().div_ceil(ICC_MAX_CHUNK)
    };
    if icc_chunks > usize::from(u8::MAX) {
        return Err(RenderError::Encode(
            "jpeg icc: profile too large".to_string(),
        ));
    }
    let icc_extra = options.icc.len() + icc_chunks * 18;
    let mut out = Vec::with_capacity(jpeg.len() + 18 + exif_extra + icc_extra);

    if has_jfif {
        out.extend_from_slice(&jpeg[..20]);
        out[13] = 1; // dots per inch
        out[14..16].copy_from_slice(&dpi);
        out[16..18].copy_from_slice(&dpi);
    } else {
        out.extend_from_slice(&[
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x01,
            dpi[0], dpi[1], dpi[0], dpi[1], 0x00, 0x00,
        ]);
    }

    if let Some(exif) = options.exif.filter(|e| !e.is_empty()) {
        let len = u16::try_from(2 + 6 + exif.len())
            .map_err(|_| RenderError::Encode("jpeg exif: payload exceeds 64 KB".to_string()))?;
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(b"Exif\0\0");
        out.extend_from_slice(exif);
    }

    if icc_chunks > 0 {
        let total = icc_chunks as u8;
        for (idx, chunk) in options.icc.chunks(ICC_MAX_CHUNK).enumerate() {
            let len = (2 + 14 + chunk.len()) as u16;
            out.extend_from_slice(&[0xFF, 0xE2]);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(b"ICC_PROFILE\0");
            out.push((idx + 1) as u8);
            out.push(total);
            out.extend_from_slice(chunk);
        }
    }

    out.extend_from_slice(&jpeg[body_start..]);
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
