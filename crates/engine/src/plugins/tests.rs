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
use redlnx_common::plugins::{PluginEntry, PluginImageFormat, PluginSlot};
use std::sync::atomic::AtomicBool;

fn fixture(root: &Path, args: Vec<String>) -> InstalledPlugin {
    let directory = root.join("plugin");
    std::fs::create_dir_all(&directory).unwrap();
    #[cfg(unix)]
    let source = PathBuf::from("/bin/sh");
    #[cfg(windows)]
    let source = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/cmd.exe");
    let executable = directory.join(if cfg!(windows) {
        "fixture.exe"
    } else {
        "fixture"
    });
    std::fs::copy(source, &executable).unwrap();
    let manifest = PluginManifest {
        id: "fixture".into(),
        name: "Fixture".into(),
        version: "1".into(),
        license: "test fixture".into(),
        source_url: String::new(),
        image_format: PluginImageFormat::Png16,
        entries: BTreeMap::from([(
            platform().into(),
            PluginEntry {
                executable: PluginAsset {
                    file: executable.file_name().unwrap().to_str().unwrap().into(),
                    blake3: hash_file(&executable).unwrap(),
                },
                args,
                files: Vec::new(),
                adapter: None,
            },
        )]),
        capabilities: vec![PluginSlot::Upscale],
        models: Vec::new(),
        parameters: BTreeMap::new(),
    };
    std::fs::write(
        directory.join("plugin.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    load(&directory).unwrap()
}

#[tokio::test]
async fn failed_and_crashed_plugins_clean_handoff_and_bad_pins_or_licenses_are_refused() {
    let scratch = tempfile::tempdir().unwrap();
    let app_data = scratch.path().join("app-data");
    #[cfg(unix)]
    let args = vec![
        "-c".into(),
        "printf '{\"error\":\"fixture failure\"}\\n'; exit 7".into(),
    ];
    #[cfg(windows)]
    let args = vec![
        "/C".into(),
        "echo {\"error\":\"fixture failure\"} & exit /B 7".into(),
    ];
    let plugin = fixture(scratch.path(), args);
    let selection = PluginSelection {
        plugin_id: "fixture".into(),
        slot: PluginSlot::Upscale,
        parameters: BTreeMap::new(),
    };
    let cancelled = AtomicBool::new(false);
    let failure = run(
        &plugin,
        &selection,
        &app_data,
        b"fixture image",
        &cancelled,
        &|_| {},
        None,
    )
    .await
    .unwrap_err();
    assert!(!failure.is_empty());
    assert_eq!(
        std::fs::read_dir(app_data.join("plugin-jobs"))
            .unwrap()
            .count(),
        0
    );
    #[cfg(unix)]
    let args = vec!["-c".into(), "kill -KILL $$".into()];
    #[cfg(windows)]
    let args = vec!["/C".into(), "exit /B 17".into()];
    let plugin = fixture(scratch.path(), args);
    let crash = run(
        &plugin,
        &selection,
        &app_data,
        b"fixture image",
        &cancelled,
        &|_| {},
        None,
    )
    .await
    .unwrap_err();
    assert!(!crash.is_empty());
    assert_eq!(
        std::fs::read_dir(app_data.join("plugin-jobs"))
            .unwrap()
            .count(),
        0
    );
    let executable = plugin
        .directory
        .join(&plugin.manifest.entries[platform()].executable.file);
    std::fs::write(&executable, b"tampered executable").unwrap();
    assert!(
        verify(&plugin, &selection)
            .unwrap_err()
            .contains("hash mismatch")
    );
    let mut manifest = plugin.manifest;
    manifest.license.clear();
    std::fs::write(
        plugin.directory.join("plugin.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(load(&plugin.directory).unwrap_err().contains("license"));
}
