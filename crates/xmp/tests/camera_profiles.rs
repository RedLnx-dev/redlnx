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

use redlnx_common::CameraProfile;
use redlnx_xmp::xmp_parser::parse_xmp_content;
use redlnx_xmp::{XmpWriter, parse_xmp};

#[test]
fn profile_spelling_survives_unrelated_edits_and_saved_state() {
    let dir = tempfile::tempdir().unwrap();
    for (make, name) in [
        ("SONY", "Camera B&amp;W"),
        ("Leica", "Camera Monochrome HC"),
        ("Panasonic", "Camera L.Monochrome D"),
        ("Olympus", "Camera Monotone"),
        ("Fujifilm", "Camera ACROS + G Filter"),
        ("Canon", "Adobe Color"),
        ("Canon", "My portrait &amp; custom profile"),
    ] {
        let xml = format!(r#"<rdf:Description tiff:Make="{make}" crs:CameraProfile="{name}"/>"#);
        let original = parse_xmp_content(&xml).unwrap();
        let mut edited = serde_json::from_value::<redlnx_common::DevelopSettings>(
            serde_json::to_value(&original).unwrap(),
        )
        .unwrap();
        edited.exposure = 0.75;
        let path = dir.path().join(format!("{make}.xmp"));
        std::fs::write(&path, &xml).unwrap();
        XmpWriter::new().write(&path, &edited).unwrap();
        let reread = parse_xmp(&path).unwrap();
        assert_eq!(reread.camera_profile_source, original.camera_profile_source);
        assert_eq!(reread.camera_profile, original.camera_profile);
        assert_eq!(reread.exposure, 0.75);

        edited.camera_profile = CameraProfile::ColorlessLnx;
        XmpWriter::new().write(&path, &edited).unwrap();
        assert_eq!(
            parse_xmp(&path).unwrap().camera_profile,
            CameraProfile::ColorlessLnx
        );
    }
}
