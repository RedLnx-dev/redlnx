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

#[test]
fn linear_rgb32f_is_scene_referred_no_gamma() {
    // Mid-grey 0.18 stays 0.18 (no OETF), highlights above 1.0 survive,
    // negatives clamp to 0, NaN -> 0.
    let image = LinearImage {
        width: 2,
        height: 1,
        pixels: vec![[0.18, 1.5, f32::NAN], [-0.2, 2.5, 0.0]],
    };
    assert_eq!(
        to_linear_rgb32f(&image),
        vec![0.18, 1.5, 0.0, 0.0, 2.5, 0.0]
    );
}

#[test]
fn tiff16_srgb_pixels_are_byte_identical_to_legacy() {
    // `to_output_u16(_, Srgb)` must give the same pixel bytes as `to_srgb_u16`;
    // only the metadata differs.
    use crate::pipeline::to_srgb_u16;
    let image = LinearImage {
        width: 3,
        height: 2,
        pixels: vec![
            [0.0, 0.18, 1.0],
            [0.5, 2.0, -0.1],
            [0.001, 0.9, 0.25],
            [1.5, 0.0, 0.75],
            [0.18, 0.18, 0.18],
            [0.33, 0.66, 0.99],
        ],
    };
    let legacy = to_srgb_u16(&image);
    let now = to_output_u16(&image, OutputProfile::Srgb);
    assert_eq!(legacy.as_raw(), now.as_raw());
}

#[test]
fn tiff16_audit_compression_preserves_pixels_and_metadata() {
    use tiff::decoder::{Decoder, DecodingResult, ifd};

    let image = LinearImage {
        width: 3,
        height: 2,
        pixels: vec![
            [0.0, 0.18, 1.0],
            [0.5, 2.0, -0.1],
            [0.001, 0.9, 0.25],
            [1.5, 0.0, 0.75],
            [0.18, 0.18, 0.18],
            [0.33, 0.66, 0.99],
        ],
    };
    let expected = to_output_u16(&image, OutputProfile::DisplayP3)
        .as_raw()
        .clone();
    let metadata = ExportMetadata {
        exif: Some(redlnx_common::ExifMetadata {
            orientation: Some(6),
            iso: Some(400),
            gps: Some([45.5, 9.2]),
            ..Default::default()
        }),
        xmp: Some(b"<x:xmpmeta>audit</x:xmpmeta>".to_vec()),
    };
    for compression in [
        AuditCompression::Fast,
        AuditCompression::Balanced,
        AuditCompression::Best,
        AuditCompression::None,
    ] {
        let path = std::env::temp_dir().join(format!("redlnx_tiff16_audit_{compression:?}.tiff"));
        encode_16bit_audit(
            &image,
            &path,
            OutputProfile::DisplayP3,
            Some(&metadata),
            PhysicalResolutionDpi::default(),
            compression,
        )
        .expect("encode audit tiff");
        let mut decoder = Decoder::new(File::open(&path).expect("open tiff")).expect("decoder");
        // Pixels are rendered upright; capture fields live in the Exif
        // sub-IFD, and GPS stays out without the location opt-in.
        assert_eq!(decoder.get_tag_u32(Tag::Orientation).unwrap(), 1);
        assert!(decoder.get_tag_u32(Tag::ExifDirectory).unwrap() >= 8);
        assert!(decoder.find_tag(Tag::GpsDirectory).unwrap().is_none());
        assert!(decoder.get_tag(Tag::IccProfile).is_ok());
        assert!(decoder.get_tag(Tag::from_u16_exhaustive(TAG_XMP)).is_ok());
        match decoder.get_tag(Tag::Software).unwrap() {
            ifd::Value::Ascii(value) => assert_eq!(value, metadata::software()),
            other => panic!("expected Software ASCII, got {other:?}"),
        }
        match decoder.read_image().expect("decode tiff") {
            DecodingResult::U16(pixels) => assert_eq!(pixels, expected),
            other => panic!("expected U16 samples, got {other:?}"),
        }
        let _ = std::fs::remove_file(path);
    }
}
