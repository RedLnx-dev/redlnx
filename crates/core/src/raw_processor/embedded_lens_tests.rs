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
#[ignore = "workstation RAW qualification; run deliberately on the Windows box"]
fn sony_and_fuji_real_header_cost_and_presence() {
    // The RAWs live outside the repository, under this folder.
    let Some(dir) = std::env::var_os("REDLNX_FIXTURES_DIR") else {
        eprintln!("[embedded-lens] SKIP: REDLNX_FIXTURES_DIR unset");
        return;
    };
    for raw in [
        "pairing_lightroom_redlnx_smoke/RAW_IMAGES/DSC02019.ARW",
        "CAMERE VARIE/DSC04369.ARW",
        "CAMERE VARIE/FOTOXH2PELLICOLE/DAN24026.RAF",
        "pairing_lightroom_redlnx_smoke/RAW_IMAGES/DSCF3611.RAF",
        "CAMERE VARIE/nuove_camere/DAN24542.RAF",
    ] {
        let path = &Path::new(&dir).join(raw);
        assert!(
            path.exists(),
            "required RAW fixture absent: {}",
            path.display()
        );
        let start = std::time::Instant::now();
        let correction = read_embedded_lens(path).expect("camera optical metadata");
        println!(
            "[embedded-lens] {} header {:?} correction {:?}",
            path.display(),
            start.elapsed(),
            correction
        );
        assert!(correction.distortion.is_some());
        assert!(correction.has_ca());
        assert!(correction.vignetting.is_some());
        if path.file_name().and_then(|name| name.to_str()) == Some("DSC04369.ARW") {
            assert!(matches!(
                read_camera_preview_distortion(path),
                Some(CameraPreviewDistortion::Unapplied(_))
            ));
            assert_eq!(correction.distortion.unwrap().count, 11);
            assert_eq!(correction.ca_red.unwrap().count, 11);
            assert_eq!(correction.ca_blue.unwrap().count, 11);
            assert_eq!(correction.vignetting.unwrap().count, 11);
        } else if path.file_name().and_then(|name| name.to_str()) == Some("DAN24026.RAF") {
            // Viltrox AF 27/1.2 XF writes an identity distortion table.
            assert_eq!(read_camera_preview_distortion(path), None);
        } else if path.file_name().and_then(|name| name.to_str()) == Some("DSCF3611.RAF") {
            assert_eq!(
                read_camera_preview_distortion(path),
                Some(CameraPreviewDistortion::InCamera),
                "XF16-55 camera JPEG carries the in-camera correction"
            );
        } else if path.file_name().and_then(|name| name.to_str()) == Some("DAN24542.RAF") {
            assert_eq!(
                read_camera_preview_distortion(path),
                Some(CameraPreviewDistortion::Unverified),
                "Sigma 17-40 camera JPEG matches neither developed frame"
            );
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("ARW") {
            assert_eq!(
                read_camera_preview_distortion(path),
                Some(CameraPreviewDistortion::InCamera)
            );
        }
    }
}
