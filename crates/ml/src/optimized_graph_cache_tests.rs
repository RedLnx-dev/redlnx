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

fn factors() -> GraphKeyFactors<'static> {
    GraphKeyFactors {
        model: "C:/models/birefnet_lite_fp16.onnx",
        model_len: 89_128_960,
        model_content: "9f2c",
        provider: "CUDA",
        opt_level: "Level3",
        runtime: "ort-api-24/onnxruntime.dll/18446744/1750000000",
        machine: "windows/x86_64/fisso/fma/avx2",
    }
}

/// A serialized graph is only valid for the exact situation that produced
/// it: hardware-specific layout means serving one machine's graph to
/// another is a wrong answer no test downstream would catch. Every factor
/// must therefore move the key on its own.
#[test]
fn every_factor_moves_the_cache_key() {
    let baseline = digest(&factors());
    let variants = [
        GraphKeyFactors {
            model: "C:/models/birefnet_general_fp16.onnx",
            ..factors()
        },
        GraphKeyFactors {
            model_len: 89_128_961,
            ..factors()
        },
        GraphKeyFactors {
            model_content: "9f2d",
            ..factors()
        },
        GraphKeyFactors {
            provider: "CPU",
            ..factors()
        },
        GraphKeyFactors {
            opt_level: "Level2",
            ..factors()
        },
        GraphKeyFactors {
            runtime: "ort-api-24/onnxruntime.dll/18446745/1750000000",
            ..factors()
        },
        GraphKeyFactors {
            machine: "windows/x86_64/portatile/fma/avx2",
            ..factors()
        },
        GraphKeyFactors {
            machine: "windows/x86_64/fisso/fma",
            ..factors()
        },
    ];

    let mut keys = vec![baseline.clone()];
    for variant in &variants {
        let key = digest(variant);
        assert!(
            !keys.contains(&key),
            "a changed factor produced the key {key}, already claimed by another situation"
        );
        keys.push(key);
    }
}
