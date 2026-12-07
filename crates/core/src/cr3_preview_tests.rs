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
use crate::preview_decoders::{EmbeddedPreviewFormat, read_embedded_preview_packet};

#[test]
fn declared_cr3_jpegs_select_largest_and_reject_out_of_mdat_track() {
    fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        [
            (8 + payload.len() as u32).to_be_bytes().as_slice(),
            kind,
            payload,
        ]
        .concat()
    }
    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            width,
            height,
            image::Rgb([90, 120, 160]),
        ))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
        bytes
    }
    let small = jpeg(16, 10);
    let large = jpeg(64, 40);
    let build = |offset: u64, is_jpeg: bool| {
        let description = atom(
            b"CRAW",
            &[
                vec![0; 82],
                atom(if is_jpeg { b"JPEG" } else { b"CMP1" }, &[0; 4]),
            ]
            .concat(),
        );
        let stsd = atom(
            b"stsd",
            &[vec![0, 0, 0, 0, 0, 0, 0, 1], description].concat(),
        );
        let stsc = atom(
            b"stsc",
            &[
                0u32.to_be_bytes(),
                1u32.to_be_bytes(),
                1u32.to_be_bytes(),
                1u32.to_be_bytes(),
                1u32.to_be_bytes(),
            ]
            .concat(),
        );
        let stsz = atom(
            b"stsz",
            &[
                0u32.to_be_bytes(),
                0u32.to_be_bytes(),
                1u32.to_be_bytes(),
                (large.len() as u32).to_be_bytes(),
            ]
            .concat(),
        );
        let co64 = atom(
            b"co64",
            &[vec![0, 0, 0, 0, 0, 0, 0, 1], offset.to_be_bytes().to_vec()].concat(),
        );
        let stbl = atom(b"stbl", &[stsd, stsc, stsz, co64].concat());
        let moov = atom(
            b"moov",
            &atom(b"trak", &atom(b"mdia", &atom(b"minf", &stbl))),
        );
        let mut preview_header = vec![0; 12];
        preview_header.extend_from_slice(&(small.len() as u32).to_be_bytes());
        let preview = atom(b"PRVW", &[preview_header, small.clone()].concat());
        let uuid = atom(
            b"uuid",
            &[PREVIEW_UUID.to_vec(), vec![0; 8], preview].concat(),
        );
        // Extended-size ftyp and size-zero mdat exercise both BMFF forms.
        let ftyp = [
            1u32.to_be_bytes().as_slice(),
            b"ftyp",
            24u64.to_be_bytes().as_slice(),
            b"crx \0\0\0\0",
        ]
        .concat();
        [
            ftyp,
            moov,
            uuid,
            vec![0, 0, 0, 0, b'm', b'd', b'a', b't'],
            large.clone(),
        ]
        .concat()
    };
    let offset = (build(0, true).len() - large.len()) as u64;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("declared.cr3");
    for (offset, is_jpeg, expected) in [
        (offset, true, &large),
        (offset - 1, true, &small),
        (offset, false, &small),
    ] {
        std::fs::write(&path, build(offset, is_jpeg)).unwrap();
        let packet = read_embedded_preview_packet(&path).unwrap();
        assert_eq!(packet.format, EmbeddedPreviewFormat::Cr3);
        assert_eq!(packet.jpeg_bytes.as_ref(), expected.as_slice());
    }
    let mut bytes = build(offset, true);
    bytes[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert!(read_embedded_preview_packet(&path).is_none());
}
