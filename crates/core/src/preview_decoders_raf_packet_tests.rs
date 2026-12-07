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
fn raf_packet_carries_preview_and_wb_from_one_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("packet.raf");
    let preview_offset = 128usize;
    let preview_len = MIN_EMBEDDED_JPEG_BYTES;
    let mut bytes = vec![0u8; preview_offset + preview_len];
    bytes[..15].copy_from_slice(b"FUJIFILMCCD-RAW");
    bytes[84..88].copy_from_slice(&(preview_offset as u32).to_be_bytes());
    bytes[88..92].copy_from_slice(&(preview_len as u32).to_be_bytes());
    bytes[92..96].copy_from_slice(&112u32.to_be_bytes());
    bytes[112..116].copy_from_slice(&1u32.to_be_bytes());
    bytes[116..118].copy_from_slice(&0x2ff0u16.to_be_bytes());
    bytes[118..120].copy_from_slice(&8u16.to_be_bytes());
    for (index, level) in [100u16, 200, 300, 400].into_iter().enumerate() {
        let start = 120 + index * 2;
        bytes[start..start + 2].copy_from_slice(&level.to_be_bytes());
    }
    std::fs::write(&path, bytes).unwrap();

    let packet = read_embedded_preview_packet(&path).unwrap();
    assert!(matches!(packet.format, EmbeddedPreviewFormat::Raf));
    assert_eq!(packet.jpeg_bytes.len(), preview_len);
    assert_eq!(packet.raf_wb.unwrap()[..3], [2.0, 1.0, 4.0]);
}
