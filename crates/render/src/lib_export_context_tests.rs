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
use operators::detail::noise_reduction::SensorNoise;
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

/// The sensor noise the NR operator resolves for a frame, matching
/// `op_table::nr_ported` from a context.
fn resolved_noise(ctx: &RenderContext) -> SensorNoise {
    SensorNoise::for_frame(
        ctx.camera_make.as_deref(),
        ctx.camera_model.as_deref(),
        ctx.iso,
        None,
    )
}

/// The same file resolves the same sensor noise model on both sides: the
/// develop context is `render_session`'s (session EXIF), the export's comes
/// from [`export_context`]. An export dropping the capture identity would use
/// the fallback noise model instead of the camera/ISO profile the preview uses.
#[test]
fn export_seeds_the_same_noise_reduction_as_the_develop_session() {
    let exif = shot_at(3200);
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
        resolved_noise(&export),
        resolved_noise(&develop),
        "export and develop resolved different sensor noise for one file"
    );

    // The capture identity must actually move the sensor noise model, or the
    // equality above is two fallbacks agreeing on nothing.
    let starved = RenderContext::default();
    assert!(
        resolved_noise(&export).b > resolved_noise(&starved).b,
        "a known high ISO must resolve higher sensor noise than the fallback"
    );
}
