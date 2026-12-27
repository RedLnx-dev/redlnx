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

//! Full-resolution rendered containers. Color conversion belongs to render.

use image::{DynamicImage, ImageDecoder, ImageError};
use std::fs::File;
use std::io::{BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use crate::exif_native::makernote::find_entry;

pub struct DecodedNonRaw {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub icc_error: Option<String>,
    pub nclx: Option<(u16, u16)>,
    pub orientation_baked: bool,
}

pub fn supports_extension(extension: &str) -> bool {
    redlnx_common::media::RENDERED_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
}

/// Most a TIFF may decode to. A 4x5 inch frame at 4000 dpi in 16-bit colour is
/// 1.9 GB, and scanners write it as one strip.
const MAX_TIFF_BYTES: u64 = 2 << 30;

fn unreadable(error: ImageError) -> String {
    match error {
        ImageError::IoError(error) if error.kind() == ErrorKind::UnexpectedEof => {
            "the file is truncated: it ends before its last pixels".into()
        }
        error => error.to_string(),
    }
}

/// A TIFF whose first image is a reduced copy (`NewSubfileType` 1) of one
/// further on: a camera RAW under a TIFF name, not a photo this reader opens.
fn starts_with_preview<R: Read + Seek>(reader: &mut R) -> std::io::Result<bool> {
    let end = reader.seek(SeekFrom::End(0))?;
    reader.rewind()?;
    let mut header = [0_u8; 8];
    reader.read_exact(&mut header)?;
    reader.rewind()?;
    let little_endian = header[0] == b'I';
    let word = |bytes: [u8; 4]| {
        if little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        }
    };
    let ifd = word([header[4], header[5], header[6], header[7]]);
    let subfile = find_entry(reader, 0..end, u64::from(ifd), little_endian, 0x00fe, 4, 1);
    reader.rewind()?;
    Ok(subfile.is_some_and(|value| word(value) & 1 != 0))
}

fn decode_tiff(mut reader: BufReader<File>) -> Result<DecodedNonRaw, String> {
    if starts_with_preview(&mut reader).map_err(|e| unreadable(e.into()))? {
        return Err("the first image of this TIFF is only a preview of another one".into());
    }
    let mut decoder = image::codecs::tiff::TiffDecoder::new(reader).map_err(unreadable)?;
    if decoder.total_bytes() > MAX_TIFF_BYTES {
        let (width, height) = decoder.dimensions();
        return Err(format!(
            "a {width}x{height} TIFF is larger than this reader opens"
        ));
    }
    // The strip counts beside the picture it is unpacked into.
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(2 * MAX_TIFF_BYTES);
    decoder.set_limits(limits).map_err(unreadable)?;
    decode(decoder)
}

fn decode<D: ImageDecoder>(mut decoder: D) -> Result<DecodedNonRaw, String> {
    let (icc, icc_error) = match decoder.icc_profile() {
        Ok(icc) => (icc.filter(|bytes| !bytes.is_empty()), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    Ok(DecodedNonRaw {
        image,
        icc,
        icc_error,
        nclx: None,
        orientation_baked: false,
    })
}

pub fn decode_file(path: &Path) -> Result<DecodedNonRaw, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(extension.as_str(), "heic" | "heif") {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let container = heic_rs::context::Context::open(&bytes).map_err(|e| e.to_string())?;
        let info = heic_rs::probe(&bytes).map_err(|e| e.to_string())?;
        let props = container
            .props(info.primary_item)
            .map_err(|e| e.to_string())?;
        if props.nclx.is_some_and(|n| matches!(n.transfer, 16 | 18)) {
            return Err(
                "HDR HEIF PQ/HLG requires an HDR input transform; SDR decoding refused".into(),
            );
        }
        let options = heic_rs::DecodeOptions::default()
            .with_layout(heic_rs::PixelLayout::Rgb16)
            .with_strict(true)
            .with_transforms(true);
        let decoded = heic_rs::decode(&bytes, &options).map_err(|e| e.to_string())?;
        let samples = decoded
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_ne_bytes([b[0], b[1]]))
            .collect();
        let rgb = image::ImageBuffer::<image::Rgb<u16>, Vec<u16>>::from_raw(
            decoded.width,
            decoded.height,
            samples,
        )
        .ok_or_else(|| "HEIF decoder returned an invalid RGB extent".to_string())?;
        return Ok(DecodedNonRaw {
            image: DynamicImage::ImageRgb16(rgb),
            icc: container
                .icc(&props)
                .filter(|bytes| !bytes.is_empty())
                .map(Vec::from),
            icc_error: None,
            nclx: props.nclx.map(|n| (n.primaries, n.transfer)),
            // HEIF item transforms define presentation; applying EXIF again rotates twice.
            orientation_baked: true,
        });
    }
    if extension == "avif" {
        return avif::decode(&std::fs::read(path).map_err(|e| e.to_string())?);
    }
    if extension == "jxl" {
        return decode_jxl(&std::fs::read(path).map_err(|e| e.to_string())?);
    }
    let reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    match extension.as_str() {
        "jpg" | "jpeg" => {
            decode(image::codecs::jpeg::JpegDecoder::new(reader).map_err(|e| e.to_string())?)
        }
        "png" => decode(image::codecs::png::PngDecoder::new(reader).map_err(|e| e.to_string())?),
        "tif" | "tiff" => decode_tiff(reader),
        "webp" => decode(image::codecs::webp::WebPDecoder::new(reader).map_err(|e| e.to_string())?),
        _ => Err(format!("unsupported non-raw extension '{extension}'")),
    }
}

