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
// AVIF encoder: libavif driving libaom in all-intra still-picture mode, both
// statically linked from `libavif-sys`. On by default; the feature allows
// no-AVIF builds.
//
// Signalling: 4:4:4, BT.601 matrix, full range, 10-bit AV1. sRGB is tagged
// with nclx BT.709 primaries and sRGB transfer; a wider profile with its ICC,
// the nclx primaries and transfer left unspecified. EXIF and XMP ride as items.

use std::path::Path;

use crate::color::OutputProfile;
use crate::encoders::EncodeTimings;
use crate::pipeline::LinearImage;
use crate::{ExportMetadata, RenderError, Result};

#[cfg(feature = "avif")]
pub fn encode(
    image: &LinearImage,
    output_path: &Path,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    use std::fs::File;
    use std::io::BufWriter;

    let file = File::create(output_path)?;
    let writer = BufWriter::new(file);
    encode_into(image, writer, quality, profile, export_metadata)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports stream to file in [`encode`].
#[cfg(feature = "avif")]
pub fn encode_to_vec(
    image: &LinearImage,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    let mut sink = Vec::new();
    let timings = encode_into(image, &mut sink, quality, profile, export_metadata)?;
    Ok((sink, timings))
}

/// Highest-quality AVIF fitting within `max_bytes`, converting RGB to YUV and
/// attaching metadata once across the binary search.
#[cfg(feature = "avif")]
pub fn encode_to_vec_fitting(
    image: &LinearImage,
    max_bytes: u64,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    use crate::encoders::metadata;
    use crate::pipeline::to_output_u8_dithered;

    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let icc = (!profile.is_srgb()).then(|| metadata::export_icc(Some(profile), export_metadata));
    let threads = rayon::current_num_threads();
    let prepared = aom::PreparedImage::from_rgb8(
        buffer.as_raw(),
        buffer.width(),
        buffer.height(),
        threads,
        aom::Tags {
            icc: icc.as_deref(),
            exif: metadata::exif_payload(export_metadata).as_deref(),
            xmp: metadata::xmp_packet(export_metadata).as_deref(),
        },
    )?;
    let encoded = super::fit_quality(max_bytes, |quality| {
        Ok(prepared
            .encode(aom::quality(quality), threads)?
            .as_slice()
            .to_vec())
    })?;
    Ok((
        encoded,
        EncodeTimings {
            convert_quantize_us,
            codec_write_us: started.elapsed().as_micros() as u64,
            dispatch_overhead_us: 0,
        },
    ))
}

#[cfg(feature = "avif")]
fn encode_into<W: std::io::Write>(
    image: &LinearImage,
    mut sink: W,
    quality: u8,
    profile: OutputProfile,
    export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    use crate::encoders::metadata;
    use crate::pipeline::to_output_u8_dithered;

    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, profile);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let icc = (!profile.is_srgb()).then(|| metadata::export_icc(Some(profile), export_metadata));
    let encoded = aom::encode_rgb8(
        buffer.as_raw(),
        buffer.width(),
        buffer.height(),
        aom::quality(quality),
        rayon::current_num_threads(),
        aom::Tags {
            icc: icc.as_deref(),
            exif: metadata::exif_payload(export_metadata).as_deref(),
            xmp: metadata::xmp_packet(export_metadata).as_deref(),
        },
    )?;
    sink.write_all(encoded.as_slice())
        .and_then(|()| sink.flush())
        .map_err(|e| RenderError::Encode(format!("avif: {e}")))?;
    Ok(EncodeTimings {
        convert_quantize_us,
        codec_write_us: started.elapsed().as_micros() as u64,
        dispatch_overhead_us: 0,
    })
}

#[cfg(feature = "avif")]
mod aom {
    use std::ffi::CStr;
    use std::ptr;

    use libavif_sys as sys;

    use crate::{RenderError, Result};

    /// libaom `cpu-used` in all-intra mode: the same size and SSIMULACRA2 as 6
    /// on 40 MP photos, about 17% faster.
    const SPEED: i32 = 7;

