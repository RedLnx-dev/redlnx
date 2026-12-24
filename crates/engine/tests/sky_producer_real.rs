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

// SPDX-License-Identifier: AGPL-3.0-only
//
//! Real-model UperNet sky producer gate, env-gated like `mask_producer_real`:
//! set `REDLNX_SKY_TEST=1` to run on the GPU box (foreground). Needs the
//! weights at `%LOCALAPPDATA%/redlnx/runtime/models/
//! upernet_convnext_large_sky_768_fp16.onnx` (or `REDLNX_SKY_MODEL_PATH`)
//! and the CUDA runtime DLLs in `%LOCALAPPDATA%/redlnx/runtime/`.
//!
//! Once gated in, everything is required: a missing model or a non-CUDA
//! provider fails, never skips. The run prints the provider, the coverage and
//! the bench numbers.
//!
//! Run:
//!   REDLNX_SKY_TEST=1 cargo test -p redlnx-engine --test sky_producer_real -- --nocapture

use std::path::PathBuf;

use redlnx_engine::mask_producer::produce_sky;
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::UpernetSkySegmenter;
use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn runtime_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("redlnx").join("runtime"))
        .expect("LOCALAPPDATA set on the Windows GPU box")
}

fn model_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("REDLNX_SKY_MODEL_PATH") {
        return PathBuf::from(explicit);
    }
    runtime_dir()
        .join("models")
        .join("upernet_convnext_large_sky_768_fp16.onnx")
}

/// ORT + CUDA discovery for a bare test binary (same setup as
/// `mask_producer_real`).
fn init_ort_with_cuda() {
    redlnx_ml::bootstrap_ort_for_cli().expect("bootstrap the managed ONNX Runtime");
}

