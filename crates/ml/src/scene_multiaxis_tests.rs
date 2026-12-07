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

const AXES_JSON: &str = r#"["environment","subject","animal_type","event"]"#;
const OUTPUTS_JSON: &str =
    r#"["logits_environment","logits_subject","logits_animal_type","logits_event"]"#;
const VALUES_JSON: &str = r#"{
    "environment":["indoor","urban","landscape","forest","water","underwater","sky-aerial","outdoor"],
    "subject":["person","animal","food","object","architecture","nature-scape","document"],
    "animal_type":["wild","captive","pet","farm"],
    "event":["none","wedding","ritual-ceremony","concert","sport","performing-arts","family-celebration","party","business","photojournalism"]
}"#;
const KINDS_JSON: &str =
    r#"{"environment":"softmax","subject":"multilabel","animal_type":"softmax","event":"softmax"}"#;

fn core_spec() -> MultiAxisSpec {
    build_spec(
        Some(MULTI_AXIS_MODEL_KIND),
        Some(AXES_JSON),
        Some(OUTPUTS_JSON),
        Some(VALUES_JSON),
        Some(KINDS_JSON),
        None,
        Some("224"),
    )
    .expect("spec builds")
    .expect("is multi-axis")
}

// ---- decode_logits ----

fn one_hot(n: usize, hot: usize, hi: f32) -> Vec<f32> {
    let mut v = vec![0.0; n];
    v[hot] = hi;
    v
}

#[test]
fn decode_event_drives_projection_and_margin() {
    let spec = core_spec();
    let mut raw = HashMap::new();
    raw.insert("logits_environment".to_string(), one_hot(8, 0, 10.0)); // indoor
    let mut subject = vec![-10.0; 7];
    subject[0] = 10.0; // person
    raw.insert("logits_subject".to_string(), subject);
    raw.insert("logits_animal_type".to_string(), one_hot(4, 0, 0.0));
    // event: wedding (idx 1) dominant, concert (idx 3) runner-up.
    let mut event = vec![0.0; 10];
    event[1] = 6.0;
    event[3] = 3.0;
    raw.insert("logits_event".to_string(), event);

    let decoded = decode_logits(&spec, &raw).unwrap();
    let (scene, confidence, ranked) = project(&decoded);
    assert_eq!(scene, SceneType::Wedding);
    assert_eq!(ranked.first().map(|(s, _)| *s), Some(SceneType::Wedding));
    // a real runner-up exists so the funnel margin is meaningful.
    assert!(ranked.len() >= 2, "expected a runner-up in {ranked:?}");
    let runner_up = ranked[1].1;
    assert!(confidence > runner_up, "{confidence} !> {runner_up}");
}

// ---- logit adjustment ----

// ---- conditional sub-heads (comprehensive contract) ----

// ---- calibration temperature ----