    /// AV1 coding depth for the 8-bit export buffer: on smooth gradients 10
    /// bits score about 2 SSIMULACRA2 points higher than 8 at the same size.
    const DEPTH: u32 = 10;

    /// User quality -> libavif quality, linear between points. Calibrated on
    /// three 40 MP photos (sky, skin, dark interior) against the previous
    /// ravif/rav1e speed-4 encoder at equal user quality, on size and
    /// SSIMULACRA2 (whole image and 100% crops). From 90 up every photo stays
    /// within 2 points and +5%; below, photos spread wider than one quantizer
    /// step and the point splits the difference.
    const QUALITY_MAP: [(u8, u8); 10] = [
        (1, 1),
        (40, 40),
        (50, 45),
        (60, 50),
        (70, 54),
        (80, 60),
        (90, 77),
        (92, 80),
        (95, 83),
        (100, 92),
    ];

    pub fn quality(user: u8) -> i32 {
        let user = user.clamp(1, 100);
        let upper = QUALITY_MAP
            .iter()
            .position(|&(point, _)| point >= user)
            .expect("the map ends at 100");
        if upper == 0 {
            return i32::from(QUALITY_MAP[0].1);
        }
        let (u0, q0) = QUALITY_MAP[upper - 1];
        let (u1, q1) = QUALITY_MAP[upper];
        let t = f32::from(user - u0) / f32::from(u1 - u0);
        (f32::from(q0) + t * (f32::from(q1) - f32::from(q0))).round() as i32
    }

    struct Image(*mut sys::avifImage);

    impl Drop for Image {
        fn drop(&mut self) {
            unsafe { sys::avifImageDestroy(self.0) }
        }
    }

    struct Encoder(*mut sys::avifEncoder);

    impl Drop for Encoder {
        fn drop(&mut self) {
            unsafe { sys::avifEncoderDestroy(self.0) }
        }
    }

    pub struct Output(sys::avifRWData);

    impl Output {
        pub fn as_slice(&self) -> &[u8] {
            if self.0.data.is_null() {
                return &[];
            }
            unsafe { std::slice::from_raw_parts(self.0.data, self.0.size) }
        }
    }

    impl Drop for Output {
        fn drop(&mut self) {
            unsafe { sys::avifRWDataFree(&mut self.0) }
        }
    }

    fn check(result: sys::avifResult, step: &str) -> Result<()> {
        if result == sys::AVIF_RESULT_OK {
            return Ok(());
        }
        let reason = unsafe { CStr::from_ptr(sys::avifResultToString(result)) };
        Err(RenderError::Encode(format!(
            "avif {step}: {}",
            reason.to_string_lossy()
        )))
    }

