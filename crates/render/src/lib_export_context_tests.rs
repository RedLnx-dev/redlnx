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
use operators::detail::noise_reduction::seed_from_iso;
use redlnx_common::ExifMetadata;

fn shot_at(iso: u32) -> ExifMetadata {
    ExifMetadata {
        make: Some("Canon".to_string()),
        model: Some("Canon EOS 6D".to_string()),
        iso: Some(iso),
        orientation: Some(6),
        ..ExifMetadata::default()
    }
}

/// The amounts the NR operator receives for a frame, resolved exactly as
/// `op_table::nr_ported` resolves them from a context.
fn seeded(
    ctx: &RenderContext,
    adj: &DevelopSettings,
) -> (
    redlnx_common::NoiseReduction,
    redlnx_common::ColorNoiseReduction,
) {
    seed_from_iso(
        &adj.noise_reduction,
        &adj.color_noise_reduction,
        ctx.camera_make.as_deref(),
        ctx.camera_model.as_deref(),
        ctx.iso,
    )
}

/// The same file seeds the same noise reduction on both sides: the develop
/// context is `render_session`'s (session EXIF), the export's comes from
/// [`export_context`]. An export dropping the capture identity would lose the
/// chroma NR the preview shows, and no other test would fail.
#[test]
fn export_seeds_the_same_noise_reduction_as_the_develop_session() {
    let exif = shot_at(3200);
    let mut adj = neutral_baseline_adjustments();
    adj.color_noise_reduction.amount = 0;
    let export = export_context(&exif, &RenderOptions::default());
    let develop = RenderContext {
        max_dimension: Some(1440),
        ..RenderContext::from_exif(&exif)
    };

    assert_eq!(export.iso, exif.iso, "export must carry the capture ISO");
    assert_eq!(export.camera_make, exif.make);
    assert_eq!(export.camera_model, exif.model);
    assert_eq!(export.exif_orientation, exif.orientation);
    assert_eq!(
        seeded(&export, &adj),
        seeded(&develop, &adj),
        "export and develop resolved different NR for one file"
    );

    // The seed must actually fire, or the equality above is two passthroughs
    // agreeing on nothing.
    let starved = RenderContext::default();
    assert!(
        seeded(&export, &adj).1.amount > seeded(&starved, &adj).1.amount,
        "a known ISO must seed chroma NR above the unseeded amount"
    );
}
