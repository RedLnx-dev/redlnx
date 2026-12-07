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
use redlnx_common::PhotoGenre;
use std::path::PathBuf;

fn pack_with_maps(insertion_order: &[&str]) -> StyleProfile {
    let mut pack = StyleProfile::new(
        "Hash Pack".to_string(),
        PhotoGenre::Wedding,
        PathBuf::from("model.onnx"),
    );
    pack.id = Default::default();
    pack.created_at = "2026-07-06T00:00:00Z".to_string();
    pack.pack_id = Some("pack-hash-test".to_string());
    pack.sample_adjustments.exposure = 0.4;
    // Pin the wall-clock default: this test compares two separately
    // constructed packs, and only map ordering may differ between them.
    pack.training_info.training_date = "2026-07-06T00:00:00Z".to_string();
    // Populate a HashMap-backed field in caller-chosen insertion order:
    // the canonical form must not depend on it.
    let mut model = redlnx_common::AdaptiveRegressionModel::default();
    for key in insertion_order {
        model.global_look.insert(key.to_string(), 0.0);
    }
    pack.adaptive_model = Some(model);
    pack
}

/// Volatile fields are excluded by declaration; applicative content is not.
#[test]
fn volatile_fields_do_not_move_the_hash_but_content_does() {
    let pack = pack_with_maps(&["exposure"]);

    let mut touched = pack.clone();
    touched.last_used = Some("2026-07-06T12:00:00Z".to_string());
    touched.model_path = PathBuf::from("C:/elsewhere/model.onnx");
    assert_eq!(canonical_pack_hash(&pack), canonical_pack_hash(&touched));

    let mut edited = pack.clone();
    edited.sample_adjustments.contrast = 42;
    assert_ne!(canonical_pack_hash(&pack), canonical_pack_hash(&edited));
}
