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
// WYSIWYG distribution gates for preview/export parity on the engaged GPU path.
// Spatial, tone-log, and USM recipes exercise distinct resident-run seams.
// One whole-frame contract detects diffuse drift, widening tails, and corruption.
// Included at the test-target root so established test names remain unchanged.

const WYSIWYG_OUTLIER_THRESHOLD: f32 = 1e-4;
const WYSIWYG_CONTRACT: DistributionBound = DistributionBound {
    p99: 1e-5,
    p999: 5e-5,
    ppm: 1_000.0,
    max: 1e-2,
};

fn require_wysiwyg_gpu() {
    let context = harness::require_gpu();
    let admission = redlnx_render::gpu::export_admission::report(None);
    assert!(
        redlnx_render::gpu::export_admission::enabled() && admission.starts_with("arm=gpu"),
        "WYSIWYG parity requires active GPU export admission: {admission}"
    );
    println!(
        "[gpu-wysiwyg] export admission: {admission}; adapter={} backend={} driver={} {}",
        context.adapter_name,
        context.backend,
        context.adapter_info.driver,
        context.adapter_info.driver_info
    );
}

fn assert_wysiwyg_distribution(family: &str, preview: &LinearImage, export: &LinearImage) {
    let population = distribution(preview, export, "full-frame", WYSIWYG_OUTLIER_THRESHOLD);
    population.report(family, "preview", "export", |_, _| "frame");
    report_outliers(family, &population, "preview", "export", |_, _| "frame");
    assert_distribution(family, &population, &WYSIWYG_CONTRACT);
}

/// The develop carries both spatial segments and three MiddleTail colour rows.
fn wysiwyg_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    adj.texture = 60;
    adj.clarity = 80;
    adj.dehaze = 40;
    adj.vibrance = 47;
    adj.saturation = -15;
    adj.hsl.red.hue = 30;
    adj.hsl.red.saturation = 25;
    adj.calibration.blue_hue = -20.0;
    adj.calibration.blue_saturation = 35.0;
    adj
}

#[test]
fn wysiwyg_preview_matches_export_with_gpu_engaged() {
    let Some([bayer_raw]) = harness::fixtures([("wysiwyg bayer(ARW)", BAYER_RAW)]) else {
        return;
    };
    require_wysiwyg_gpu();

    let processor = redlnx_core::RawProcessor::new();
    let frame = processor
        .extract_raw_linear_frame(&bayer_raw)
        .unwrap_or_else(|error| panic!("decode {}: {error}", bayer_raw.display()));
    // Both arms must see one size contract or they are different pictures.
    let context = RenderContext {
        iso: None,
        camera_make: None,
        camera_model: None,
        exif_orientation: None,
        max_dimension: Some(1600),
        denoise: false,
        lens_profile: None,
        denoise_plane: None,
        nr_plan: None,
        nr_model: None,
        source_path: None,
    };
    let adjustments = wysiwyg_adjustments();

    let base = redlnx_render::prepare_preview_base_adjusted(&frame, &context, &adjustments)
        .expect("prepare_preview_base_adjusted");
    let preview = redlnx_render::render_from_base(&base, &adjustments).expect("render_from_base");
    let export = redlnx_render::render_with(&frame, &adjustments, &context).expect("render_with");

    let host = base.image.read_host().expect("preview base host pixels");
    let mut neutral = (*host).clone();
    local_contrast_bands::apply(
        &mut neutral,
        &LocalContrastBandsParams {
            texture: adjustments.texture as f32 / 100.0,
            clarity: adjustments.clarity as f32 / 100.0,
        },
        DetailScale::NATIVE,
    );
    let (_, engaged_max) = harness::diff_stats(&host, &neutral);
    assert!(
        engaged_max > 0.0,
        "the canary recipe moved no pixels — the WYSIWYG check would be vacuous"
    );

    println!(
        "[gpu-wysiwyg] preview vs export {}x{} tex={} clar={} dehaze={} vib={} sat={} \
         recipe_moved_max={engaged_max:.3e}",
        preview.width,
        preview.height,
        adjustments.texture,
        adjustments.clarity,
        adjustments.dehaze,
        adjustments.vibrance,
        adjustments.saturation
    );
    assert_wysiwyg_distribution("gpu-wysiwyg", &preview, &export);
}
