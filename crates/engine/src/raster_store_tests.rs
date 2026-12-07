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

/// A snapshot taken before a re-bind keeps resolving the OLD raster (the
/// in-flight render is consistent); the next snapshot sees the new one.
/// Bindings move; entries never change under a reader.
#[test]
fn snapshot_is_immutable_under_rebinding() {
    let store = RasterStore::new();
    let old_id = store.upload(2, 1, vec![1.0, 0.0]);
    store.bind_kind(SemanticMaskKind::Subject, old_id);
    let before = store.snapshot();
    let owned_before = before
        .owned_raster("any", SemanticMaskKind::Subject)
        .unwrap();
    let entry_before = store
        .get(&RasterId(owned_before.content_id.clone()))
        .unwrap();
    assert!(std::ptr::eq(
        owned_before.data.view().weights.as_ptr(),
        entry_before.weights.as_ptr()
    ));

    let new_id = store.upload(2, 1, vec![0.0, 1.0]);
    store.bind_kind(SemanticMaskKind::Subject, new_id);
    let owned_after = store
        .snapshot()
        .owned_raster("any", SemanticMaskKind::Subject)
        .unwrap();
    assert_ne!(owned_before.content_id, owned_after.content_id);
    assert_eq!(owned_before.data.view().weights, &[1.0, 0.0]);
    assert_eq!(owned_after.data.view().weights, &[0.0, 1.0]);

    assert_eq!(
        before
            .raster("any", SemanticMaskKind::Subject)
            .expect("still bound")
            .weights,
        &[1.0, 0.0],
        "an existing snapshot must keep its point-in-time view"
    );
    assert_eq!(
        store
            .snapshot()
            .raster("any", SemanticMaskKind::Subject)
            .expect("re-bound")
            .weights,
        &[0.0, 1.0]
    );
}

/// End-to-end through the render seam: the snapshot feeds
/// `masks::apply_with_rasters` and a semantic mask resolves from the
/// uploaded raster — one consumer, N producers.
#[test]
fn snapshot_feeds_the_render_seam() {
    use redlnx_render::operators::detail::DetailScale;
    use redlnx_render::operators::masks;
    use redlnx_render::pipeline::LinearImage;

    let store = RasterStore::new();
    // 2x1 raster selecting only the left pixel.
    let id = store.upload(2, 1, vec![1.0, 0.0]);
    store.bind_kind(SemanticMaskKind::Sky, id);

    let sky = redlnx_common::SkyMask {
        adjustments: redlnx_common::MaskAdjustments {
            exposure: 1.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let base = [0.2_f32, 0.2, 0.2];
    let mut image = LinearImage {
        width: 2,
        height: 1,
        pixels: vec![base; 2],
    };
    masks::apply_with_rasters(
        &mut image,
        &[redlnx_common::Mask::Sky(sky)],
        DetailScale::NATIVE,
        &store.snapshot(),
    );
    assert!(
        image.pixels[0][0] > base[0] + 1e-4,
        "rastered pixel must take the +1 EV push"
    );
    assert_eq!(image.pixels[1], base, "unselected pixel must be untouched");
}
