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

use image::{DynamicImage, ImageDecoder};
use std::{fs::File, io::BufReader, path::Path};

pub struct DecodedNonRaw {
    pub image: DynamicImage,
    pub icc: Option<Vec<u8>>,
    pub icc_error: Option<String>,
    pub nclx: Option<(u16, u16)>,
    pub orientation_baked: bool,
}

pub fn supports_extension(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "tif" | "tiff" | "webp" | "heic" | "heif"
    )
}

fn decode<D: ImageDecoder>(mut decoder: D) -> Result<DecodedNonRaw, String> {
    let (icc, icc_error) = match decoder.icc_profile() {
        Ok(icc) => (icc.filter(|bytes| !bytes.is_empty()), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let image = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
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
    let reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    match extension.as_str() {
        "jpg" | "jpeg" => {
            decode(image::codecs::jpeg::JpegDecoder::new(reader).map_err(|e| e.to_string())?)
        }
        "png" => decode(image::codecs::png::PngDecoder::new(reader).map_err(|e| e.to_string())?),
        "tif" | "tiff" => {
            decode(image::codecs::tiff::TiffDecoder::new(reader).map_err(|e| e.to_string())?)
        }
        "webp" => decode(image::codecs::webp::WebPDecoder::new(reader).map_err(|e| e.to_string())?),
        _ => Err(format!("unsupported non-raw extension '{extension}'")),
    }
}
