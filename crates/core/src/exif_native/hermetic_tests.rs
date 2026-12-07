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

/// Builds a little- or big-endian TIFF with one offset-stored ASCII value, one
/// inline SHORT, and a sub-IFD, so a truncation can land in any of the three
/// places the walk bounds-checks.
fn container(little_endian: bool) -> Vec<u8> {
    let u16_bytes = |value: u16| match little_endian {
        true => value.to_le_bytes(),
        false => value.to_be_bytes(),
    };
    let u32_bytes = |value: u32| match little_endian {
        true => value.to_le_bytes(),
        false => value.to_be_bytes(),
    };
    let make = b"A CAMERA MAKER\0";
    // header 8 | root: count 2 + 3*12 + next 4 | exif IFD: count 2 + 12 + next 4 | ascii
    let root_at = 8u32;
    let exif_ifd_at = root_at + 2 + 3 * 12 + 4;
    let ascii_at = exif_ifd_at + 2 + 12 + 4;

    let mut bytes = Vec::new();
    bytes.extend_from_slice(match little_endian {
        true => b"II\x2a\0",
        false => b"MM\0\x2a",
    });
    bytes.extend_from_slice(&u32_bytes(root_at));

    let entry = |bytes: &mut Vec<u8>, tag: u16, kind: u16, count: u32, payload: [u8; 4]| {
        bytes.extend_from_slice(&u16_bytes(tag));
        bytes.extend_from_slice(&u16_bytes(kind));
        bytes.extend_from_slice(&u32_bytes(count));
        bytes.extend_from_slice(&payload);
    };
    bytes.extend_from_slice(&u16_bytes(3));
    entry(&mut bytes, 0x10f, 2, make.len() as u32, u32_bytes(ascii_at));
    let mut orientation = [0u8; 4];
    orientation[..2].copy_from_slice(&u16_bytes(8));
    entry(&mut bytes, 0x112, 3, 1, orientation);
    entry(&mut bytes, 0x8769, 4, 1, u32_bytes(exif_ifd_at));
    bytes.extend_from_slice(&u32_bytes(0));

    bytes.extend_from_slice(&u16_bytes(1));
    let mut color_space = [0u8; 4];
    color_space[..2].copy_from_slice(&u16_bytes(1));
    entry(&mut bytes, 0xa001, 3, 1, color_space);
    bytes.extend_from_slice(&u32_bytes(0));

    bytes.extend_from_slice(make);
    bytes
}

/// Missing EXIF and malformed HEIF must remain distinct after demux, and both
/// file-offset and idat extents must yield the same fields as the oracle.
#[test]
fn isobmff_metadata_matches_the_oracle() {
    fn boxed(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = ((data.len() + 8) as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(data);
        bytes
    }
    let payload = container(true);
    let mut block = 0u32.to_be_bytes().to_vec();
    block.extend_from_slice(&payload);
    let ftyp = boxed(b"ftyp", b"heic\0\0\0\0heicmif1");
    let mut iinf = b"\0\0\0\0\0\x01".to_vec();
    iinf.extend_from_slice(&boxed(b"infe", b"\x02\0\0\0\0\x01\0\0Exif"));
    for method in [0u16, 1] {
        let iloc = |offset: u32| {
            let mut data = b"\x01\0\0\0\x44\0\0\x01\0\x01".to_vec();
            data.extend_from_slice(&method.to_be_bytes());
            data.extend_from_slice(b"\0\0\0\x01");
            data.extend_from_slice(&offset.to_be_bytes());
            data.extend_from_slice(&(block.len() as u32).to_be_bytes());
            boxed(b"iloc", &data)
        };
        let mut meta = vec![0; 4];
        meta.extend_from_slice(&boxed(b"iinf", &iinf));
        meta.extend_from_slice(&iloc(0));
        if method == 1 {
            meta.extend_from_slice(&boxed(b"idat", &block));
        }
        let offset = (ftyp.len() + meta.len() + 8 + 8) as u32;
        if method == 0 {
            meta.truncate(4 + boxed(b"iinf", &iinf).len());
            meta.extend_from_slice(&iloc(offset));
        }
        let mut bytes = ftyp.clone();
        bytes.extend_from_slice(&boxed(b"meta", &meta));
        if method == 0 {
            bytes.extend_from_slice(&boxed(b"mdat", &block));
        }
        let reference = exif::Reader::new()
            .read_from_container(&mut std::io::Cursor::new(&bytes))
            .unwrap();
        let native = parse_container(&bytes).unwrap();
        for (ours, theirs) in native.fields().zip(reference.fields()) {
            assert_eq!(ours.tag.to_string(), theirs.tag.to_string());
            assert_eq!(ours.display_value(), theirs.display_value().to_string());
        }
        assert_eq!(native.fields().len(), reference.fields().len());
        bytes.truncate(bytes.len() - 1);
        assert!(parse_container(&bytes).is_err());
    }
    assert!(matches!(
        parse_container(&ftyp),
        Err(Error::NotFound("HEIF"))
    ));
}
