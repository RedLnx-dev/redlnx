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

//! CLIP golden sanity, env-gated: set `REDLNX_CLIP_TEST=1` to run (downloads
//! the pinned model into the local cache on first use — ~3.6 GB). Asserts the
//! two towers agree: for in-repo test images, the right caption lands closer
//! than a wrong one, in Italian and English, and both towers run on CUDA.

use redlnx_ml::clip::{ClipEngine, DEFAULT_CLIP_MODEL, cosine_similarity, ensure_model_cached};
use redlnx_ml::spawn_onnx_inference_thread;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn init_ort() {
    redlnx_ml::bootstrap_ort_for_cli().expect("bootstrap the managed ONNX Runtime");
}

/// Session load and both first inferences run on the sized inference thread,
/// as in the app: a 2 MiB default stack could pass here and crash there.
#[test]
fn clip_golden_two_tower_sanity_ort() {
    if std::env::var("REDLNX_CLIP_TEST").is_err() {
        return;
    }
    init_ort();
    match spawn_onnx_inference_thread("clip-golden", two_tower_golden)
        .expect("spawn CLIP golden inference thread")
        .join()
    {
        Ok(()) => {}
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn two_tower_golden() {
    let model_dir =
        ensure_model_cached(DEFAULT_CLIP_MODEL, &redlnx_ml::download::no_progress, None)
            .expect("cache CLIP weights");
    let engine = ClipEngine::load(&model_dir).expect("load CLIP engine");
    assert_eq!(engine.embed_dim(), 1024);
    assert_eq!(
        (engine.visual_ep().as_str(), engine.textual_ep().as_str()),
        ("CUDA", "CUDA"),
        "the gate proves CUDA on both arms; a CPU fallback is a red gate, not a pass"
    );
    println!(
        "golden: ep visual {} textual {}",
        engine.visual_ep(),
        engine.textual_ep()
    );

    // A man at an outdoor party drinking from a baby bottle.
    let party = image::open(repo_root().join("tests/test_export_jpg/DAN23291.jpg"))
        .expect("open party test image");
    // A software screenshot — maximally unlike an outdoor photo of people.
    let screenshot = image::open(repo_root().join("misc/img/redlnx_screen_TRAINING.jpg"))
        .expect("open screenshot test image");

    let party_embedding = engine.embed_image(&party).expect("embed party image");
    let screenshot_embedding = engine.embed_image(&screenshot).expect("embed screenshot");

    let caption_party_it = engine
        .embed_text("un uomo che beve da un biberon a una festa all'aperto")
        .expect("embed IT caption");
    let caption_party_en = engine
        .embed_text("a man drinking from a baby bottle at an outdoor party")
        .expect("embed EN caption");
    let caption_wrong = engine
        .embed_text("una montagna innevata al tramonto")
        .expect("embed wrong caption");
    let caption_screenshot = engine
        .embed_text("a screenshot of photo editing software")
        .expect("embed screenshot caption");

    let sim = |a: &Vec<f32>, b: &Vec<f32>| cosine_similarity(a, b);

    assert!(
        sim(&party_embedding, &caption_party_it) > sim(&party_embedding, &caption_wrong),
        "IT right caption must beat wrong caption: {} vs {}",
        sim(&party_embedding, &caption_party_it),
        sim(&party_embedding, &caption_wrong),
    );
    assert!(
        sim(&party_embedding, &caption_party_en) > sim(&party_embedding, &caption_wrong),
        "EN right caption must beat wrong caption"
    );
    assert!(
        sim(&screenshot_embedding, &caption_screenshot)
            > sim(&screenshot_embedding, &caption_party_en),
        "screenshot must prefer its own caption"
    );
    assert!(
        sim(&party_embedding, &caption_party_en) > sim(&screenshot_embedding, &caption_party_en),
        "party caption must rank the party image above the screenshot"
    );

    println!(
        "golden: party/IT {:.4} party/EN {:.4} party/wrong {:.4} shot/shot {:.4} shot/party {:.4}",
        sim(&party_embedding, &caption_party_it),
        sim(&party_embedding, &caption_party_en),
        sim(&party_embedding, &caption_wrong),
        sim(&screenshot_embedding, &caption_screenshot),
        sim(&screenshot_embedding, &caption_party_en),
    );
}