#[test]
fn sky_producer_real_model_cuda_ort() {
    if std::env::var("REDLNX_SKY_TEST").is_err() {
        return;
    }
    init_ort_with_cuda();

    let model = model_path();
    assert!(
        model.exists(),
        "UperNet sky weights required: {}",
        model.display()
    );
    let t_load = std::time::Instant::now();
    let segmenter = UpernetSkySegmenter::load(&model).expect("load UperNet sky");
    let load_ms = t_load.elapsed().as_millis();
    println!(
        "[sky] provider={} load_ms={} model={}",
        segmenter.execution_provider(),
        load_ms,
        model.display()
    );
    assert_eq!(
        segmenter.execution_provider(),
        "CUDA",
        "this gate requires the CUDA EP on the GPU box"
    );

    // Fixture: in-repo real photo (outdoor party under an overcast sky — the
    // sky is the top band behind the trees/roofline, ~12% of the frame as
    // measured with this model).
    let fixture = repo_root().join("tests/test_export_jpg/DAN23303.jpg");
    let rgb = image::open(&fixture).expect("open fixture").to_rgb8();
    let (width, height) = (rgb.width(), rgb.height());
    let frame = redlnx_render::LinearImage {
        width,
        height,
        pixels: rgb
            .pixels()
            .map(|pixel| {
                pixel
                    .0
                    .map(|c| redlnx_render::color::srgb_decode(f32::from(c) / 255.0))
            })
            .collect(),
    };

    // ── Producer: sky bound to a fresh store ─────────────────────────────
    let store = RasterStore::new();
    let t_first = std::time::Instant::now();
    let produced = produce_sky(
        &segmenter,
        rgb.as_raw(),
        width,
        height,
        1,
        &frame,
        &store,
        &SemanticMaskKind::ALL,
    )
    .expect("produce");
    let first_engage_ms = t_first.elapsed().as_millis();
    println!(
        "[sky] raster={}x{} coverage={:.1}% inference_ms={} upload_ms={} first_engage_ms={}",
        produced.raster_width,
        produced.raster_height,
        produced.sky_coverage * 100.0,
        produced.inference_ms,
        produced.upload_ms,
        first_engage_ms,
    );

    // Coverage sanity (not pixel-perfect): a real but partial sky band.
    assert!(
        produced.sky_coverage > 0.02 && produced.sky_coverage < 0.60,
        "implausible sky coverage {:.3}",
        produced.sky_coverage
    );
    // Aspect-true raster (letterboxed content, not the padded square).
    let raster_aspect = produced.raster_width as f32 / produced.raster_height as f32;
    let image_aspect = width as f32 / height as f32;
    assert!(
        (raster_aspect - image_aspect).abs() < 0.02,
        "raster aspect {raster_aspect} vs image {image_aspect}"
    );

    // The Sky kind resolves from the snapshot; Subject stays unbound.
    let snapshot = store.snapshot();
    let sky = snapshot
        .raster("", SemanticMaskKind::Sky)
        .expect("sky bound");
    assert_eq!(
        (sky.width, sky.height),
        (produced.raster_width, produced.raster_height)
    );
    assert!(
        snapshot.raster("", SemanticMaskKind::Subject).is_none(),
        "Subject stays unbound"
    );

    // ── Idempotence: a second bind of the same photo = ZERO new uploads ──
    let planes = produced.kinds.len() as u64;
    assert_eq!(store.upload_count(), planes, "one raster per plane, once");
    produce_sky(
        &segmenter,
        rgb.as_raw(),
        width,
        height,
        1,
        &frame,
        &store,
        &SemanticMaskKind::ALL,
    )
    .expect("re-produce");
    assert_eq!(
        store.upload_count(),
        planes,
        "re-binding the same photo must not store new rasters"
    );

    // ── E2E: the produced raster ENGAGES through the render seam ─────────
    use redlnx_render::operators::detail::DetailScale;
    use redlnx_render::operators::masks;
    use redlnx_render::pipeline::LinearImage;

    let (rw, rh) = (320u32, (320 * height / width).max(1));
    let small = image::imageops::resize(&rgb, rw, rh, image::imageops::FilterType::Triangle);
    let pixels: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| {
            [
                p[0] as f32 / 255.0,
                p[1] as f32 / 255.0,
                p[2] as f32 / 255.0,
            ]
        })
        .collect();
    let reference = LinearImage {
        width: rw,
        height: rh,
        pixels: pixels.clone(),
    };
    let mut masked = reference.clone();
    let mut sky_mask = redlnx_common::SkyMask {
        enabled: true,
        ..Default::default()
    };
    sky_mask.adjustments.exposure = 1.5;
    masks::apply_with_rasters(
        &mut masked,
        &[redlnx_common::Mask::Sky(sky_mask.clone())],
        DetailScale::NATIVE,
        &snapshot,
    );

    let seam_weights = redlnx_render::operators::masks_refinement::refine_weight_map(
        redlnx_render::operators::masks_semantic::semantic_weight_map(rw, rh, sky, 100.0, false),
        rw,
        rh,
        &sky_mask.adjustments.selection_refinement,
    );
    let (mut delta_in, mut n_in, mut delta_out, mut n_out) = (0.0f64, 0usize, 0.0f64, 0usize);
    for y in 0..rh {
        for x in 0..rw {
            let i = (y * rw + x) as usize;
            let d = (masked.pixels[i][1] - reference.pixels[i][1]).abs() as f64;
            let w = seam_weights[i];
            if w > 0.9 {
                delta_in += d;
                n_in += 1;
            } else if w <= 1e-4 {
                delta_out += d;
                n_out += 1;
                assert!(d == 0.0, "zero-weight pixel ({x},{y}) must be untouched");
            }
        }
    }
    assert!(n_in > 100, "the sky region must be non-trivial ({n_in} px)");
    assert!(
        n_out > 100,
        "the outside region must be non-trivial ({n_out} px)"
    );
    let mean_in = delta_in / n_in.max(1) as f64;
    println!(
        "[sky] e2e Δ: sky mean {:.5} over {n_in} px, outside mean {:.7} over {n_out} px",
        mean_in,
        delta_out / n_out.max(1) as f64
    );
    assert!(mean_in > 1e-3, "+1.5 EV must show inside the sky");

    // ── Sabotage: raster gone (fresh store) ⇒ historical skip, no crash ──
    let mut sabotaged = reference.clone();
    masks::apply_with_rasters(
        &mut sabotaged,
        &[redlnx_common::Mask::Sky(sky_mask)],
        DetailScale::NATIVE,
        &RasterStore::new().snapshot(),
    );
    assert_eq!(
        sabotaged.pixels, reference.pixels,
        "unbound store ⇒ bit-exact historical skip"
    );

    // ── Honest bench: steady-state inference on the SAME session ─────────
    let mut runs = Vec::new();
    for _ in 0..5 {
        let t = std::time::Instant::now();
        segmenter
            .predict_sky(rgb.as_raw(), width, height)
            .expect("bench inference");
        runs.push(t.elapsed().as_millis());
    }
    println!("[sky] steady-state predict ms (preprocess+inference): {runs:?}");
}
