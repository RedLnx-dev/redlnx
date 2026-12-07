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

fn tiff_entry(tag: u16, kind: u16, count: u32, value: u32) -> [u8; 12] {
    let mut entry = [0u8; 12];
    entry[0..2].copy_from_slice(&tag.to_le_bytes());
    entry[2..4].copy_from_slice(&kind.to_le_bytes());
    entry[4..8].copy_from_slice(&count.to_le_bytes());
    entry[8..12].copy_from_slice(&value.to_le_bytes());
    entry
}

#[test]
fn dng_wb_reader_uses_public_ifd_tags_without_sensor_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wb.dng");
    let neutral_offset = 50u32;
    let matrix_offset = neutral_offset + 24;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"II\x2a\0");
    bytes.extend_from_slice(&8u32.to_le_bytes());
    bytes.extend_from_slice(&3u16.to_le_bytes());
    bytes.extend_from_slice(&tiff_entry(0xc628, 5, 3, neutral_offset));
    bytes.extend_from_slice(&tiff_entry(0xc65a, 3, 1, 21));
    bytes.extend_from_slice(&tiff_entry(0xc621, 10, 9, matrix_offset));
    bytes.extend_from_slice(&0u32.to_le_bytes());
    for (numerator, denominator) in [(2u32, 1u32), (1, 1), (1, 2)] {
        bytes.extend_from_slice(&numerator.to_le_bytes());
        bytes.extend_from_slice(&denominator.to_le_bytes());
    }
    for value in [1i32, 0, 0, 0, 1, 0, 0, 0, 1] {
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes.extend_from_slice(&1i32.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();

    let (wb, matrices) = read_dng_wb(&path).unwrap();
    assert_eq!(wb[..3], [0.5, 1.0, 2.0]);
    assert_eq!(matrices.get(&Illuminant::D65).unwrap().len(), 9);
}
