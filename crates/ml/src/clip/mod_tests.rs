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

fn poison_textual_session(engine: &SiglipTextual) {
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = engine.session.lock().expect("lock textual session");
        panic!("poison textual session");
    }));
    assert!(poisoned.is_err());
    assert!(engine.session.is_poisoned());
}

#[test]
fn poisoned_textual_session_recovers_without_provider_change_ort() {
    if std::env::var("REDLNX_CLIP_TEST").is_err() {
        return;
    }
    crate::bootstrap_ort_for_cli().expect("bootstrap the managed ONNX Runtime");
    match crate::spawn_onnx_inference_thread("clip-poison-recovery", || {
        let model_dir = clip_cache_dir(DEFAULT_CLIP_MODEL);
        let config: ClipConfig =
            read_json(&model_dir.join("config.json")).expect("read CLIP config");
        let mut engine =
            SiglipTextual::load_with_config(&model_dir, &config).expect("load CLIP text tower");
        let original_ep = engine.ep();
        let first = engine.embed_text("una fotografia").expect("embed text");

        poison_textual_session(&engine);
        let recovered = engine
            .embed_text("una fotografia")
            .expect("recover textual session");
        assert_eq!(engine.ep(), original_ep);
        assert!(
            first
                .iter()
                .zip(&recovered)
                .all(|(a, b)| (a - b).abs() <= 1e-5)
        );

        poison_textual_session(&engine);
        engine.ep = "unexpected-test-provider".to_string();
        let error = engine
            .embed_text("una fotografia")
            .expect_err("provider drift must fail loudly")
            .to_string();
        assert!(error.contains("unexpected-test-provider"));
        assert!(error.contains(&original_ep));
    })
    .expect("spawn CLIP poison recovery thread")
    .join()
    {
        Ok(()) => {}
        Err(payload) => std::panic::resume_unwind(payload),
    }
}
