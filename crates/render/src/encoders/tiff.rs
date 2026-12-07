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
// TIFF encoders. TIFF16: gamma-encoded RGB in the output profile (sRGB by
// default) for broad compatibility. TIFF32Float: the scene-referred buffer as
// linear f32. Both carry EXIF (IFD0) + XMP + the output ICC profile.

use std::borrow::Cow;
use std::fs::File;
use std::io::{BufWriter, Cursor, Seek, Write};
use std::path::Path;

use rayon::prelude::*;
use tiff::encoder::{
    Compression, DeflateLevel, DirectoryEncoder, Rational, TiffEncoder, TiffKind, TiffKindStandard,
};
use tiff::tags::{
    CompressionMethod, PhotometricInterpretation, Predictor, ResolutionUnit, SampleFormat, Tag,
};

use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::encoders::metadata;
use crate::pipeline::{LinearImage, to_output_u16};
use crate::{ExportMetadata, PhysicalResolutionDpi};
use crate::{RenderError, Result};

/// XMP packet tag. Not a named variant in the `tiff` crate, so written
/// as `Tag::Unknown(700)`.
const TAG_XMP: u16 = 700;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCompression {
    Fast,
    Balanced,
    Best,
    None,
}

/// Default for TIFF16 and TIFF32f: Deflate Fast measured 4.2-5.4x faster than
/// Balanced on 16/24/40 MP real RAWs for +0.3-0.4% file size (lossless). The
/// audit RAM sink (`encoders::encode_to_memory`) shares it so the benchmark
/// cannot drift from the product.
pub const DEFAULT_TIFF_COMPRESSION: AuditCompression = AuditCompression::Fast;

impl AuditCompression {
    fn encoder_compression(self) -> Compression {
        match self {
            Self::Fast => Compression::Deflate(DeflateLevel::Fast),
            Self::Balanced => Compression::Deflate(DeflateLevel::Balanced),
            Self::Best => Compression::Deflate(DeflateLevel::Best),
            Self::None => Compression::Uncompressed,
        }
    }

    fn method(self) -> CompressionMethod {
        match self {
            Self::None => CompressionMethod::None,
            Self::Fast | Self::Balanced | Self::Best => CompressionMethod::Deflate,
        }
    }

    /// One strip as the crate's compressor writes it: a whole zlib stream at
    /// the [`DeflateLevel`] of [`Self::encoder_compression`].
    fn compress(self, bytes: &[u8]) -> std::io::Result<Cow<'_, [u8]>> {
        let level = match self {
            Self::None => return Ok(Cow::Borrowed(bytes)),
            Self::Fast => DeflateLevel::Fast,
            Self::Balanced => DeflateLevel::Balanced,
            Self::Best => DeflateLevel::Best,
        };
        let mut encoder = flate2::write::ZlibEncoder::new(
            Vec::with_capacity(bytes.len() / 2),
            flate2::Compression::new(level as u32),
        );
        encoder.write_all(bytes)?;
        encoder.finish().map(Cow::Owned)
    }
}

/// An RGB image directory laid out like the `tiff` crate's `ImageEncoder` (same
/// tags, strip height, one zlib stream per strip, strips in row order), with
/// strips compressed in parallel: one thread took ~1.4 s on a 40 MP TIFF-16.
struct RgbImage<'a, W: Write + Seek> {
    dir: DirectoryEncoder<'a, W, TiffKindStandard>,
    width: u32,
    rows_per_strip: u32,
    compression: AuditCompression,
}

impl<'a, W: Write + Seek> RgbImage<'a, W> {
    /// The tags `ImageEncoder::new` writes, before any metadata can override
    /// them; `T` is the sample type.
    fn begin<T>(
        encoder: &'a mut TiffEncoder<W>,
        width: u32,
        height: u32,
        compression: AuditCompression,
    ) -> tiff::TiffResult<Self> {
        if width == 0 || height == 0 {
            return Err(tiff::TiffError::FormatError(
                tiff::TiffFormatError::InvalidDimensions(width, height),
            ));
        }
        let row_bytes = u64::from(width) * 3 * std::mem::size_of::<T>() as u64;
        let rows_per_strip = u32::try_from(1_000_000_u64.div_ceil(row_bytes))?;
        let mut dir = encoder.image_directory()?;
        dir.write_tag(Tag::ImageWidth, width)?;
        dir.write_tag(Tag::ImageLength, height)?;
        dir.write_tag(Tag::Compression, compression.method().to_u16())?;
        dir.write_tag(Tag::Predictor, Predictor::None.to_u16())?;
        dir.write_tag(
            Tag::PhotometricInterpretation,
            PhotometricInterpretation::RGB.to_u16(),
        )?;
        dir.write_tag(Tag::RowsPerStrip, rows_per_strip)?;
        dir.write_tag(Tag::SamplesPerPixel, 3_u16)?;
        dir.write_tag(Tag::XResolution, Rational { n: 1, d: 1 })?;
        dir.write_tag(Tag::YResolution, Rational { n: 1, d: 1 })?;
        dir.write_tag(Tag::ResolutionUnit, ResolutionUnit::None)?;
        Ok(Self {
            dir,
            width,
            rows_per_strip,
            compression,
        })
    }

