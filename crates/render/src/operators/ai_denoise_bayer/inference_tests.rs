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
fn fixed_graph_contract_rejects_dtype_and_shape_before_inference() {
    let valid_input = [1, 4, 512, 512];
    let valid_output = [1, 3, 1024, 1024];
    assert!(
        validate_contract_parts(
            Some(TensorElementType::Float32),
            Some(TensorElementType::Float32),
            Some(&valid_input),
            Some(&valid_output),
        )
        .is_ok()
    );
    assert!(
        validate_contract_parts(
            Some(TensorElementType::Int16),
            Some(TensorElementType::Float32),
            Some(&valid_input),
            Some(&valid_output),
        )
        .is_err()
    );
    assert!(
        validate_contract_parts(
            Some(TensorElementType::Float32),
            Some(TensorElementType::Float32),
            Some(&[1, 4, 256, 256]),
            Some(&valid_output),
        )
        .is_err()
    );
    assert!(
        validate_contract_parts(
            Some(TensorElementType::Float32),
            Some(TensorElementType::Float32),
            Some(&valid_input),
            Some(&[1, 3, 512, 512]),
        )
        .is_err()
    );
}
