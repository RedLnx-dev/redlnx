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
fn adaptive_model_roundtrip_preserves_kind_and_names() {
    let mut model = AdaptiveRegressionModel {
        feature_names: vec!["brightness".to_string(), "warmth".to_string()],
        training_samples: 7,
        ..Default::default()
    };
    model.white_balance_offsets = Some(WhiteBalanceOffsetModel {
        global_mired_offset: -12.5,
        global_tint_offset: 4.0,
        mired_regression: SliderRegressionModel {
            intercept: -12.5,
            weights: vec![0.0, 0.0],
            min: -500.0,
            max: 500.0,
        },
        tint_regression: SliderRegressionModel {
            intercept: 4.0,
            weights: vec![0.0, 0.0],
            min: -300.0,
            max: 300.0,
        },
        mired_support: SliderSupport {
            lower: -20.0,
            upper: -5.0,
        },
        tint_support: SliderSupport {
            lower: 2.0,
            upper: 7.0,
        },
        training_samples: 24,
    });

    let json = serde_json::to_string(&model).unwrap();
    let back: AdaptiveRegressionModel = serde_json::from_str(&json).unwrap();

    assert_eq!(back, model);
    assert_eq!(back.model_kind, ADAPTIVE_MODEL_KIND_LINEAR_V1);
    assert_eq!(back.schema_version, ADAPTIVE_FEATURE_SCHEMA_VERSION);
    assert_eq!(back.feature_names, model.feature_names);
}

#[test]
fn profile_family_is_flat_default_first_and_uuid_stable() {
    let mut library = StyleLibrary::new();
    let mut child = StyleProfile::new("Child".to_string(), PhotoGenre::Wedding, PathBuf::new());
    child.id = Uuid::from_u128(2);
    child.pack_id = Some("wedding".to_string());
    let mut parent = child.clone();
    parent.id = Uuid::from_u128(1);
    parent.name = "Parent".to_string();
    parent.is_pack_default = true;
    library.add_profile(parent.clone());
    let parent_before = serde_json::to_vec(library.get_profile(parent.id).unwrap()).unwrap();
    library.add_profile(child.clone());

    let ids: Vec<Uuid> = library
        .profile_family(child.id)
        .into_iter()
        .map(|profile| profile.id)
        .collect();
    assert_eq!(ids, vec![parent.id, child.id]);
    assert_eq!(
        serde_json::to_vec(library.get_profile(parent.id).unwrap()).unwrap(),
        parent_before,
        "adding a family member must not rewrite the default profile"
    );
}
