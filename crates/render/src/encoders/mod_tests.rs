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

use super::*;
use image::{GenericImageView, ImageDecoder};
use std::io::Cursor;

fn fixture() -> LinearImage {
    LinearImage {
        width: 4,
        height: 2,
        pixels: vec![
            [0.0, 0.18, 1.0],
            [0.5, 0.8, 0.1],
            [0.001, 0.9, 0.25],
            [0.7, 0.0, 0.75],
            [0.18, 0.18, 0.18],
            [0.33, 0.66, 0.99],
            [0.05, 0.4, 0.8],
            [0.7, 0.1, 0.6],
        ],
    }
}

fn embedded_icc(format: OutputFormat, bytes: &[u8]) -> Vec<u8> {
    match format {
        OutputFormat::Jpeg => image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes))
            .unwrap()
            .icc_profile()
            .unwrap()
            .unwrap(),
        OutputFormat::Png | OutputFormat::Png16 => {
            image::codecs::png::PngDecoder::new(Cursor::new(bytes))
                .unwrap()
                .icc_profile()
                .unwrap()
                .unwrap()
        }
        OutputFormat::WebpLossless => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
            .unwrap()
            .icc_profile()
            .unwrap()
            .unwrap(),
        OutputFormat::Tiff16 => image::codecs::tiff::TiffDecoder::new(Cursor::new(bytes))
            .unwrap()
            .icc_profile()
            .unwrap()
            .unwrap(),
        _ => panic!("no ICC extraction for {format:?}"),
    }
}

/// The audit RAM sink must produce the bytes the product file sink writes, for
/// every format, or the split codec/io_flush numbers describe another artifact.
#[test]
fn ram_sink_bytes_match_file_sink() {
    let image = fixture();
    let formats = [
        OutputFormat::Jpeg,
        OutputFormat::Webp,
        OutputFormat::WebpLossless,
        OutputFormat::Avif,
        OutputFormat::Png,
        OutputFormat::Png16,
        OutputFormat::Tiff16,
        OutputFormat::Tiff32Float,
    ];
    for format in formats {
        let options = RenderOptions {
            format,
            resolution_dpi: crate::PhysicalResolutionDpi::new(600).unwrap(),
            ..RenderOptions::default()
        };
        let path = std::env::temp_dir().join(format!(
            "redlnx_ram_sink_parity_{format:?}.{}",
            format.extension()
        ));
        encode(&image, &path, &options).expect("file-sink encode");
        let from_file = std::fs::read(&path).expect("read encoded file");
        let (from_ram, _) = encode_to_memory(&image, &options).expect("ram-sink encode");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            from_ram, from_file,
            "{format:?}: RAM-sink bytes differ from the product file sink"
        );
    }
}

#[test]
fn wide_gamut_codecs_embed_the_matching_icc_profile() {
    let image = fixture();
    for profile in [
        crate::color::OutputProfile::AdobeRgb,
        crate::color::OutputProfile::DisplayP3,
        crate::color::OutputProfile::Rec2020,
    ] {
        for format in [
            OutputFormat::Jpeg,
            OutputFormat::Png,
            OutputFormat::Png16,
            OutputFormat::WebpLossless,
            OutputFormat::Tiff16,
        ] {
            let (bytes, _) = encode_to_memory(
                &image,
                &RenderOptions {
                    format,
                    output_profile: profile,
                    ..RenderOptions::default()
                },
            )
            .unwrap();
            assert_eq!(
                embedded_icc(format, &bytes).as_slice(),
                crate::icc::icc_bytes(profile).as_ref()
            );
            assert_eq!(
                image::load_from_memory(&bytes).unwrap().dimensions(),
                (4, 2)
            );
        }
    }
}

#[test]
fn every_srgb_codec_writes_a_decodable_file() {
    let image = fixture();
    for format in [
        OutputFormat::Jpeg,
        OutputFormat::Webp,
        OutputFormat::WebpLossless,
        OutputFormat::Avif,
        OutputFormat::Png,
        OutputFormat::Png16,
        OutputFormat::Tiff16,
        OutputFormat::Tiff32Float,
    ] {
        let (bytes, _) = encode_to_memory(
            &image,
            &RenderOptions {
                format,
                ..RenderOptions::default()
            },
        )
        .unwrap();
        if format == OutputFormat::Avif {
            assert!(bytes.windows(8).any(|window| window == b"ftypavif"));
        } else {
            assert_eq!(
                image::load_from_memory(&bytes).unwrap().dimensions(),
                (4, 2)
            );
        }
    }
}

#[test]
fn the_lossless_formats_give_back_the_pixels_they_were_given() {
    let image = fixture();
    let expected = crate::pipeline::to_srgb_u16(&image).into_raw();
    for format in [
        OutputFormat::Png,
        OutputFormat::Png16,
        OutputFormat::Tiff16,
        OutputFormat::WebpLossless,
    ] {
        let options = RenderOptions {
            format,
            ..RenderOptions::default()
        };
        let (bytes, _) = encode_to_memory(&image, &options).unwrap();
        let read = image::load_from_memory(&bytes).unwrap().to_rgb16();
        // One step of the bits the format keeps.
        let step = match format {
            OutputFormat::Png16 | OutputFormat::Tiff16 => 1,
            _ => 257,
        };
        for (read, expected) in read.into_raw().into_iter().zip(&expected) {
            assert!(
                read.abs_diff(*expected) <= step,
                "{format:?}: {read} for {expected}"
            );
        }
    }
}

#[test]
fn every_format_with_a_quality_encodes_at_100() {
    for format in [
        OutputFormat::Jpeg,
        OutputFormat::Webp,
        OutputFormat::Avif,
        OutputFormat::Jxl,
    ] {
        let options = RenderOptions {
            format,
            quality: 100,
            ..RenderOptions::default()
        };
        let (bytes, _) = encode_to_memory(&fixture(), &options).unwrap();
        assert!(!bytes.is_empty(), "{format:?}");
    }
}
