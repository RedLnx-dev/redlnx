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
fn decode_outputs_maps_bbox_to_original_space() {
    let tensors = vec![
        YunetTensor {
            name: "cls_8".to_string(),
            values: vec![0.01, 0.02, 0.03, 0.9],
        },
        YunetTensor {
            name: "obj_8".to_string(),
            values: vec![0.9, 0.9, 0.9, 0.9],
        },
        YunetTensor {
            name: "bbox_8".to_string(),
            values: vec![0.0; 16],
        },
        YunetTensor {
            name: "kps_8".to_string(),
            values: vec![0.0; 30]
                .into_iter()
                .chain([-0.25, -0.25, 0.25, -0.25, 0.0, 0.0, -0.25, 0.25, 0.25, 0.25])
                .collect(),
        },
    ];
    let detections = decode_yunet_outputs(
        &tensors,
        PreprocessMeta {
            original_width: 16.0,
            original_height: 16.0,
            scale_x: 1.0,
            scale_y: 1.0,
        },
        InputSize {
            width: 16,
            height: 16,
        },
        0.35,
        0.45,
    );

    assert_eq!(detections.len(), 1);
    assert_eq!(detections[0].score, 0.9);
    assert_eq!(detections[0].bbox, [0.25, 0.25, 0.5, 0.5]);
    assert!(detections[0].landmarks.is_some());
}
