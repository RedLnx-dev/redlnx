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
fn mask_engine_settings_survive_the_persisted_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("runtime_settings.json");

    let mut settings = RuntimeSettings {
        mask_engine: "light".to_string(),
        light_matting_model: "modnet".to_string(),
        ..Default::default()
    };
    save_runtime_settings(&path, &settings).expect("save");
    let reread = load_runtime_settings(&path);
    assert_eq!(reread.mask_engine, "light");
    assert_eq!(reread.light_matting_model, "modnet");

    // Pre-existing settings file without the new keys: defaults, no reset.
    std::fs::write(&path, br#"{"device":"cpu","batchSize":8,"workers":2,"hddSafe":false,"overwritePolicy":"merge","backupXmp":true,"theme":"carbon"}"#)
            .expect("write legacy");
    let legacy = load_runtime_settings(&path);
    assert_eq!(legacy.device, "cpu");
    assert_eq!(legacy.mask_engine, "auto");
    assert_eq!(legacy.light_matting_model, "rvm");

    // A corrupted value normalizes instead of leaking downstream.
    settings.mask_engine = "LIGHTEST".to_string();
    assert_eq!(settings.normalized().mask_engine, "auto");
}
