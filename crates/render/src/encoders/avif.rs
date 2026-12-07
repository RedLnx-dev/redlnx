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
// Signalling: 4:4:4, BT.601 matrix, full range, nclx BT.709 primaries + sRGB
// transfer, 10-bit AV1.
//
// sRGB only: libavif could attach an ICC (`avifImageSetProfileICC`) or another
// nclx, but this path does not, so `encoders::encode` refuses a non-sRGB output
// profile instead of writing it untagged.

use std::path::Path;

use crate::encoders::EncodeTimings;
use crate::pipeline::LinearImage;
use crate::{RenderError, Result};

#[cfg(feature = "avif")]
pub fn encode(image: &LinearImage, output_path: &Path, quality: u8) -> Result<EncodeTimings> {
    use std::fs::File;
    use std::io::BufWriter;

    let file = File::create(output_path)?;
    let writer = BufWriter::new(file);
    encode_into(image, writer, quality)
}

/// Audit-only RAM sink, so a benchmark times the codec apart from the file
/// write. Product exports stream to file in [`encode`].
#[cfg(feature = "avif")]
pub fn encode_to_vec(image: &LinearImage, quality: u8) -> Result<(Vec<u8>, EncodeTimings)> {
    let mut sink = Vec::new();
    let timings = encode_into(image, &mut sink, quality)?;
    Ok((sink, timings))
}

#[cfg(feature = "avif")]
fn encode_into<W: std::io::Write>(
    image: &LinearImage,
    mut sink: W,
    quality: u8,
) -> Result<EncodeTimings> {
    use crate::pipeline::to_output_u8_dithered;

    let started = std::time::Instant::now();
    let buffer = to_output_u8_dithered(image, crate::color::OutputProfile::Srgb);
    let convert_quantize_us = started.elapsed().as_micros() as u64;
    let started = std::time::Instant::now();
    let encoded = aom::encode_rgb8(
        buffer.as_raw(),
        buffer.width(),
        buffer.height(),
        aom::quality(quality),
        rayon::current_num_threads(),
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

    /// Encode tightly packed RGB8 into a complete AVIF file in memory.
    pub fn encode_rgb8(
        pixels: &[u8],
        width: u32,
        height: u32,
        quality: i32,
        threads: usize,
    ) -> Result<Output> {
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
            (*image.0).colorPrimaries = sys::AVIF_COLOR_PRIMARIES_BT709 as _;
            (*image.0).transferCharacteristics = sys::AVIF_TRANSFER_CHARACTERISTICS_SRGB as _;
            (*image.0).matrixCoefficients = sys::AVIF_MATRIX_COEFFICIENTS_BT601 as _;

            let mut rgb = sys::avifRGBImage::default();
            sys::avifRGBImageSetDefaults(&mut rgb, image.0);
            rgb.format = sys::AVIF_RGB_FORMAT_RGB;
            rgb.depth = 8;
            rgb.maxThreads = threads;
            // libavif only reads the RGB pixels while converting to YUV.
            rgb.pixels = pixels.as_ptr().cast_mut();
            rgb.rowBytes = width * 3;
            check(sys::avifImageRGBToYUV(image.0, &rgb), "rgb to yuv")?;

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
                sys::avifEncoderWrite(encoder.0, image.0, &mut output.0),
                "encode",
            )?;
            Ok(output)
        }
    }
}

#[cfg(not(feature = "avif"))]
pub fn encode(_image: &LinearImage, _output_path: &Path, _quality: u8) -> Result<EncodeTimings> {
    Err(RenderError::Encode(
        "AVIF support is not compiled in. Rebuild with `--features avif`.".into(),
    ))
}

#[cfg(not(feature = "avif"))]
pub fn encode_to_vec(_image: &LinearImage, _quality: u8) -> Result<(Vec<u8>, EncodeTimings)> {
    Err(RenderError::Encode(
        "AVIF support is not compiled in. Rebuild with `--features avif`.".into(),
    ))
}
