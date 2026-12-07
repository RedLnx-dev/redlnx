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

//! Golden round-trip test for the AI raw-denoise setting on the sidecar.
//!
//! The denoised pixels live in a regenerable collateral; the sidecar is the
//! only place the instruction lives. If the switch or the blend did not survive
//! parse -> write -> parse, a reopen on a machine without that collateral would
//! silently render the photo un-denoised.

use super::*;
use crate::xmp_parser::parse_xmp;
use redlnx_common::DevelopSettings;

#[test]
fn ai_denoise_model_switch_and_strength_survive_parse_write_parse() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("photo.xmp");

    for model in [
        redlnx_common::AiDenoiseModel::TreeNet,
        redlnx_common::AiDenoiseModel::Ansel,
        redlnx_common::AiDenoiseModel::RawNind,
    ] {
        let mut written = DevelopSettings::default();
        written.ai_denoise.model = model;
        written.ai_denoise.enabled = true;
        written.ai_denoise.strength = 62.5;
        XmpWriter::new()
            .write(&path, &written)
            .expect("sidecar written");

        let reparsed = parse_xmp(&path).expect("sidecar parsed");
        assert!(reparsed.ai_denoise.enabled, "the switch must survive");
        assert_eq!(reparsed.ai_denoise.strength, 62.5);
        assert_eq!(reparsed.ai_denoise.render_strength(), 0.625);
        assert_eq!(reparsed.ai_denoise.model, model);

        XmpWriter::new()
            .write(&path, &reparsed)
            .expect("sidecar rewritten");
        assert_eq!(
            parse_xmp(&path).expect("sidecar reparsed").ai_denoise,
            written.ai_denoise,
            "a second save must not drift the setting"
        );
    }
}
