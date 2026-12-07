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
fn offline_cache_rejects_partial_install_without_fetching_or_changing_weights() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "redlnx-clip-offline-{}-{nonce}",
        std::process::id()
    ));
    let error = ensure_model_cache(
        DEFAULT_CLIP_MODEL,
        dir.clone(),
        None,
        CacheScope::Full,
        REQUIRED_FILES,
    )
    .unwrap_err();
    assert!(error.to_string().contains("not fully installed"));
    assert!(!dir.exists());
    for tower in ["visual", "textual"] {
        std::fs::create_dir_all(dir.join(tower)).unwrap();
        std::fs::write(dir.join(tower).join("model.onnx"), b"existing weights").unwrap();
    }
    let error = ensure_model_cache(
        DEFAULT_CLIP_MODEL,
        dir.clone(),
        None,
        CacheScope::Full,
        REQUIRED_FILES,
    )
    .unwrap_err();
    assert!(error.to_string().contains("not fully installed"));
    for tower in ["visual", "textual"] {
        assert_eq!(
            std::fs::read(dir.join(tower).join("model.onnx")).unwrap(),
            b"existing weights"
        );
    }
    assert!(!dir.join("config.json").exists());
    std::fs::remove_dir_all(&dir).unwrap();
    // Tiny checksummed files exercise both scopes without model weights.
    const TEST_SHA: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    const TEST_FILES: &[RequiredFile] = &[
        RequiredFile {
            path: "config.json",
            sha256: TEST_SHA,
        },
        RequiredFile {
            path: "visual/model.onnx",
            sha256: TEST_SHA,
        },
        RequiredFile {
            path: "visual/preprocess_cfg.json",
            sha256: TEST_SHA,
        },
        RequiredFile {
            path: "textual/model.onnx",
            sha256: TEST_SHA,
        },
        RequiredFile {
            path: "textual/tokenizer.json",
            sha256: TEST_SHA,
        },
    ];
    for file in TEST_FILES
        .iter()
        .filter(|file| CacheScope::Text.includes(file.path))
    {
        let path = dir.join(file.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"test").unwrap();
    }

    ensure_model_cache(
        DEFAULT_CLIP_MODEL,
        dir.clone(),
        None,
        CacheScope::Text,
        TEST_FILES,
    )
    .unwrap();
    assert!(
        CacheScope::Text
            .marker(&dir, DEFAULT_CLIP_REVISION)
            .is_file()
    );
    assert!(
        !CacheScope::Full
            .marker(&dir, DEFAULT_CLIP_REVISION)
            .exists()
    );
    ensure_model_cache(
        DEFAULT_CLIP_MODEL,
        dir.clone(),
        None,
        CacheScope::Text,
        TEST_FILES,
    )
    .unwrap();
    let error = ensure_model_cache(
        DEFAULT_CLIP_MODEL,
        dir.clone(),
        None,
        CacheScope::Full,
        TEST_FILES,
    )
    .unwrap_err();
    assert!(error.to_string().contains("not fully installed"));
    assert!(dir.join("textual/model.onnx").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clip_checksum_mismatch_removes_file() {
    let path = std::env::temp_dir().join(format!(
        "redlnx-clip-checksum-test-{}-model.onnx",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    std::fs::write(&path, b"tampered").unwrap();

    let error = verify_sha256(
        &path,
        "0000000000000000000000000000000000000000000000000000000000000000",
    )
    .unwrap_err();

    assert!(error.to_string().contains("checksum mismatch"));
    assert!(!path.exists());
}