/// JPEG XL through the decoder the DNG reader links: oriented, the samples in
/// the output profile it reports.
fn decode_jxl(bytes: &[u8]) -> Result<DecodedNonRaw, String> {
    use jxl::api::{
        Endianness, Event, JxlColorEncoding, JxlColorProfile, JxlColorType, JxlDataFormat,
        JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlPixelFormat, JxlTransferFunction,
    };
    use zerocopy::IntoBytes;

    let failed = |error: jxl::error::Error| format!("JPEG XL decode failed: {error:?}");
    let mut decoder = JxlDecoder::new(JxlDecoderOptions::default());
    let mut input = bytes;
    loop {
        match decoder.process(&mut input, None, None).map_err(failed)? {
            Event::BasicInfo => break,
            Event::NeedMoreInput { .. } => return Err("truncated JPEG XL file".into()),
            _ => {}
        }
    }
    let info = decoder
        .basic_info()
        .ok_or("JPEG XL file without basic info")?;
    let (width, height) = info.size;
    let extra_channel_format = vec![None; info.extra_channels.len()];
    let gray = decoder
        .embedded_color_profile()
        .is_some_and(|profile| profile.channels() == 1);
    decoder
        .set_pixel_format(JxlPixelFormat {
            color_type: if gray {
                JxlColorType::Grayscale
            } else {
                JxlColorType::Rgb
            },
            color_data_format: Some(JxlDataFormat::F32 {
                endianness: Endianness::native(),
            }),
            extra_channel_format,
        })
        .map_err(failed)?;
    let profile = decoder
        .output_color_profile()
        .cloned()
        .ok_or("JPEG XL file without an output profile")?;
    if let JxlColorProfile::Simple(
        JxlColorEncoding::RgbColorSpace {
            transfer_function: JxlTransferFunction::PQ | JxlTransferFunction::HLG,
            ..
        }
        | JxlColorEncoding::GrayscaleColorSpace {
            transfer_function: JxlTransferFunction::PQ | JxlTransferFunction::HLG,
            ..
        },
    ) = profile
    {
        return Err(
            "HDR JPEG XL PQ/HLG requires an HDR input transform; SDR decoding refused".into(),
        );
    }
    let row = width * if gray { 1 } else { 3 };
    let mut samples = vec![0_f32; row * height];
    {
        let mut buffers = [JxlOutputBuffer::new(
            samples.as_mut_bytes(),
            height,
            row * 4,
        )];
        loop {
            match decoder
                .process(&mut input, Some(&mut buffers), None)
                .map_err(failed)?
            {
                Event::FrameComplete { .. } | Event::Complete => break,
                Event::NeedMoreInput { .. } => return Err("truncated JPEG XL file".into()),
                _ => {}
            }
        }
    }
    if gray {
        samples = samples.into_iter().flat_map(|value| [value; 3]).collect();
    }
    let rgb = image::Rgb32FImage::from_raw(width as u32, height as u32, samples)
        .ok_or_else(|| "JPEG XL decoder returned an invalid RGB extent".to_string())?;
    Ok(DecodedNonRaw {
        image: DynamicImage::ImageRgb32F(rgb),
        // A gray profile does not describe the RGB the samples were spread to.
        icc: (!gray)
            .then(|| profile.try_as_icc().map(|icc| icc.into_owned()))
            .flatten(),
        icc_error: None,
        nclx: None,
        orientation_baked: true,
    })
}

