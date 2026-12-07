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
use std::io::Write;

fn entry(tag: u16, field_type: u16, count: u32, value: u32) -> [u8; 12] {
    let mut bytes = [0u8; 12];
    bytes[0..2].copy_from_slice(&tag.to_le_bytes());
    bytes[2..4].copy_from_slice(&field_type.to_le_bytes());
    bytes[4..8].copy_from_slice(&count.to_le_bytes());
    bytes[8..12].copy_from_slice(&value.to_le_bytes());
    bytes
}

fn write_dng_with_tagged_preview(path: &Path, jpeg: &[u8], width: u32, height: u32) {
    let sub_ifd_offset = 26u32;
    let jpeg_offset = sub_ifd_offset + 2 + 7 * 12 + 4;
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II\x2a\0");
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&entry(0x014a, 4, 1, sub_ifd_offset));
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(&7u16.to_le_bytes());
    tiff.extend_from_slice(&entry(0x00fe, 4, 1, 1));
    tiff.extend_from_slice(&entry(0x0100, 4, 1, width));
    tiff.extend_from_slice(&entry(0x0101, 4, 1, height));
    tiff.extend_from_slice(&entry(0x0103, 3, 1, 7));
    tiff.extend_from_slice(&entry(0x0106, 3, 1, 1));
    tiff.extend_from_slice(&entry(0x0111, 4, 1, jpeg_offset));
    tiff.extend_from_slice(&entry(0x0117, 4, 1, jpeg.len() as u32));
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(jpeg);
    std::fs::File::create(path)
        .unwrap()
        .write_all(&tiff)
        .unwrap();
}

fn padded_preview_jpeg(image: image::DynamicImage) -> Vec<u8> {
    let mut jpeg = Vec::new();
    image
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    jpeg.resize(MIN_EMBEDDED_JPEG_BYTES, 0);
    jpeg
}

#[test]
fn nikon_declared_preview_selects_larger_jpeg_and_bounds_makernote() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preview.nef");
    let jpeg = padded_preview_jpeg(image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        32,
        20,
        image::Rgb([80, 110, 140]),
    )));
    for (width, height) in [(16, 10), (64, 40)] {
        let root_jpeg = padded_preview_jpeg(image::DynamicImage::ImageRgb8(
            image::RgbImage::from_pixel(width, height, image::Rgb([90, 120, 150])),
        ));
        let mut bytes = b"II\x2a\0\x08\0\0\0".to_vec();
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&entry(0x8769, 4, 1, 62));
        bytes.extend_from_slice(&entry(0x0201, 4, 1, 146 + jpeg.len() as u32));
        bytes.extend_from_slice(&entry(0x0202, 4, 1, root_jpeg.len() as u32));
        bytes.extend_from_slice(&entry(
            0x010f,
            2,
            6,
            146 + jpeg.len() as u32 + root_jpeg.len() as u32,
        ));
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&entry(0x927c, 7, 66 + jpeg.len() as u32, 80));
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(b"Nikon\0\x02\x11\0\0II\x2a\0\x08\0\0\0");
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&entry(0x0011, 4, 1, 26));
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&entry(0x0201, 4, 1, 56));
        bytes.extend_from_slice(&entry(0x0202, 4, 1, jpeg.len() as u32));
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&jpeg);
        bytes.extend_from_slice(&root_jpeg);
        bytes.extend_from_slice(b"NIKON\0");
        std::fs::write(&path, &bytes).unwrap();
        let selected = tiff_sub_ifd_preview_bytes(&path).unwrap();
        assert_eq!(&selected, if width < 32 { &jpeg } else { &root_jpeg });

        // The JPEG still exists in the file, but escapes the declared note.
        bytes[68..72].copy_from_slice(&(65 + jpeg.len() as u32).to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let mut file = std::fs::File::open(&path).unwrap();
        assert!(nikon_makernote_preview_bytes(&mut file).is_none());
    }
}

#[test]
fn tagged_sub_ifd_wins_over_decodable_sensor_jpeg_noise() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preview.dng");
    let jpeg = padded_preview_jpeg(image::DynamicImage::ImageLuma8(
        image::GrayImage::from_pixel(32, 20, image::Luma([96])),
    ));
    write_dng_with_tagged_preview(&path, &jpeg, 32, 20);

    let bytes = tiff_sub_ifd_preview_bytes(&path).expect("tagged preview");
    let image = decode_jpeg_scaled(&bytes, 360).expect("decode tagged preview");
    assert_eq!((image.width(), image.height()), (32, 20));
    assert_eq!(image.color(), image::ColorType::Rgb8);
    let decoded =
        decode_largest_embedded_jpeg_scaled_diagnostics(&path, 16).expect("scaled tagged preview");
    assert!(decoded.image.width().max(decoded.image.height()) <= 32);

    for (subfile, photometric, expected) in [
        (None, None, true),
        (Some(0), None, false),
        (None, Some(32803), false),
        (Some(1), Some(2), true),
    ] {
        let mut entries = vec![
            entry(0x0100, 4, 1, 32),
            entry(0x0101, 4, 1, 20),
            entry(0x0103, 3, 1, 6),
            entry(0x0117, 4, 1, jpeg.len() as u32),
        ];
        if let Some(value) = subfile {
            entries.push(entry(0x00fe, 4, 1, value));
        }
        if let Some(value) = photometric {
            entries.push(entry(0x0106, 3, 1, value));
        }
        let offset = 16 + 2 + (entries.len() as u32 + 1) * 12 + 4;
        entries.push(entry(0x0111, 4, 1, offset));
        let mut bytes = b"II\x2a\0\x10\0\0\0CR\x02\0\0\0\0\0".to_vec();
        bytes.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for entry in entries {
            bytes.extend_from_slice(&entry);
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&jpeg);
        let path = dir.path().join("preview.cr2");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(tiff_sub_ifd_preview_bytes(&path).is_some(), expected);
        if expected {
            bytes[8..12].copy_from_slice(b"NO\x02\0");
            std::fs::write(&path, &bytes).unwrap();
            assert!(tiff_sub_ifd_preview_bytes(&path).is_none());
        }
    }
}

#[test]
fn dng_without_tagged_preview_rejects_decodable_jpeg_noise() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sensor-tiles.dng");
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        32,
        20,
        image::Rgb([220, 20, 180]),
    ))
    .write_to(
        &mut std::io::Cursor::new(&mut jpeg),
        image::ImageFormat::Jpeg,
    )
    .unwrap();
    jpeg.resize(MIN_EMBEDDED_JPEG_BYTES, 0);

    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II\x2a\0");
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&entry(0x0100, 4, 1, 32));
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(&jpeg);
    std::fs::write(&path, tiff).unwrap();

    assert!(decode_largest_embedded_jpeg_scaled(&path, 360).is_none());
}
