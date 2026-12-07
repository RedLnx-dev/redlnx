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
// Codecs for the persisted AI-denoise plane. Every codec maps the camera-linear
// buffer to a declared fixed point shared by first inference and collateral
// reuse. File identity and placement stay in `denoise_plane`; JPEG XL is kept
// in its own module because its domain transform and native API are independent.

use half::f16;
use rayon::prelude::*;
use std::io::Write;

use crate::pipeline::LinearImage;

const LOSSLESS_ZSTD_LEVEL: i32 = 3;
const QUANTIZED_ZSTD_LEVEL: i32 = 1;
const QUANTIZED_ZSTD_WORKERS: u32 = 4;
const WEBP_QUALITY: f32 = 100.0;

pub use crate::denoise_plane_jxl::{JxlDomain, JxlSettings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum DenoisePlaneCodec {
    LosslessHalf = 1,
    SqrtQuant16 = 2,
    SqrtQuant12 = 3,
    SqrtWebp = 4,
    GuidedHalf = 5,
    GuidedQuarter = 6,
    Jxl = 7,
    LosslessFloat = 8,
    SensorJxlBayer = 9,
    SensorJxlXtrans = 10,
}

impl DenoisePlaneCodec {
    pub const ALL_BENCH: [Self; 6] = [
        Self::SqrtQuant16,
        Self::SqrtQuant12,
        Self::SqrtWebp,
        Self::GuidedHalf,
        Self::GuidedQuarter,
        Self::Jxl,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::LosslessHalf => "lossless-f16-zstd",
            Self::SqrtQuant16 => "A-sqrt-u16-zstd",
            Self::SqrtQuant12 => "A-sqrt-u12-zstd",
            Self::SqrtWebp => "B-sqrt-u8-webp-q100",
            Self::GuidedHalf => "C-guided-half-sqrt-u12",
            Self::GuidedQuarter => "C-guided-quarter-sqrt-u12",
            Self::Jxl => "J-jxl",
            Self::LosslessFloat => "lossless-f32-zstd",
            Self::SensorJxlBayer => "sensor-jxl-bayer",
            Self::SensorJxlXtrans => "sensor-jxl-xtrans",
        }
    }

    pub(crate) fn guide_factor(self) -> Option<usize> {
        match self {
            Self::GuidedHalf => Some(2),
            Self::GuidedQuarter => Some(4),
            _ => None,
        }
    }
}

impl TryFrom<u16> for DenoisePlaneCodec {
    type Error = ();

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::LosslessHalf),
            2 => Ok(Self::SqrtQuant16),
            3 => Ok(Self::SqrtQuant12),
            4 => Ok(Self::SqrtWebp),
            5 => Ok(Self::GuidedHalf),
            6 => Ok(Self::GuidedQuarter),
            7 => Ok(Self::Jxl),
            8 => Ok(Self::LosslessFloat),
            9 => Ok(Self::SensorJxlBayer),
            10 => Ok(Self::SensorJxlXtrans),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct DomainMap {
    pub min: [f32; 3],
    pub span: [f32; 3],
}

impl DomainMap {
    pub const EMPTY: Self = Self {
        min: [0.0; 3],
        span: [0.0; 3],
    };
}

pub(crate) struct EncodedPayload {
    pub bytes: Vec<u8>,
    pub map: DomainMap,
}

