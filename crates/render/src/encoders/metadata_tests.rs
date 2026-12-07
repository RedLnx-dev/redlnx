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
use image::ImageEncoder;

#[test]
fn exif_payload_contains_orientation_make_model() {
    let exif = ExifMetadata {
        make: Some("Acme".to_string()),
        model: Some("Cam".to_string()),
        orientation: Some(6),
        date_taken: Some("2023:05:26 19:38:15".to_string()),
        ..ExifMetadata::default()
    };
    let bytes = serialize_exif_tiff(&build_exif_fields(&exif, false).expect("exif payload"));
    assert!(bytes.starts_with(b"II*\0"));
    assert!(bytes.windows(5).any(|w| w == b"Acme\0"));
    assert!(bytes.windows(4).any(|w| w == b"Cam\0"));
    // Orientation entry: tag 0x0112, SHORT, count 1, value 1 (pixels upright).
    let upright = [0x12, 0x01, 3, 0, 1, 0, 0, 0, 1, 0];
    assert!(bytes.windows(upright.len()).any(|w| w == upright));
    assert!(
        !bytes
            .windows(10)
            .any(|w| w == [0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0])
    );
    // DateTimeOriginal entry: tag 0x9003, ASCII, 20 bytes; the capture date
    // is what catalogs and viewers sort exported photos by.
    let original = [0x03, 0x90, 2, 0, 20, 0, 0, 0];
    assert!(bytes.windows(original.len()).any(|w| w == original));
    assert!(bytes.windows(20).any(|w| w == b"2023:05:26 19:38:15\0"));
}

#[test]
fn jpeg_xmp_injects_app1_packet() {
    let jpeg = vec![0xFF, 0xD8, 0xFF, 0xD9];
    let out = inject_jpeg_xmp(jpeg, Some(b"<x:xmpmeta/>"));
    assert!(out.windows(2).any(|w| w == [0xFF, 0xE1]));
    assert!(
        out.windows(29)
            .any(|w| w == b"http://ns.adobe.com/xap/1.0/\0")
    );
}

#[test]
fn png_physical_resolution_replaces_an_existing_chunk() {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&[10, 20, 30], 1, 1, image::ExtendedColorType::Rgb8)
        .unwrap();
    let first =
        inject_png_physical_resolution(png, crate::PhysicalResolutionDpi::new(240).unwrap())
            .unwrap();
    let second =
        inject_png_physical_resolution(first, crate::PhysicalResolutionDpi::new(600).unwrap())
            .unwrap();
    let positions: Vec<usize> = second
        .windows(4)
        .enumerate()
        .filter_map(|(index, bytes)| (bytes == b"pHYs").then_some(index))
        .collect();
    assert_eq!(positions.len(), 1);
    let data = &second[positions[0] + 4..positions[0] + 13];
    assert_eq!(u32::from_be_bytes(data[0..4].try_into().unwrap()), 23_622);
    assert_eq!(u32::from_be_bytes(data[4..8].try_into().unwrap()), 23_622);
    assert_eq!(data[8], 1);
}