    /// What the file says of its pixels beside them: an ICC profile in place of
    /// the sRGB nclx, EXIF, XMP.
    pub struct Tags<'a> {
        pub icc: Option<&'a [u8]>,
        pub exif: Option<&'a [u8]>,
        pub xmp: Option<&'a [u8]>,
    }

    /// RGB8 pixels already converted to 10-bit YUV444 with colour and metadata
    /// tags attached, reusable across quality probes.
    pub struct PreparedImage(Image);

    impl PreparedImage {
        pub fn from_rgb8(
            pixels: &[u8],
            width: u32,
            height: u32,
            threads: usize,
            tags: Tags<'_>,
        ) -> Result<Self> {
            assert_eq!(pixels.len(), width as usize * height as usize * 3);
            let threads = i32::try_from(threads.max(1)).unwrap_or(i32::MAX);
            unsafe {
                let image = Image(sys::avifImageCreate(
                    width,
                    height,
                    DEPTH,
                    sys::AVIF_PIXEL_FORMAT_YUV444,
                ));
                if image.0.is_null() {
                    return Err(RenderError::Encode("avif: image allocation failed".into()));
                }
                (*image.0).yuvRange = sys::AVIF_RANGE_FULL;
                (*image.0).matrixCoefficients = sys::AVIF_MATRIX_COEFFICIENTS_BT601 as _;
                if let Some(icc) = tags.icc {
                    check(
                        sys::avifImageSetProfileICC(image.0, icc.as_ptr(), icc.len()),
                        "icc",
                    )?;
                    (*image.0).colorPrimaries = sys::AVIF_COLOR_PRIMARIES_UNSPECIFIED as _;
                    (*image.0).transferCharacteristics =
                        sys::AVIF_TRANSFER_CHARACTERISTICS_UNSPECIFIED as _;
                } else {
                    (*image.0).colorPrimaries = sys::AVIF_COLOR_PRIMARIES_BT709 as _;
                    (*image.0).transferCharacteristics =
                        sys::AVIF_TRANSFER_CHARACTERISTICS_SRGB as _;
                }
                if let Some(exif) = tags.exif {
                    check(
                        sys::avifImageSetMetadataExif(image.0, exif.as_ptr(), exif.len()),
                        "exif",
                    )?;
                }
                if let Some(xmp) = tags.xmp {
                    check(
                        sys::avifImageSetMetadataXMP(image.0, xmp.as_ptr(), xmp.len()),
                        "xmp",
                    )?;
                }

                let mut rgb = sys::avifRGBImage::default();
                sys::avifRGBImageSetDefaults(&mut rgb, image.0);
                rgb.format = sys::AVIF_RGB_FORMAT_RGB;
                rgb.depth = 8;
                rgb.maxThreads = threads;
                // libavif only reads the RGB pixels while converting to YUV.
                rgb.pixels = pixels.as_ptr().cast_mut();
                rgb.rowBytes = width * 3;
                check(sys::avifImageRGBToYUV(image.0, &rgb), "rgb to yuv")?;
                Ok(Self(image))
            }
        }

        pub fn encode(&self, quality: i32, threads: usize) -> Result<Output> {
            let threads = i32::try_from(threads.max(1)).unwrap_or(i32::MAX);
            unsafe {
                let encoder = Encoder(sys::avifEncoderCreate());
                if encoder.0.is_null() {
                    return Err(RenderError::Encode(
                        "avif: encoder allocation failed".into(),
                    ));
                }
                (*encoder.0).codecChoice = sys::AVIF_CODEC_CHOICE_AOM;
                (*encoder.0).maxThreads = threads;
                (*encoder.0).speed = SPEED;
                (*encoder.0).quality = quality;
                (*encoder.0).autoTiling = sys::AVIF_TRUE as _;

                let mut output = Output(sys::avifRWData {
                    data: ptr::null_mut(),
                    size: 0,
                });
                check(
                    sys::avifEncoderWrite(encoder.0, (self.0).0, &mut output.0),
                    "encode",
                )?;
                Ok(output)
            }
        }
    }

    /// Encode tightly packed RGB8 into a complete AVIF file in memory.
    pub fn encode_rgb8(
        pixels: &[u8],
        width: u32,
        height: u32,
        quality: i32,
        threads: usize,
        tags: Tags<'_>,
    ) -> Result<Output> {
        PreparedImage::from_rgb8(pixels, width, height, threads, tags)?.encode(quality, threads)
    }
}

#[cfg(not(feature = "avif"))]
pub fn encode(
    _image: &LinearImage,
    _output_path: &Path,
    _quality: u8,
    _profile: OutputProfile,
    _export_metadata: Option<&ExportMetadata>,
) -> Result<EncodeTimings> {
    Err(RenderError::Encode(
        "AVIF support is not compiled in. Rebuild with `--features avif`.".into(),
    ))
}

#[cfg(not(feature = "avif"))]
pub fn encode_to_vec(
    _image: &LinearImage,
    _quality: u8,
    _profile: OutputProfile,
    _export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    Err(RenderError::Encode(
        "AVIF support is not compiled in. Rebuild with `--features avif`.".into(),
    ))
}

#[cfg(not(feature = "avif"))]
pub fn encode_to_vec_fitting(
    _image: &LinearImage,
    _max_bytes: u64,
    _profile: OutputProfile,
    _export_metadata: Option<&ExportMetadata>,
) -> Result<(Vec<u8>, EncodeTimings)> {
    Err(RenderError::Encode(
        "AVIF support is not compiled in. Rebuild with `--features avif`.".into(),
    ))
}