pub(crate) fn encode(
    codec: DenoisePlaneCodec,
    image: &LinearImage,
) -> Result<EncodedPayload, String> {
    validate_image(image)?;
    match codec {
        DenoisePlaneCodec::LosslessFloat => Ok(EncodedPayload {
            bytes: zstd::bulk::compress(
                &image
                    .pixels
                    .iter()
                    .flatten()
                    .flat_map(|v| v.to_le_bytes())
                    .collect::<Vec<_>>(),
                LOSSLESS_ZSTD_LEVEL,
            )
            .map_err(|e| format!("compress float denoise plane: {e}"))?,
            map: DomainMap::EMPTY,
        }),
        DenoisePlaneCodec::LosslessHalf => Ok(EncodedPayload {
            bytes: zstd::bulk::compress(&pack_half(image), LOSSLESS_ZSTD_LEVEL)
                .map_err(|error| format!("compress lossless denoise plane: {error}"))?,
            map: DomainMap::EMPTY,
        }),
        DenoisePlaneCodec::SqrtQuant16 => encode_quantized(image, u16::MAX),
        DenoisePlaneCodec::SqrtQuant12 => encode_quantized(image, 4095),
        DenoisePlaneCodec::SqrtWebp => encode_webp(image),
        DenoisePlaneCodec::Jxl => crate::denoise_plane_jxl::encode(image, JxlSettings::DEFAULT),
        DenoisePlaneCodec::SensorJxlBayer => crate::denoise_plane_sensor_jxl::encode(image, 2),
        DenoisePlaneCodec::SensorJxlXtrans => crate::denoise_plane_sensor_jxl::encode(image, 6),
        DenoisePlaneCodec::GuidedHalf | DenoisePlaneCodec::GuidedQuarter => {
            let factor = codec.guide_factor().expect("guided codec has a factor");
            let width = image.width as usize;
            let height = image.height as usize;
            let small_width = width.div_ceil(factor);
            let small_height = height.div_ceil(factor);
            let small = LinearImage {
                width: small_width as u32,
                height: small_height as u32,
                pixels: crate::pipeline::resize_pixels(
                    &image.pixels,
                    width,
                    height,
                    small_width,
                    small_height,
                ),
            };
            encode_quantized(&small, 4095)
        }
    }
}

pub(crate) fn decode(
    codec: DenoisePlaneCodec,
    payload: &[u8],
    width: u32,
    height: u32,
    map: DomainMap,
    guide: Option<&LinearImage>,
) -> Result<LinearImage, String> {
    let factor = codec.guide_factor().unwrap_or(1);
    let stored_width = (width as usize).div_ceil(factor);
    let stored_height = (height as usize).div_ceil(factor);
    let stored_count = stored_width
        .checked_mul(stored_height)
        .ok_or_else(|| "denoise plane dimensions overflow".to_string())?;
    let small = match codec {
        DenoisePlaneCodec::LosslessFloat => {
            let raw =
                zstd::bulk::decompress(payload, stored_count * 12).map_err(|e| e.to_string())?;
            if raw.len() != stored_count * 12 {
                return Err("float denoise plane has the wrong length".into());
            }
            LinearImage {
                width,
                height,
                pixels: raw
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .map(|p| {
                        std::array::from_fn(|c| {
                            f32::from_le_bytes(p[c * 4..c * 4 + 4].try_into().unwrap())
                        })
                    })
                    .collect(),
            }
        }
        DenoisePlaneCodec::LosslessHalf => {
            let raw = zstd::bulk::decompress(payload, stored_count * 6)
                .map_err(|error| format!("decompress lossless denoise plane: {error}"))?;
            if raw.len() != stored_count * 6 {
                return Err("lossless denoise plane has the wrong decoded length".to_string());
            }
            unpack_half(stored_width as u32, stored_height as u32, &raw)
        }
        DenoisePlaneCodec::SqrtQuant16 => {
            decode_quantized(payload, stored_width, stored_height, map, u16::MAX)?
        }
        DenoisePlaneCodec::SqrtQuant12
        | DenoisePlaneCodec::GuidedHalf
        | DenoisePlaneCodec::GuidedQuarter => {
            decode_quantized(payload, stored_width, stored_height, map, 4095)?
        }
        DenoisePlaneCodec::SqrtWebp => decode_webp(payload, stored_width, stored_height, map)?,
        DenoisePlaneCodec::Jxl => {
            crate::denoise_plane_jxl::decode(payload, stored_width, stored_height, map)?
        }
        DenoisePlaneCodec::SensorJxlBayer => {
            crate::denoise_plane_sensor_jxl::decode(payload, width, height, 2, map)?
        }
        DenoisePlaneCodec::SensorJxlXtrans => {
            crate::denoise_plane_sensor_jxl::decode(payload, width, height, 6, map)?
        }
    };
    if factor == 1 {
        return Ok(small);
    }
    reconstruct_guided(small, width, height, factor, map, guide)
}

