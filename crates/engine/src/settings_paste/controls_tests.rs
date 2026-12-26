#![allow(clippy::field_reassign_with_default)]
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
fn granular_merge_preserves_exposure_crop_and_unselected_lens_fields() {
    let mut source = DevelopSettings::default();
    source.temperature = 4200;
    source.tint = 12;
    source.exposure = 2.0;
    source.transform.rotation = 3.5;
    source.transform.crop.left = 0.3;
    source.lens_corrections.distortion_amount = 40.0;
    source.lens_corrections.vignetting_amount = 20.0;
    let dest = DevelopSettings::default();
    let merged = merge_settings(
        &dest,
        &source,
        &[
            "basic/whiteBalance".into(),
            "geometry/rotation".into(),
            "lens/profileDistortion".into(),
        ],
    )
    .unwrap();
    assert_eq!((merged.temperature, merged.tint), (4200, 12));
    assert_eq!(merged.exposure, dest.exposure);
    assert_eq!(merged.transform.rotation, 3.5);
    assert_eq!(merged.transform.crop, dest.transform.crop);
    assert_eq!(merged.lens_corrections.distortion_amount, 40.0);
    assert_eq!(
        merged.lens_corrections.vignetting_amount,
        dest.lens_corrections.vignetting_amount
    );
}

#[test]
fn white_balance_copy_clears_absent_source_offsets_only() {
    let mut dest = DevelopSettings::default();
    dest.incremental_temperature = Some(17.0);
    let merged = merge_settings(
        &dest,
        &DevelopSettings::default(),
        &["basic/whiteBalance".into()],
    )
    .unwrap();
    assert_eq!(merged.incremental_temperature, None);
}

#[test]
fn a_straighten_a_sidecar_carries_in_the_crop_is_pasted_without_the_crop() {
    let mut source = DevelopSettings::default();
    source.transform.crop.angle = 2.5;
    source.transform.crop.left = 0.3;

    let straighten = ["geometry/rotation".to_string()];
    let merged = merge_settings(&DevelopSettings::default(), &source, &straighten).unwrap();

    assert_eq!(merged.transform.crop.angle, 2.5);
    assert_eq!(merged.transform.crop.left, 0.0);
}
