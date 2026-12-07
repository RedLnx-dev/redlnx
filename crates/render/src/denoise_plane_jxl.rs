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
// JPEG XL representation of the persisted AI-denoise plane. It owns the
// reversible domain map around the pure-Rust codec but not file identity or
// placement. jxl-encoder is AGPL-3.0-only; jxl-oxide is MIT OR Apache-2.0.

use rayon::prelude::*;
use std::io::Cursor;

use crate::denoise_plane_codec::{
    DomainMap, EncodedPayload, dequantize, domain_map, quantize, validate_image,
};
use crate::pipeline::LinearImage;

const PAYLOAD_MAGIC: &[u8; 4] = b"RJXL";
/// One codestream per band of rows, coded in parallel (the encoder is mostly
/// single-core). Layout after magic and domain tag: rows per band and band
/// count (u32 LE), each codestream's length (u32 LE), then codestreams in row
/// order.
const STRIPED_MAGIC: &[u8; 4] = b"RJXS";
/// Rows per band: whole 256-pixel JPEG XL groups, fixed so the bytes do not
/// depend on core count. A one-band plane keeps the single-codestream layout.
const STRIP_ROWS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JxlDomain {
    LinearF32,
    LinearU16,
    SqrtU16,
}

impl JxlDomain {
    pub fn name(self) -> &'static str {
        match self {
            Self::LinearF32 => "linear-f32",
            Self::LinearU16 => "linear-u16",
            Self::SqrtU16 => "sqrt-u16",
        }
    }

    fn tag(self) -> u8 {
        match self {
            Self::LinearF32 => 1,
            Self::LinearU16 => 2,
            Self::SqrtU16 => 3,
        }
    }

    fn from_tag(tag: u8) -> Result<Self, String> {
        match tag {
            1 => Ok(Self::LinearF32),
            2 => Ok(Self::LinearU16),
            3 => Ok(Self::SqrtU16),
            _ => Err(format!("unsupported JPEG XL denoise domain {tag}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JxlSettings {
    pub domain: JxlDomain,
    pub distance: f32,
    pub effort: u8,
}

impl JxlSettings {
    pub const DEFAULT: Self = Self {
        domain: JxlDomain::SqrtU16,
        distance: 0.4,
        effort: 5,
    };

    pub fn name(self) -> String {
        format!(
            "J-jxl-{}-d{}-e{}",
            self.domain.name(),
            compact_float(self.distance),
            self.effort
        )
    }
}

pub(crate) fn encode(image: &LinearImage, settings: JxlSettings) -> Result<EncodedPayload, String> {
    encode_cancellable(image, settings, &|| false)?
        .ok_or_else(|| "unreachable JPEG XL cancellation".to_string())
}

/// Abort checks sit around our packing stages so a queued job can exit before
/// encoding; once the encoder crate starts, it runs to completion.
pub(crate) fn encode_cancellable(
    image: &LinearImage,
    settings: JxlSettings,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<Option<EncodedPayload>, String> {
    if should_abort() {
        return Ok(None);
    }
    validate_image(image)?;
    validate_settings(settings)?;
    let map = domain_map(image);
    if should_abort() {
        return Ok(None);
    }
    let bands = match settings.domain {
        JxlDomain::LinearF32 => {
            let packed = pack_f32(image, map);
            if should_abort() {
                return Ok(None);
            }
            encode_bands(
                bytemuck::cast_slice(&packed),
                image,
                jxl_encoder::PixelLayout::RgbLinearF32,
                settings,
                false,
            )?
        }
        JxlDomain::LinearU16 | JxlDomain::SqrtU16 => {
            let packed = pack_u16(image, map, settings.domain);
            if should_abort() {
                return Ok(None);
            }
            encode_bands(
                bytemuck::cast_slice(&packed),
                image,
                jxl_encoder::PixelLayout::Rgb16,
                settings,
                true,
            )?
        }
    };
    let streams: usize = bands.iter().map(Vec::len).sum();
    let mut bytes = Vec::with_capacity(PAYLOAD_MAGIC.len() + 9 + 4 * bands.len() + streams);
    if let [codestream] = bands.as_slice() {
        bytes.extend_from_slice(PAYLOAD_MAGIC);
        bytes.push(settings.domain.tag());
        bytes.extend_from_slice(codestream);
    } else {
        bytes.extend_from_slice(STRIPED_MAGIC);
        bytes.push(settings.domain.tag());
        bytes.extend_from_slice(&(STRIP_ROWS as u32).to_le_bytes());
        bytes.extend_from_slice(&(bands.len() as u32).to_le_bytes());
        for band in &bands {
            let length = u32::try_from(band.len())
                .map_err(|_| "JPEG XL denoise band exceeds 4 GiB".to_string())?;
            bytes.extend_from_slice(&length.to_le_bytes());
        }
        for band in &bands {
            bytes.extend_from_slice(band);
        }
    }
    Ok(Some(EncodedPayload { bytes, map }))
}

/// One codestream per [`STRIP_ROWS`] rows of the interleaved samples, coded
/// in parallel and returned in row order.
fn encode_bands(
    pixels: &[u8],
    image: &LinearImage,
    layout: jxl_encoder::PixelLayout,
    settings: JxlSettings,
    linear_integer_samples: bool,
) -> Result<Vec<Vec<u8>>, String> {
    let height = image.height as usize;
    let row_bytes = pixels.len() / height.max(1);
    (0..height)
        .step_by(STRIP_ROWS)
        .collect::<Vec<_>>()
        .into_par_iter()
        .map(|top| {
            let rows = STRIP_ROWS.min(height - top);
            encode_codestream(
                &pixels[top * row_bytes..(top + rows) * row_bytes],
                image.width,
                rows as u32,
                layout,
                settings,
                linear_integer_samples,
            )
        })
        .collect()
}

pub(crate) fn decode(
    payload: &[u8],
    width: usize,
    height: usize,
    map: DomainMap,
) -> Result<LinearImage, String> {
    if payload.len() <= PAYLOAD_MAGIC.len() + 1 {
        return Err("JPEG XL denoise payload is truncated or unrecognized".to_string());
    }
    let (magic, rest) = payload.split_at(PAYLOAD_MAGIC.len());
    let domain = JxlDomain::from_tag(rest[0])?;
    let body = &rest[1..];
    width
        .checked_mul(height)
        .ok_or_else(|| "JPEG XL denoise dimensions overflow".to_string())?;
    let pixels = if magic == PAYLOAD_MAGIC {
        decode_band(body, width, height, map, domain)?
    } else if magic == STRIPED_MAGIC {
        split_bands(body, height)?
            .into_par_iter()
            .map(|(codestream, rows)| decode_band(codestream, width, rows, map, domain))
            .collect::<Result<Vec<_>, _>>()?
            .concat()
    } else {
        return Err("JPEG XL denoise payload is truncated or unrecognized".to_string());
    };
    Ok(LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

/// The bands of a striped payload as (codestream, rows), validated against
/// the plane height before any is decoded.
fn split_bands(body: &[u8], height: usize) -> Result<Vec<(&[u8], usize)>, String> {
    let truncated = || "JPEG XL denoise bands are truncated".to_string();
    let word = |at: usize| -> Result<usize, String> {
        let bytes = body.get(at..at + 4).ok_or_else(truncated)?;
        Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")) as usize)
    };
    let (band_rows, count) = (word(0)?, word(4)?);
    if band_rows == 0 || count != height.div_ceil(band_rows) {
        return Err("JPEG XL denoise bands do not match the plane height".to_string());
    }
    let mut offset = 8 + 4 * count;
    let mut bands = Vec::with_capacity(count);
    for index in 0..count {
        let length = word(8 + 4 * index)?;
        let codestream = body.get(offset..offset + length).ok_or_else(truncated)?;
        bands.push((codestream, band_rows.min(height - index * band_rows)));
        offset += length;
    }
    if offset != body.len() {
        return Err("JPEG XL denoise bands leave trailing bytes".to_string());
    }
    Ok(bands)
}

fn decode_band(
    codestream: &[u8],
    width: usize,
    height: usize,
    map: DomainMap,
    domain: JxlDomain,
) -> Result<Vec<[f32; 3]>, String> {
    let mut decoder = jxl_oxide::JxlImage::builder()
        .read(Cursor::new(codestream))
        .map_err(|error| format!("read JPEG XL denoise codestream: {error}"))?;
    decoder.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb_linear(
        jxl_oxide::RenderingIntent::Perceptual,
    ));
    if decoder.width() as usize != width || decoder.height() as usize != height {
        return Err("JPEG XL denoise dimensions do not match header".to_string());
    }
    let render = decoder
        .render_frame(0)
        .map_err(|error| format!("decode JPEG XL denoise plane: {error}"))?;
    if render.orientation() != 1 {
        return Err(format!(
            "JPEG XL denoise plane has unsupported orientation {}",
            render.orientation()
        ));
    }
    let channels = render.color_channels();
    let [red, green, blue] = channels else {
        return Err(format!(
            "JPEG XL denoise plane has {} color channels, expected 3",
            channels.len()
        ));
    };
    let [red, green, blue] = [red, green, blue].map(|channel| {
        let grid = channel
            .as_float()
            .ok_or_else(|| "JPEG XL denoise channel is not floating-point".to_string())?;
        validate_decoded(grid.width(), grid.height(), grid.buf().len(), width, height)?;
        Ok::<_, String>((grid.buf(), grid.width()))
    });
    let decoded = [red?, green?, blue?];
    Ok(match domain {
        JxlDomain::LinearF32 => unpack_f32(decoded, width, height, map),
        JxlDomain::LinearU16 | JxlDomain::SqrtU16 => {
            unpack_u16(decoded, width, height, map, domain)
        }
    })
}

fn encode_codestream(
    pixels: &[u8],
    width: u32,
    height: u32,
    layout: jxl_encoder::PixelLayout,
    settings: JxlSettings,
    linear_integer_samples: bool,
) -> Result<Vec<u8>, String> {
    let config = jxl_encoder::LossyConfig::new(settings.distance)
        .with_effort(settings.effort)
        .with_threads(0);
    let request = config
        .encode_request(width, height, layout)
        .with_color_encoding(jxl_encoder::ColorEncoding::linear_srgb());
    let request = if linear_integer_samples {
        request.with_source_gamma(1.0)
    } else {
        request
    };
    // The registry 0.3.1 exposes with_stop but never polls it; persistence is
    // deferred off the frame path, so a started encode simply finishes.
    match request.encode(pixels) {
        Ok(bytes) => Ok(bytes),
        Err(error) => Err(format!("encode pure-Rust JPEG XL denoise plane: {error}")),
    }
}

fn validate_settings(settings: JxlSettings) -> Result<(), String> {
    if !settings.distance.is_finite() || !(0.0..=15.0).contains(&settings.distance) {
        return Err(format!(
            "JPEG XL distance must be finite and within 0<d<=15, got {}",
            settings.distance
        ));
    }
    if !(1..=10).contains(&settings.effort) {
        return Err(format!(
            "JPEG XL effort must be within 1..=10, got {}",
            settings.effort
        ));
    }
    Ok(())
}

fn validate_decoded(
    decoded_width: usize,
    decoded_height: usize,
    decoded_len: usize,
    width: usize,
    height: usize,
) -> Result<(), String> {
    if decoded_width < width || decoded_height < height {
        return Err("JPEG XL denoise dimensions do not match header".to_string());
    }
    let required = decoded_width
        .checked_mul(decoded_height)
        .ok_or_else(|| "JPEG XL denoise decoded dimensions overflow".to_string())?;
    if decoded_len != required {
        return Err(format!(
            "JPEG XL denoise channel has {decoded_len} samples, expected {required}"
        ));
    }
    Ok(())
}

fn pack_f32(image: &LinearImage, map: DomainMap) -> Vec<f32> {
    image
        .pixels
        .par_iter()
        .flat_map_iter(|pixel| {
            std::array::from_fn::<_, 3, _>(|channel| {
                ((pixel[channel] - map.min[channel]) / map.span[channel]).clamp(0.0, 1.0)
            })
        })
        .collect()
}

fn unpack_f32(
    decoded: [(&[f32], usize); 3],
    width: usize,
    height: usize,
    map: DomainMap,
) -> Vec<[f32; 3]> {
    (0..height)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..width).map(move |x| {
                std::array::from_fn(|channel| {
                    let (samples, stride) = decoded[channel];
                    map.min[channel] + samples[y * stride + x] * map.span[channel]
                })
            })
        })
        .collect()
}

fn pack_u16(image: &LinearImage, map: DomainMap, domain: JxlDomain) -> Vec<u16> {
    image
        .pixels
        .par_iter()
        .flat_map_iter(|pixel| {
            std::array::from_fn::<_, 3, _>(|channel| match domain {
                JxlDomain::LinearU16 => {
                    let normalized =
                        ((pixel[channel] - map.min[channel]) / map.span[channel]).clamp(0.0, 1.0);
                    (normalized * u16::MAX as f32).round() as u16
                }
                JxlDomain::SqrtU16 => quantize(pixel[channel], map, channel, u16::MAX),
                JxlDomain::LinearF32 => unreachable!("u16 JPEG XL domain"),
            })
        })
        .collect()
}

fn unpack_u16(
    decoded: [(&[f32], usize); 3],
    width: usize,
    height: usize,
    map: DomainMap,
    domain: JxlDomain,
) -> Vec<[f32; 3]> {
    (0..height)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..width).map(move |x| {
                std::array::from_fn(|channel| {
                    let (samples, stride) = decoded[channel];
                    let sample =
                        (samples[y * stride + x].clamp(0.0, 1.0) * u16::MAX as f32).round() as u16;
                    match domain {
                        JxlDomain::LinearU16 => {
                            map.min[channel] + sample as f32 / u16::MAX as f32 * map.span[channel]
                        }
                        JxlDomain::SqrtU16 => dequantize(sample, map, channel, u16::MAX),
                        JxlDomain::LinearF32 => unreachable!("u16 JPEG XL domain"),
                    }
                })
            })
        })
        .collect()
}

fn compact_float(value: f32) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}