pub(crate) fn validate_image(image: &LinearImage) -> Result<(), String> {
    let expected = (image.width as usize).saturating_mul(image.height as usize);
    if expected == 0 || image.pixels.len() != expected {
        return Err(format!(
            "denoise plane is {}x{} but carries {} pixels",
            image.width,
            image.height,
            image.pixels.len()
        ));
    }
    if image
        .pixels
        .iter()
        .flatten()
        .any(|value| !value.is_finite())
    {
        return Err("denoise plane contains a non-finite sample".to_string());
    }
    Ok(())
}

pub(crate) fn domain_map(image: &LinearImage) -> DomainMap {
    let (min, max) = image
        .pixels
        .par_iter()
        .fold(
            || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
            |(mut min, mut max), pixel| {
                for channel in 0..3 {
                    min[channel] = min[channel].min(pixel[channel]);
                    max[channel] = max[channel].max(pixel[channel]);
                }
                (min, max)
            },
        )
        .reduce(
            || ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
            |(mut left_min, mut left_max), (right_min, right_max)| {
                for channel in 0..3 {
                    left_min[channel] = left_min[channel].min(right_min[channel]);
                    left_max[channel] = left_max[channel].max(right_max[channel]);
                }
                (left_min, left_max)
            },
        );
    let mut span = [0.0; 3];
    for channel in 0..3 {
        span[channel] = (max[channel] - min[channel]).max(f32::EPSILON);
    }
    DomainMap { min, span }
}

pub(crate) fn quantize(value: f32, map: DomainMap, channel: usize, levels: u16) -> u16 {
    let normalized = ((value - map.min[channel]) / map.span[channel]).clamp(0.0, 1.0);
    (normalized.sqrt() * levels as f32).round() as u16
}

pub(crate) fn dequantize(value: u16, map: DomainMap, channel: usize, levels: u16) -> f32 {
    let normalized = value as f32 / levels as f32;
    map.min[channel] + normalized * normalized * map.span[channel]
}

pub(crate) fn encode_jxl_with_settings(
    image: &LinearImage,
    settings: JxlSettings,
) -> Result<EncodedPayload, String> {
    crate::denoise_plane_jxl::encode(image, settings)
}

fn encode_quantized(image: &LinearImage, levels: u16) -> Result<EncodedPayload, String> {
    let map = domain_map(image);
    let packed = pack_quantized(image, map, levels);
    Ok(EncodedPayload {
        bytes: compress_quantized(&packed)?,
        map,
    })
}

