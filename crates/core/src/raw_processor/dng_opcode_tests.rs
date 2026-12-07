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

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_be_bytes());
}

fn push_f32(bytes: &mut Vec<u8>, value: f32) {
    push_u32(bytes, value.to_bits());
}

fn push_f64(bytes: &mut Vec<u8>, value: f64) {
    bytes.extend_from_slice(&value.to_bits().to_be_bytes());
}

fn push_opcode(list: &mut Vec<u8>, id: u32, flags: u32, params: &[u8]) {
    push_u32(list, id);
    push_u32(list, 0x0103_0000);
    push_u32(list, flags);
    push_u32(list, params.len() as u32);
    list.extend_from_slice(params);
}

#[test]
fn parses_supported_and_unknown_opcodes_and_rejects_truncation() {
    let mut gain = Vec::new();
    for value in [0, 0, 4, 4, 0, 1, 1, 1, 1, 2] {
        push_u32(&mut gain, value);
    }
    for value in [1.0, 0.5, 0.0, 0.0] {
        push_f64(&mut gain, value);
    }
    push_u32(&mut gain, 1);
    push_f32(&mut gain, 1.0);
    push_f32(&mut gain, 2.0);

    let mut warp = Vec::new();
    push_u32(&mut warp, 1);
    for value in [1.0, 0.1, 0.0, 0.0, 0.01, -0.02] {
        push_f64(&mut warp, value);
    }
    push_f64(&mut warp, 0.5);
    push_f64(&mut warp, 0.5);

    let mut vignette = Vec::new();
    for value in [0.1, 0.2, 0.0, 0.0, 0.0, 0.5, 0.5] {
        push_f64(&mut vignette, value);
    }

    let mut list = Vec::new();
    push_u32(&mut list, 4);
    push_opcode(&mut list, 9, 0, &gain);
    push_opcode(&mut list, 1, 0, &warp);
    push_opcode(&mut list, 3, 0, &vignette);
    push_opcode(&mut list, 77, 1, &[1, 2, 3]);

    let parsed = parse_opcode_list(&list).expect("synthetic opcode list must parse");
    assert_eq!(parsed.len(), 4);
    assert!(matches!(parsed[0].kind, DngOpcodeKind::GainMap(_)));
    assert!(matches!(parsed[1].kind, DngOpcodeKind::WarpRectilinear(_)));
    assert!(matches!(
        parsed[2].kind,
        DngOpcodeKind::FixVignetteRadial(_)
    ));
    assert!(matches!(
        parsed[3].kind,
        DngOpcodeKind::Unsupported {
            id: 77,
            parameter_bytes: 3
        }
    ));
    assert!(parsed[3].optional());

    list.pop();
    assert!(parse_opcode_list(&list).is_err());
}
