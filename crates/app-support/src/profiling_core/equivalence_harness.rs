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

//! Synthetic deterministic corpus for the pack goldens: the Library route
//! (materialize → deep union → fit → commit) over real photos and develops.
//!
//! Determinism levers (all inside this harness):
//! - fixed corpus directory (same absolute paths on every run of this box);
//! - ONNX models force-disabled (junk scene model via `REDLNX_SCENE_MODEL_PATH`)
//!   so the deep pass runs scene-agnostic;
//! - profiling feature cache OFF ([`feature_cache::disable`]);
//! - no edit timestamp on the synthetic develops → recency factor 1.0 (the
//!   only wall-clock input stays inert).

use super::*;
use std::path::{Path, PathBuf};

/// Fixed corpus root: the same absolute path on every run, so path-bearing
/// fields (raw paths, error strings) are identical across invocations.
pub(crate) fn harness_root() -> PathBuf {
    std::env::temp_dir().join("redlnx-profsvc-eq")
}

/// Force the deep pass into the deterministic no-model configuration.
/// nextest runs one process per test, so mutating the environment is safe.
pub(crate) fn force_no_models_env(root: &Path) {
    let junk_model = root.join("junk_scene.onnx");
    std::fs::write(&junk_model, b"not an onnx model").expect("write junk scene model");
    // SAFETY: edition-2024 `set_var` is unsafe due to cross-thread races; this
    // runs at the very start of a single-process nextest test, before any
    // thread that reads these variables is spawned.
    unsafe {
        std::env::set_var("REDLNX_DEVICE", "cpu");
        std::env::set_var("REDLNX_ENGINE_PRIORITY", "cpu");
        // Must be an existing file: the resolver short-circuits only on an
        // existing path, otherwise it finds the real bundled models. The junk
        // file then fails to load → None.
        std::env::set_var("REDLNX_SCENE_MODEL_PATH", &junk_model);
    }
    feature_cache::disable();
    // Without a resolved ORT dylib the junk-model load blocks instead of
    // failing fast. The headless bootstrap keeps the CPU pin above instead of
    // the machine's saved app settings.
    redlnx_ml::bootstrap_ort_for_cli().expect("initialize deterministic test ORT");
}

/// Deterministic 64x48 PNG: a per-index gradient so every photo has distinct
/// features (exposure/WB stats, signatures) without any randomness.
pub(crate) fn write_corpus_png(path: &Path, index: u32) {
    let image = image::RgbImage::from_fn(64, 48, |x, y| {
        let base = (index * 37) % 200;
        image::Rgb([
            (base + x * 2).min(255) as u8,
            (base / 2 + y * 3).min(255) as u8,
            ((x + y + index * 11) % 256) as u8,
        ])
    });
    image.save(path).expect("write corpus png");
}

/// Non-neutral develop blob for sample `index` — varied across the corpus so
/// the fit sees real spread on several sliders.
pub(crate) fn corpus_develop_blob(index: usize) -> String {
    format!(
        "s = {{ Exposure2012 = {:.2}, Contrast2012 = {}, Shadows2012 = {}, Highlights2012 = {}, Saturation = {} }}",
        -0.8 + index as f64 * 0.07,
        (index as i32 % 12) * 5 - 20,
        (index as i32 % 7) * 8,
        -(index as i32 % 5) * 10,
        (index as i32 % 9) * 4 - 16,
    )
}

/// Same develop blob, declared black and white. `ConvertToGrayscale` is the
/// crs attribute `is_blackwhite()` reads, so a corpus built with it exercises
/// the real mono predicate instead of a stand-in.
pub(crate) fn corpus_mono_blob(index: usize) -> String {
    format!(
        "s = {{ Exposure2012 = {:.2}, Contrast2012 = {}, Shadows2012 = {}, Highlights2012 = {}, ConvertToGrayscale = true }}",
        -0.8 + index as f64 * 0.07,
        (index as i32 % 12) * 5 - 20,
        (index as i32 % 7) * 8,
        -(index as i32 % 5) * 10,
    )
}

/// One shoot folder of the synthetic corpus.
pub(crate) struct HarnessShoot {
    pub(crate) name: &'static str,
    pub(crate) count: usize,
    pub(crate) mono: bool,
}

/// Multi-folder corpus: each shoot becomes a folder of photos whose catalog
/// develops a pack declares as one collection.
pub(crate) fn build_multi_shoot_corpus(
    root: &Path,
    shoots: &[HarnessShoot],
) -> Vec<CatalogDevelopInput> {
    let mut develops = Vec::new();
    let mut image_id = 100u32;
    for shoot in shoots {
        let shoot_dir = root.join(shoot.name);
        std::fs::create_dir_all(&shoot_dir).expect("create shoot dir");
        for index in 0..shoot.count {
            // Seed the pixels from the global id, not the per-folder index:
            // evidence identity is content-based, so identical files in two
            // shoots would be one photo to the archive.
            let raw_path = shoot_dir.join(format!("img_{index:03}.png"));
            write_corpus_png(&raw_path, image_id);
            let blob = if shoot.mono {
                corpus_mono_blob(index)
            } else {
                corpus_develop_blob(index)
            };
            develops.push(CatalogDevelopInput {
                raw_path: raw_path.to_string_lossy().into_owned(),
                content_fingerprint: None,
                adjustments: redlnx_interop::lrcat::parse_adjustments(&blob)
                    .expect("parse corpus develop"),
                saved_at: None,
                source: "lrcat".to_string(),
            });
            image_id += 1;
        }
    }
    develops
}

/// The pack goldens need real photos and a real deep pass with the models
/// forced off.
#[cfg(test)]
#[path = "equivalence_harness_pack_tests.rs"]
mod pack_tests;
