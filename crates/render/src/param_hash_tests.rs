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

/// Every upstream slider family must invalidate.
#[test]
fn each_upstream_edit_changes_the_hash() {
    let base = DevelopSettings::default();
    let h0 = checkpoint_params_hash(&base);
    // local test table type; a type alias wouldn't improve clarity
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, Box<dyn Fn(&mut DevelopSettings)>)> = vec![
        ("temperature", Box::new(|a| a.temperature = 6500)),
        ("tint", Box::new(|a| a.tint = 12)),
        ("texture", Box::new(|a| a.texture = 40)),
        ("clarity", Box::new(|a| a.clarity = 25)),
        ("dehaze", Box::new(|a| a.dehaze = 30)),
        (
            "noise_reduction",
            Box::new(|a| a.noise_reduction.luminance = 50),
        ),
        (
            "color_noise_reduction",
            Box::new(|a| a.color_noise_reduction.amount = 40),
        ),
        (
            "defringe",
            Box::new(|a| {
                a.lens_corrections.defringe.enable_purple = true;
                a.lens_corrections.defringe.purple_amount = 60.0;
            }),
        ),
        (
            "capture_sharpen_early",
            Box::new(|a| {
                a.capture_sharpen.early_pipeline = true;
                a.capture_sharpen.amount = 60;
            }),
        ),
    ];
    for (name, edit) in cases {
        let mut adj = base.clone();
        edit(&mut adj);
        assert_ne!(
            h0,
            checkpoint_params_hash(&adj),
            "upstream edit '{name}' must invalidate the spatial checkpoint"
        );
    }
}

/// Every economic slider family (the pre-clarity block) must invalidate the
/// economic cut.
#[test]
fn each_economic_edit_changes_the_economic_hash() {
    let base = DevelopSettings::default();
    let h0 = economic_params_hash(&base);
    // local test table type; a type alias wouldn't improve clarity
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, Box<dyn Fn(&mut DevelopSettings)>)> = vec![
        ("temperature", Box::new(|a| a.temperature = 6500)),
        ("tint", Box::new(|a| a.tint = 12)),
        (
            "noise_reduction",
            Box::new(|a| a.noise_reduction.luminance = 50),
        ),
        (
            "color_noise_reduction",
            Box::new(|a| a.color_noise_reduction.amount = 40),
        ),
        (
            "defringe",
            Box::new(|a| {
                a.lens_corrections.defringe.enable_purple = true;
                a.lens_corrections.defringe.purple_amount = 60.0;
            }),
        ),
        (
            "capture_sharpen_early",
            Box::new(|a| {
                a.capture_sharpen.early_pipeline = true;
                a.capture_sharpen.amount = 60;
            }),
        ),
        (
            "camera_profile",
            Box::new(|a| a.camera_profile = redlnx_common::CameraProfile::CanonStandard),
        ),
    ];
    for (name, edit) in cases {
        let mut adj = base.clone();
        edit(&mut adj);
        assert_ne!(
            h0,
            economic_params_hash(&adj),
            "economic edit '{name}' must invalidate the economic cut"
        );
    }
}
