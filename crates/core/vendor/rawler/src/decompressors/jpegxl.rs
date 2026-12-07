// SPDX-License-Identifier: LGPL-2.1
// Copyright 2025 Daniel Vogelbacher <daniel@chaospixel.com>

//! JPEG-XL decompressor for DNG strips and tiles.

use jxl::api::{Endianness, Event, JxlColorType, JxlDataFormat, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlPixelFormat};
use zerocopy::IntoBytes;

use crate::decompressors::{Decompressor, LineIteratorMut};

/// Decompressor for JPEG-XL compressed DNG image data.
pub struct JpegXLDecompressor {
  /// Bits per sample as declared in the TIFF IFD (not the JXL stream).
  bps: u32,
}

impl JpegXLDecompressor {
  /// Creates a new `JpegXLDecompressor` for the given TIFF bits-per-sample.
  pub fn new(bps: u32) -> Self {
    Self { bps }
  }
}

impl<'a> Decompressor<'a, u16> for JpegXLDecompressor {
  /// Decodes a JPEG-XL buffer into `u16` pixel lines.
  ///
  /// Samples are written at the TIFF bit depth, skipping the first
  /// `skip_rows` rows. A codestream smaller than the lines (an edge tile)
  /// fills only its own area.
  fn decompress(&self, src: &[u8], skip_rows: usize, lines: impl LineIteratorMut<'a, u16>, _line_width: usize) -> std::result::Result<(), String> {
    let failed = |err: jxl::error::Error| format!("Failed to decode JPEG-XL image: {:?}", err);
    let bit_depth = u8::try_from(self.bps)
      .ok()
      .filter(|bits| (1..=16).contains(bits))
      .ok_or_else(|| format!("JPEG-XL bit-depth {} not supported", self.bps))?;
    let mut options = JxlDecoderOptions::default();
    options.adjust_orientation = false;
    let mut decoder = JxlDecoder::new(options);
    let mut input = src;
    loop {
      match decoder.process(&mut input, None, None).map_err(failed)? {
        Event::BasicInfo => break,
        Event::NeedMoreInput { .. } => return Err("Truncated JPEG-XL image".into()),
        _ => {}
      }
    }
    let info = decoder.basic_info().ok_or("JPEG-XL image without basic info")?;
    let (width, height) = info.size;
    let extra_channels = info.extra_channels.len();
    let channels = decoder.embedded_color_profile().ok_or("JPEG-XL image without color profile")?.channels();
    decoder
      .set_pixel_format(JxlPixelFormat {
        color_type: if channels == 1 { JxlColorType::Grayscale } else { JxlColorType::Rgb },
        color_data_format: Some(JxlDataFormat::U16 {
          endianness: Endianness::native(),
          bit_depth,
        }),
        extra_channel_format: vec![None; extra_channels],
      })
      .map_err(failed)?;

    let row_len = width * channels;
    let mut pixels = vec![0_u16; row_len * height];
    {
      let mut buffers = [JxlOutputBuffer::new(pixels.as_mut_bytes(), height, row_len * 2)];
      loop {
        match decoder.process(&mut input, Some(&mut buffers), None).map_err(failed)? {
          Event::FrameComplete { .. } | Event::Complete => break,
          Event::NeedMoreInput { .. } => return Err("Truncated JPEG-XL image".into()),
          _ => {}
        }
      }
    }
    for (line, row) in lines.zip(pixels.chunks_exact(row_len).skip(skip_rows)) {
      if row.len() > line.len() {
        return Err(format!("JPEG-XL rows of {} samples exceed the {} sample lines", row.len(), line.len()));
      }
      line[..row.len()].copy_from_slice(row);
    }
    Ok(())
  }

  fn can_skip_rows(&self) -> bool {
    false
  }
}