    /// The strips, then the tags `ImageEncoder::finish` writes.
    fn finish<T: bytemuck::Pod + Sync>(
        mut self,
        samples: &[T],
        bits: u16,
        format: SampleFormat,
    ) -> tiff::TiffResult<()> {
        let strip_samples = self.width as usize * 3 * self.rows_per_strip as usize;
        let compression = self.compression;
        let strips = samples
            .par_chunks(strip_samples)
            .map(|strip| compression.compress(bytemuck::cast_slice(strip)))
            .collect::<std::io::Result<Vec<_>>>()?;
        let mut offsets = Vec::with_capacity(strips.len());
        let mut counts = Vec::with_capacity(strips.len());
        for strip in &strips {
            offsets.push(u32::try_from(self.dir.write_data(strip.as_ref())?)?);
            counts.push(u32::try_from(strip.len())?);
        }
        self.dir.write_tag(Tag::BitsPerSample, &[bits; 3][..])?;
        self.dir
            .write_tag(Tag::SampleFormat, &[format.to_u16(); 3][..])?;
        self.dir.write_tag(Tag::StripOffsets, offsets.as_slice())?;
        self.dir
            .write_tag(Tag::StripByteCounts, counts.as_slice())?;
        self.dir.finish()
    }
}

pub fn encode_16bit(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<EncodeTimings> {
    encode_16bit_with_compression(
        image,
        output_path,
        profile,
        export_metadata,
        resolution_dpi,
        DEFAULT_TIFF_COMPRESSION,
    )
}

pub fn encode_16bit_audit(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    let mut timings = encode_16bit_with_compression(
        image,
        output_path,
        profile,
        export_metadata,
        resolution_dpi,
        compression,
    )?;
    timings.dispatch_overhead_us =
        (started.elapsed().as_micros() as u64).saturating_sub(timings.measured_us());
    Ok(timings)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports stream to file in [`encode_16bit`].
pub fn encode_16bit_audit_to_memory(
    image: &LinearImage,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let mut sink = Cursor::new(Vec::new());
    let timings = encode_16bit_into(
        image,
        &mut sink,
        profile,
        export_metadata,
        resolution_dpi,
        compression,
    )?;
    Ok((sink.into_inner(), timings))
}

fn encode_16bit_with_compression(
    image: &LinearImage,
    output_path: &Path,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<EncodeTimings> {
    let file = File::create(output_path)?;
    let mut writer = BufWriter::new(file);
    encode_16bit_into(
        image,
        &mut writer,
        profile,
        export_metadata,
        resolution_dpi,
        compression,
    )
}

fn encode_16bit_into<W: Write + Seek>(
    image: &LinearImage,
    sink: W,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    // sRGB routes to the unchanged sRGB path inside `to_output_u16`, so the
    // default TIFF-16 pixel data stays byte-identical to the legacy output.
    let buffer = to_output_u16(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    {
        let mut encoder = TiffEncoder::new(sink)
            .map_err(|e| RenderError::Encode(format!("tiff16: {e}")))?
            .with_compression(compression.encoder_compression());
        // ICC for wide-gamut output. sRGB stays untagged: the pixels are the legacy
        // bytes and the no-ICC-for-sRGB convention (shared with PNG) holds.
        let icc = (!profile.is_srgb()).then(|| crate::icc::icc_bytes(profile));
        let image = begin_with_metadata::<u16, _>(
            &mut encoder,
            (buffer.width(), buffer.height()),
            compression,
            export_metadata,
            icc.as_deref(),
            resolution_dpi,
            "tiff16",
        )?;
        image
            .finish(buffer.as_raw(), 16, SampleFormat::Uint)
            .map_err(|e| RenderError::Encode(format!("tiff16: {e}")))?;
    }
    Ok(EncodeTimings {
        convert_quantize_us,
        codec_write_us: started.elapsed().as_micros() as u64,
        dispatch_overhead_us: 0,
    })
}

pub fn encode_32bit_float(
    image: &LinearImage,
    output_path: &Path,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<EncodeTimings> {
    let file = File::create(output_path)?;
    let mut writer = BufWriter::new(file);
    encode_32bit_float_into(
        image,
        &mut writer,
        export_metadata,
        resolution_dpi,
        DEFAULT_TIFF_COMPRESSION,
    )
}

/// Audit-only RAM sink for TIFF32f with a selectable Deflate policy. Product
/// exports stream to file with [`DEFAULT_TIFF_COMPRESSION`] in
/// [`encode_32bit_float`].
pub fn encode_32bit_float_audit_to_memory(
    image: &LinearImage,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let mut sink = Cursor::new(Vec::new());
    let timings = encode_32bit_float_into(
        image,
        &mut sink,
        export_metadata,
        resolution_dpi,
        compression,
    )?;
    Ok((sink.into_inner(), timings))
}

fn encode_32bit_float_into<W: Write + Seek>(
    image: &LinearImage,
    sink: W,
    export_metadata: Option<&ExportMetadata>,
    resolution_dpi: PhysicalResolutionDpi,
    compression: AuditCompression,
) -> Result<EncodeTimings> {
    let started = std::time::Instant::now();
    let pixels = to_linear_rgb32f(image);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    {
        let mut encoder = TiffEncoder::new(sink)
            .map_err(|e| RenderError::Encode(format!("tiff32f: {e}")))?
            .with_compression(compression.encoder_compression());
        let image_enc = begin_with_metadata::<f32, _>(
            &mut encoder,
            (image.width, image.height),
            compression,
            export_metadata,
            Some(crate::icc::linear_rec2020_icc().as_slice()),
            resolution_dpi,
            "tiff32f",
        )?;
        image_enc
            .finish(&pixels, 32, SampleFormat::IEEEFP)
            .map_err(|e| RenderError::Encode(format!("tiff32f: {e}")))?;
    }
    Ok(EncodeTimings {
        convert_quantize_us,
        codec_write_us: started.elapsed().as_micros() as u64,
        dispatch_overhead_us: 0,
    })
}

/// Write the Exif or GPS sub-IFD as an unchained directory ahead of the image,
/// returning the offset IFD0 points to. Empty directories are not written.
fn write_exif_sub_ifd<W: Write + Seek>(
    encoder: &mut TiffEncoder<W>,
    fields: Option<&Vec<metadata::ExifField>>,
) -> Result<Option<u32>> {
    let Some(fields) = fields.filter(|fields| !fields.is_empty()) else {
        return Ok(None);
    };
    let mut dir = encoder
        .extra_directory()
        .map_err(|e| RenderError::Encode(format!("tiff exif directory: {e}")))?;
    write_exif_fields(&mut dir, fields)?;
    let offset = dir
        .finish_with_offsets()
        .map_err(|e| RenderError::Encode(format!("tiff exif directory: {e}")))?;
    Ok(Some(offset.offset))
}

fn write_exif_fields<W, K>(
    dir: &mut DirectoryEncoder<'_, W, K>,
    fields: &[metadata::ExifField],
) -> Result<()>
where
    W: std::io::Write + std::io::Seek,
    K: TiffKind,
{
    use metadata::ExifValue;
    for field in fields {
        let tag = Tag::from_u16_exhaustive(field.tag);
        let written = match &field.value {
            ExifValue::Ascii(text) => {
                write_ascii_tag(dir, tag, Some(text))?;
                continue;
            }
            ExifValue::Byte(bytes) => dir.write_tag(tag, bytes.as_slice()),
            ExifValue::Short(value) => dir.write_tag(tag, *value),
            ExifValue::Long(value) => dir.write_tag(tag, *value),
            ExifValue::Rational(values) => {
                let values: Vec<Rational> =
                    values.iter().map(|&(n, d)| Rational { n, d }).collect();
                dir.write_tag(tag, values.as_slice())
            }
        };
        written.map_err(|e| RenderError::Encode(format!("tiff exif tag {tag:?}: {e}")))?;
    }
    Ok(())
}

/// Open the image directory with everything but the pixels: EXIF and GPS
/// sub-IFDs first, then IFD0 with their pointers, the EXIF IFD0 fields, XMP
/// (tag 700), ICC (tag 34675) and resolution. The crate's BTreeMap directory
/// keeps tags in ascending order as the spec requires. Without EXIF the Software
/// stamp still identifies the file.
fn begin_with_metadata<'a, T, W: Write + Seek>(
    encoder: &'a mut TiffEncoder<W>,
    (width, height): (u32, u32),
    compression: AuditCompression,
    export_metadata: Option<&ExportMetadata>,
    icc: Option<&[u8]>,
    resolution_dpi: PhysicalResolutionDpi,
    label: &str,
) -> Result<RgbImage<'a, W>> {
    let fields = metadata::exif_fields(export_metadata);
    let exif_ifd = write_exif_sub_ifd(encoder, fields.as_ref().map(|f| &f.exif))?;
    let gps_ifd = write_exif_sub_ifd(encoder, fields.as_ref().map(|f| &f.gps))?;
    let mut image = RgbImage::begin::<T>(encoder, width, height, compression)
        .map_err(|e| RenderError::Encode(format!("{label}: {e}")))?;
    let dir = &mut image.dir;
    match &fields {
        Some(fields) => write_exif_fields(dir, &fields.ifd0)?,
        None => write_ascii_tag(dir, Tag::Software, Some(&metadata::software()))?,
    }
    if let Some(offset) = exif_ifd {
        dir.write_tag(Tag::ExifDirectory, offset)
            .map_err(|e| RenderError::Encode(format!("tiff exif pointer: {e}")))?;
    }
    if let Some(offset) = gps_ifd {
        dir.write_tag(Tag::GpsDirectory, offset)
            .map_err(|e| RenderError::Encode(format!("tiff gps pointer: {e}")))?;
    }
    if let Some(xmp) = metadata::xmp_packet(export_metadata) {
        dir.write_tag(Tag::from_u16_exhaustive(TAG_XMP), xmp.as_ref())
            .map_err(|e| RenderError::Encode(format!("tiff xmp: {e}")))?;
    }
    if let Some(icc) = icc {
        dir.write_tag(Tag::IccProfile, icc)
            .map_err(|e| RenderError::Encode(format!("tiff icc: {e}")))?;
    }
    write_tiff_resolution(dir, resolution_dpi)?;
    Ok(image)
}

fn write_tiff_resolution<W, K>(
    dir: &mut DirectoryEncoder<'_, W, K>,
    resolution_dpi: PhysicalResolutionDpi,
) -> Result<()>
where
    W: std::io::Write + std::io::Seek,
    K: TiffKind,
{
    let value = Rational {
        n: u32::from(resolution_dpi.get()),
        d: 1,
    };
    dir.write_tag(Tag::XResolution, value.clone())
        .map_err(|e| RenderError::Encode(format!("tiff x resolution: {e}")))?;
    dir.write_tag(Tag::YResolution, value)
        .map_err(|e| RenderError::Encode(format!("tiff y resolution: {e}")))?;
    dir.write_tag(Tag::ResolutionUnit, ResolutionUnit::Inch.to_u16())
        .map_err(|e| RenderError::Encode(format!("tiff resolution unit: {e}")))?;
    Ok(())
}

/// Write a NUL-terminated ASCII tag with non-ASCII bytes dropped; empty values
/// are skipped (the crate's ASCII writer errors on them).
fn write_ascii_tag<W, K>(
    dir: &mut DirectoryEncoder<'_, W, K>,
    tag: Tag,
    value: Option<&str>,
) -> Result<()>
where
    W: std::io::Write + std::io::Seek,
    K: TiffKind,
{
    let Some(clean) = value
        .map(|v| {
            v.chars()
                .filter(|c| c.is_ascii() && *c != '\0')
                .collect::<String>()
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(());
    };
    dir.write_tag(tag, clean.as_str())
        .map_err(|e| RenderError::Encode(format!("tiff ascii tag {tag:?}: {e}")))
}

/// Scene-linear f32 samples as [`encode_32bit_float`] writes them (non-finite
/// and negatives -> 0), for bit-exact decode verification by the audit runner.
pub fn scene_linear_rgb32f_samples(image: &LinearImage) -> Vec<f32> {
    to_linear_rgb32f(image)
}

fn to_linear_rgb32f(image: &LinearImage) -> Vec<f32> {
    image
        .pixels
        .iter()
        .flat_map(|px| {
            px.iter()
                .map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 })
        })
        .collect()
}

#[cfg(test)]
#[path = "tiff_tests.rs"]
mod tests;
