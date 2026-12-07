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
// Pack same-position CFA samples into smooth RGB planes before JPEG XL.
// The sparse corrections bound sensor error and retain clipped highlights.
use crate::denoise_plane_codec::{DomainMap, EncodedPayload, validate_image};
use crate::denoise_plane_jxl::{self, JxlSettings};
use crate::pipeline::LinearImage;

const MAGIC: &[u8; 4] = b"RJS1";
const MAX_ERROR: f32 = 0.005;
const SETTINGS: JxlSettings = JxlSettings {
    distance: 0.2,
    ..JxlSettings::DEFAULT
};

fn layout(width: usize, height: usize, period: usize) -> Result<(usize, usize, usize), String> {
    let tile_width = width.div_ceil(period);
    let tile_height = height.div_ceil(period);
    let strips = (period * period).div_ceil(3);
    tile_width
        .checked_mul(tile_height)
        .and_then(|n| n.checked_mul(strips))
        .ok_or_else(|| "sensor JPEG XL dimensions overflow".to_string())?;
    Ok((tile_width, tile_height, strips))
}

fn packed_index(
    x: usize,
    y: usize,
    tile_width: usize,
    tile_height: usize,
    period: usize,
) -> (usize, usize) {
    let position = y % period * period + x % period;
    (
        (position / 3 * tile_height + y / period) * tile_width + x / period,
        position % 3,
    )
}

pub(crate) fn encode(image: &LinearImage, period: usize) -> Result<EncodedPayload, String> {
    validate_image(image)?;
    if image.pixels.iter().any(|p| p[1] != 0.0 || p[2] != 0.0) {
        return Err("sensor JPEG XL requires a single-channel mosaic".into());
    }
    let (width, height) = (image.width as usize, image.height as usize);
    let (tile_width, tile_height, strips) = layout(width, height, period)?;
    let packed_width = u32::try_from(tile_width).map_err(|_| "sensor JPEG XL width overflow")?;
    let packed_height =
        u32::try_from(tile_height * strips).map_err(|_| "sensor JPEG XL height overflow")?;
    let mut packed = LinearImage {
        width: packed_width,
        height: packed_height,
        pixels: vec![[0.0; 3]; tile_width * tile_height * strips],
    };
    for strip in 0..strips {
        for ty in 0..tile_height {
            for tx in 0..tile_width {
                let pixel = &mut packed.pixels[(strip * tile_height + ty) * tile_width + tx];
                for (channel, value) in pixel.iter_mut().enumerate() {
                    let position = (strip * 3 + channel).min(period * period - 1);
                    let x = (tx * period + position % period).min(width - 1);
                    let y = (ty * period + position / period).min(height - 1);
                    *value = image.pixels[y * width + x][0];
                }
            }
        }
    }

    let jxl = denoise_plane_jxl::encode(&packed, SETTINGS)?;
    drop(packed);
    let decoded = denoise_plane_jxl::decode(&jxl.bytes, tile_width, tile_height * strips, jxl.map)?;
    let mut corrections = Vec::new();
    for (index, source) in image.pixels.iter().enumerate() {
        let x = index % width;
        let y = index / width;
        let (packed_index, channel) = packed_index(x, y, tile_width, tile_height, period);
        let restored = decoded.pixels[packed_index][channel];
        if !restored.is_finite() || (source[0] - restored).abs() > MAX_ERROR || source[0] >= 1.0 {
            let index = u32::try_from(index).map_err(|_| "sensor JPEG XL index overflow")?;
            corrections.extend_from_slice(&index.to_le_bytes());
            corrections.extend_from_slice(&source[0].to_le_bytes());
        }
    }
    let jxl_len = u32::try_from(jxl.bytes.len()).map_err(|_| "sensor JPEG XL payload too large")?;
    let count = u32::try_from(corrections.len() / 8).map_err(|_| "too many sensor corrections")?;
    let mut bytes = Vec::with_capacity(12 + jxl.bytes.len() + corrections.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&jxl_len.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&jxl.bytes);
    bytes.extend_from_slice(&corrections);
    Ok(EncodedPayload {
        bytes,
        map: jxl.map,
    })
}

pub(crate) fn decode(
    bytes: &[u8],
    width: u32,
    height: u32,
    period: usize,
    map: DomainMap,
) -> Result<LinearImage, String> {
    if bytes.len() < 12 || &bytes[..4] != MAGIC {
        return Err("sensor JPEG XL payload is truncated or unrecognized".into());
    }
    let jxl_len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or("sensor JPEG XL dimensions overflow")?;
    if count > pixels
        || 12usize
            .checked_add(jxl_len)
            .and_then(|n| count.checked_mul(8).and_then(|size| n.checked_add(size)))
            != Some(bytes.len())
    {
        return Err("sensor JPEG XL correction table has the wrong length".into());
    }
    let (tile_width, tile_height, strips) = layout(width as usize, height as usize, period)?;
    let packed = denoise_plane_jxl::decode(
        &bytes[12..12 + jxl_len],
        tile_width,
        tile_height * strips,
        map,
    )?;
    let mut image = LinearImage {
        width,
        height,
        pixels: (0..pixels)
            .map(|index| {
                let (packed_index, channel) = packed_index(
                    index % width as usize,
                    index / width as usize,
                    tile_width,
                    tile_height,
                    period,
                );
                [packed.pixels[packed_index][channel], 0.0, 0.0]
            })
            .collect(),
    };
    let mut previous = None;
    for entry in bytes[12 + jxl_len..].as_chunks::<8>().0 {
        let index = u32::from_le_bytes(entry[..4].try_into().unwrap()) as usize;
        let value = f32::from_le_bytes(entry[4..].try_into().unwrap());
        if index >= pixels || previous.is_some_and(|last| index <= last) || !value.is_finite() {
            return Err("sensor JPEG XL correction table is invalid".into());
        }
        image.pixels[index][0] = value;
        previous = Some(index);
    }
    Ok(image)
}