fn compress_quantized(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = zstd::stream::Encoder::new(Vec::new(), QUANTIZED_ZSTD_LEVEL)
        .map_err(|error| format!("initialize quantized denoise compressor: {error}"))?;
    encoder
        .multithread(QUANTIZED_ZSTD_WORKERS)
        .map_err(|error| format!("configure quantized denoise compressor: {error}"))?;
    encoder
        .write_all(raw)
        .map_err(|error| format!("compress quantized denoise plane: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("finish quantized denoise plane: {error}"))
}

fn decode_quantized(
    payload: &[u8],
    width: usize,
    height: usize,
    map: DomainMap,
    levels: u16,
) -> Result<LinearImage, String> {
    let count = width * height;
    let raw = zstd::bulk::decompress(payload, count * 6)
        .map_err(|error| format!("decompress quantized denoise plane: {error}"))?;
    if raw.len() != count * 6 {
        return Err("quantized denoise plane has the wrong decoded length".to_string());
    }
    Ok(unpack_quantized(
        width as u32,
        height as u32,
        &raw,
        map,
        levels,
    ))
}

fn pack_quantized(image: &LinearImage, map: DomainMap, levels: u16) -> Vec<u8> {
    let count = image.pixels.len();
    let width = image.width as usize;
    let mut raw = vec![0u8; count * 6];
    raw.par_chunks_mut(count * 2)
        .enumerate()
        .for_each(|(channel, channel_bytes)| {
            let (low, high) = channel_bytes.split_at_mut(count);
            low.par_chunks_mut(width)
                .zip(high.par_chunks_mut(width))
                .zip(image.pixels.par_chunks(width))
                .for_each(|((low_row, high_row), pixels)| {
                    let mut previous = 0u16;
                    for (column, pixel) in pixels.iter().enumerate() {
                        let word = quantize(pixel[channel], map, channel, levels);
                        let delta = word.wrapping_sub(previous);
                        previous = word;
                        low_row[column] = delta as u8;
                        high_row[column] = (delta >> 8) as u8;
                    }
                });
        });
    raw
}

fn unpack_quantized(
    width: u32,
    height: u32,
    raw: &[u8],
    map: DomainMap,
    levels: u16,
) -> LinearImage {
    let count = width as usize * height as usize;
    let mut pixels = vec![[0.0f32; 3]; count];
    pixels
        .par_chunks_mut(width as usize)
        .enumerate()
        .for_each(|(row, pixels)| {
            let base = row * width as usize;
            for channel in 0..3 {
                let channel_bytes = &raw[channel * count * 2..(channel + 1) * count * 2];
                let (low, high) = channel_bytes.split_at(count);
                let mut word = 0u16;
                for column in 0..width as usize {
                    word = word.wrapping_add(u16::from_le_bytes([
                        low[base + column],
                        high[base + column],
                    ]));
                    pixels[column][channel] = dequantize(word, map, channel, levels);
                }
            }
        });
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn encode_webp(image: &LinearImage) -> Result<EncodedPayload, String> {
    let map = domain_map(image);
    let width = image.width;
    let height = image.height;
    let streams: Result<Vec<Vec<u8>>, String> = (0..3usize)
        .into_par_iter()
        .map(|channel| {
            let mut rgb = vec![0u8; image.pixels.len() * 3];
            rgb.par_chunks_mut(3)
                .zip(image.pixels.par_iter())
                .for_each(|(dst, pixel)| {
                    let value = quantize(pixel[channel], map, channel, u8::MAX as u16) as u8;
                    dst.fill(value);
                });
            let mut config = webp::WebPConfig::new()
                .map_err(|_| "initialize WebP encoder configuration".to_string())?;
            config.quality = WEBP_QUALITY;
            config.method = 3;
            config.thread_level = 1;
            config.use_sharp_yuv = 1;
            webp::Encoder::from_rgb(&rgb, width, height)
                .encode_advanced(&config)
                .map(|memory| memory.to_vec())
                .map_err(|error| format!("encode WebP denoise channel: {error:?}"))
        })
        .collect();
    let bytes = join_streams(streams?)?;
    Ok(EncodedPayload { bytes, map })
}

fn decode_webp(
    payload: &[u8],
    width: usize,
    height: usize,
    map: DomainMap,
) -> Result<LinearImage, String> {
    let streams = split_streams(payload)?;
    let channels: Result<Vec<Vec<f32>>, String> = streams
        .into_par_iter()
        .enumerate()
        .map(|(channel, stream)| {
            let decoded = webp::Decoder::new(stream)
                .decode()
                .ok_or_else(|| "decode WebP denoise channel".to_string())?;
            if decoded.width() as usize != width || decoded.height() as usize != height {
                return Err("WebP denoise channel dimensions do not match header".to_string());
            }
            let stride = if decoded.is_alpha() { 4 } else { 3 };
            Ok(decoded
                .chunks_exact(stride)
                .map(|pixel| dequantize(pixel[0] as u16, map, channel, u8::MAX as u16))
                .collect())
        })
        .collect();
    let channels = channels?;
    let pixels = (0..width * height)
        .into_par_iter()
        .map(|index| [channels[0][index], channels[1][index], channels[2][index]])
        .collect();
    Ok(LinearImage {
        width: width as u32,
        height: height as u32,
        pixels,
    })
}

fn join_streams(streams: Vec<Vec<u8>>) -> Result<Vec<u8>, String> {
    if streams.len() != 3
        || streams
            .iter()
            .any(|stream| stream.len() > u32::MAX as usize)
    {
        return Err("denoise plane requires three 32-bit-sized channel streams".to_string());
    }
    let mut bytes = Vec::with_capacity(12 + streams.iter().map(Vec::len).sum::<usize>());
    for stream in &streams {
        bytes.extend_from_slice(&(stream.len() as u32).to_le_bytes());
    }
    for stream in streams {
        bytes.extend_from_slice(&stream);
    }
    Ok(bytes)
}

fn split_streams(payload: &[u8]) -> Result<Vec<&[u8]>, String> {
    if payload.len() < 12 {
        return Err("denoise plane channel payload is truncated".to_string());
    }
    let lengths = payload[..12]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| u32::from_le_bytes(*bytes) as usize);
    let mut offset = 12usize;
    let mut streams = Vec::with_capacity(3);
    for length in lengths {
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= payload.len())
            .ok_or_else(|| "denoise plane channel length exceeds payload".to_string())?;
        streams.push(&payload[offset..end]);
        offset = end;
    }
    if offset != payload.len() {
        return Err("denoise plane channel payload has trailing bytes".to_string());
    }
    Ok(streams)
}

fn reconstruct_guided(
    small: LinearImage,
    width: u32,
    height: u32,
    factor: usize,
    map: DomainMap,
    guide: Option<&LinearImage>,
) -> Result<LinearImage, String> {
    let guide = guide.ok_or_else(|| "guided denoise plane requires the noisy input".to_string())?;
    if guide.width != width || guide.height != height {
        return Err("guided denoise plane guide dimensions do not match header".to_string());
    }
    let mut output = LinearImage {
        width,
        height,
        pixels: crate::pipeline::resize_pixels(
            &small.pixels,
            small.width as usize,
            small.height as usize,
            width as usize,
            height as usize,
        ),
    };
    for channel in 0..3 {
        let guide_plane: Vec<f32> = guide
            .pixels
            .par_iter()
            .map(|pixel| pixel[channel])
            .collect();
        let source_plane: Vec<f32> = output
            .pixels
            .par_iter()
            .map(|pixel| pixel[channel])
            .collect();
        let epsilon = (map.span[channel] * 0.0015).powi(2).max(1.0e-10);
        let filtered = crate::filters::guided_filter(
            &guide_plane,
            &source_plane,
            width as usize,
            height as usize,
            (factor * 2) as f32,
            epsilon,
        );
        output
            .pixels
            .par_iter_mut()
            .zip(filtered.par_iter())
            .for_each(|(pixel, value)| pixel[channel] = *value);
    }
    Ok(output)
}

fn pack_half(image: &LinearImage) -> Vec<u8> {
    let count = image.pixels.len();
    let width = image.width as usize;
    let mut raw = vec![0u8; count * 6];
    raw.par_chunks_mut(count * 2)
        .enumerate()
        .for_each(|(channel, channel_bytes)| {
            let (low, high) = channel_bytes.split_at_mut(count);
            for (row_index, row) in image.pixels.chunks(width).enumerate() {
                let base = row_index * width;
                let mut previous = 0u16;
                for (column, pixel) in row.iter().enumerate() {
                    let word = to_sortable(f16::from_f32(pixel[channel]));
                    let delta = word.wrapping_sub(previous);
                    previous = word;
                    low[base + column] = delta as u8;
                    high[base + column] = (delta >> 8) as u8;
                }
            }
        });
    raw
}

fn unpack_half(width: u32, height: u32, raw: &[u8]) -> LinearImage {
    let count = width as usize * height as usize;
    let mut pixels = vec![[0.0f32; 3]; count];
    for channel in 0..3 {
        let channel_bytes = &raw[channel * count * 2..(channel + 1) * count * 2];
        let (low, high) = channel_bytes.split_at(count);
        for row in 0..height as usize {
            let base = row * width as usize;
            let mut word = 0u16;
            for column in 0..width as usize {
                word = word.wrapping_add(u16::from_le_bytes([
                    low[base + column],
                    high[base + column],
                ]));
                pixels[base + column][channel] = from_sortable(word).to_f32();
            }
        }
    }
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn to_sortable(value: f16) -> u16 {
    let bits = value.to_bits();
    if bits & 0x8000 != 0 {
        !bits
    } else {
        bits | 0x8000
    }
}

fn from_sortable(word: u16) -> f16 {
    f16::from_bits(if word & 0x8000 != 0 {
        word & 0x7fff
    } else {
        !word
    })
}
