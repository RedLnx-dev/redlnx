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
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn resolve_original_raw_for_training_prefers_non_dng_original() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp_dir = std::env::temp_dir().join(format!("redlnx-photo-files-{nanos}"));
    fs::create_dir_all(&temp_dir).expect("create temp dir");
    let original = temp_dir.join("IMG_0001.RAF");
    let derived = temp_dir.join("IMG_0001-Enhanced-NR.dng");
    let alt_dng = temp_dir.join("IMG_0001.dng");

    fs::write(&original, b"raw").expect("write original");
    fs::write(&derived, b"derived").expect("write derived");
    fs::write(&alt_dng, b"alt dng").expect("write alt dng");

    assert_eq!(resolve_original_raw_for_training(&derived), Some(original));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn raw_twin_owns_the_rendered_sidecar_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    for name in [
        "DSCF0001.RAF",
        "dscf0001.JPG",
        "DSCF0002.JPG",
        "DSCF0003.heic",
    ] {
        fs::write(dir.path().join(name), b"photo").expect("write photo");
    }
    let mut owners = RawSidecarOwners::default();

    assert!(owners.owns_sidecar_of(&dir.path().join("dscf0001.JPG")));
    assert!(!owners.owns_sidecar_of(&dir.path().join("DSCF0001.RAF")));
    assert!(!owners.owns_sidecar_of(&dir.path().join("DSCF0002.JPG")));
    assert!(!owners.owns_sidecar_of(&dir.path().join("DSCF0003.heic")));
}