/// AVIF through libavif and the libaom the AVIF export builds. The item's
/// rotation and mirror are applied here, in the order HEIF stores them.
#[cfg(feature = "avif")]
mod avif {
    use super::{DecodedNonRaw, DynamicImage};
    use crate::raw_processor::apply_exif_orientation;
    use libavif_sys as sys;

    struct Decoder(*mut sys::avifDecoder);

    impl Drop for Decoder {
        fn drop(&mut self) {
            unsafe { sys::avifDecoderDestroy(self.0) }
        }
    }

    struct Rgb(sys::avifRGBImage);

    impl Drop for Rgb {
        fn drop(&mut self) {
            unsafe { sys::avifRGBImageFreePixels(&mut self.0) }
        }
    }

    fn check(result: sys::avifResult, step: &str) -> Result<(), String> {
        if result == sys::AVIF_RESULT_OK {
            return Ok(());
        }
        let reason = unsafe { std::ffi::CStr::from_ptr(sys::avifResultToString(result)) };
        Err(format!("AVIF {step}: {}", reason.to_string_lossy()))
    }

    pub fn decode(bytes: &[u8]) -> Result<DecodedNonRaw, String> {
        // SAFETY: the decoder reads `bytes`, which outlives it, and its image
        // is read before the decoder is dropped; each row read lies inside the
        // buffer libavif allocated for `rgb`.
        unsafe {
            let decoder = Decoder(sys::avifDecoderCreate());
            if decoder.0.is_null() {
                return Err("AVIF decoder unavailable".into());
            }
            (*decoder.0).maxThreads = i32::try_from(rayon::current_num_threads()).unwrap_or(1);
            check(
                sys::avifDecoderSetIOMemory(decoder.0, bytes.as_ptr(), bytes.len()),
                "read",
            )?;
            check(sys::avifDecoderParse(decoder.0), "parse")?;
            check(sys::avifDecoderNextImage(decoder.0), "decode")?;
            let image = &*(*decoder.0).image;
            if matches!(image.transferCharacteristics, 16 | 18) {
                return Err(
                    "HDR AVIF PQ/HLG requires an HDR input transform; SDR decoding refused".into(),
                );
            }
            let mut rgb = Rgb(sys::avifRGBImage::default());
            sys::avifRGBImageSetDefaults(&mut rgb.0, image);
            rgb.0.format = sys::AVIF_RGB_FORMAT_RGB;
            rgb.0.depth = 16;
            check(sys::avifRGBImageAllocatePixels(&mut rgb.0), "allocate")?;
            check(sys::avifImageYUVToRGB(image, &mut rgb.0), "convert")?;
            let (width, height) = (rgb.0.width, rgb.0.height);
            let row = width as usize * 3;
            let mut samples = Vec::with_capacity(row * height as usize);
            for y in 0..height as usize {
                let line = rgb.0.pixels.add(y * rgb.0.rowBytes as usize).cast::<u16>();
                samples.extend_from_slice(std::slice::from_raw_parts(line, row));
            }
            let icc = (!image.icc.data.is_null() && image.icc.size > 0)
                .then(|| std::slice::from_raw_parts(image.icc.data, image.icc.size).to_vec());
            // Unspecified primaries and transfer are what libavif reads from a
            // file without a colour box, which AVIF defines as sRGB.
            let nclx = Some((image.colorPrimaries, image.transferCharacteristics))
                .filter(|cicp| *cicp != (2, 2));
            let mut decoded = DynamicImage::ImageRgb16(
                image::ImageBuffer::from_raw(width, height, samples)
                    .ok_or_else(|| "AVIF decoder returned an invalid RGB extent".to_string())?,
            );
            // `irot` turns anticlockwise; the EXIF codes name the same turns.
            if image.transformFlags & sys::AVIF_TRANSFORM_IROT != 0 {
                let turn = [None, Some(8), Some(3), Some(6)][usize::from(image.irot.angle & 3)];
                decoded = apply_exif_orientation(decoded, turn);
            }
            if image.transformFlags & sys::AVIF_TRANSFORM_IMIR != 0 {
                let flip = if image.imir.axis == 0 { 4 } else { 2 };
                decoded = apply_exif_orientation(decoded, Some(flip));
            }
            Ok(DecodedNonRaw {
                image: decoded,
                icc,
                icc_error: None,
                nclx,
                orientation_baked: true,
            })
        }
    }
}

#[cfg(not(feature = "avif"))]
mod avif {
    pub fn decode(_: &[u8]) -> Result<super::DecodedNonRaw, String> {
        Err("this build reads no AVIF".into())
    }
}
