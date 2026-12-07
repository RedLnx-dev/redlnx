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
use rawler::{
    decoders::RawMetadata,
    exif::Exif,
    formats::tiff::{Rational, SRational},
};

#[test]
#[allow(clippy::field_reassign_with_default)] // test fixture builds Exif field-by-field
fn test_map_rawler_metadata_to_common_exif() {
    let mut exif = Exif::default();
    exif.focal_length = Some(Rational::new(85, 1));
    exif.fnumber = Some(Rational::new(18, 10));
    exif.exposure_time = Some(Rational::new(1, 250));
    exif.iso_speed = Some(1600);
    exif.exposure_bias = Some(SRational::new(-1, 3));
    exif.lens_model = Some("XF56mmF1.2 R WR".to_string());
    exif.lens_make = Some("Fujifilm".to_string());
    exif.orientation = Some(1);
    // EXIF WhiteBalance code 0 = Auto (the value rawler returns on RAF).
    exif.white_balance = Some(0);

    let metadata = RawMetadata {
        exif,
        model: "X-T5".to_string(),
        make: "FUJIFILM".to_string(),
        lens: None,
        unique_image_id: None,
        rating: None,
    };

    let mapped = map_rawler_metadata(metadata);
    assert_eq!(mapped.make.as_deref(), Some("FUJIFILM"));
    assert_eq!(mapped.model.as_deref(), Some("X-T5"));
    assert_eq!(mapped.lens.as_deref(), Some("XF56mmF1.2 R WR"));
    assert_eq!(mapped.lens_make.as_deref(), Some("Fujifilm"));
    assert_eq!(mapped.iso, Some(1600));
    assert!((mapped.focal_length.unwrap_or_default() - 85.0).abs() < 0.01);
    assert!((mapped.aperture.unwrap_or_default() - 1.8).abs() < 0.01);
    assert!((mapped.shutter_speed.unwrap_or_default() - 0.004).abs() < 0.0001);
    assert!(mapped.exposure_compensation.unwrap_or_default() < 0.0);
    // white_balance decodes to "Auto", not raw "0"; raw_format is left None
    // here — the caller (extract_exif_via_rawler) stamps it from the path
    // extension.
    assert_eq!(mapped.white_balance.as_deref(), Some("Auto"));
    assert_eq!(mapped.raw_format, None);
}
