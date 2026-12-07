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
// Whole-preview CPU/GPU parity for a real RAW. Per-operator parity cannot
// detect a planner that skips a CPU row without returning its GPU result.

use redlnx_common::{CameraProfile, DevelopSettings};
use redlnx_render::gpu::context;
use redlnx_render::pipeline::{LinearImage, RenderContext};
use redlnx_render::preview::{prepare_preview_base_adjusted, render_from_base};

use crate::{BAYER_RAW, harness};

fn mean_ev_delta(reference: &LinearImage, candidate: &LinearImage) -> f32 {
    assert_eq!(
        (reference.width, reference.height),
        (candidate.width, candidate.height)
    );
    let mut sum = 0.0f64;
    let mut samples = 0usize;
    for (reference, candidate) in reference.pixels.iter().zip(&candidate.pixels) {
        let reference_luma = 0.2126 * reference[0] as f64
            + 0.7152 * reference[1] as f64
            + 0.0722 * reference[2] as f64;
        let candidate_luma = 0.2126 * candidate[0] as f64
            + 0.7152 * candidate[1] as f64
            + 0.0722 * candidate[2] as f64;
        if reference_luma > 1e-6 && candidate_luma > 1e-6 {
            sum += (candidate_luma / reference_luma).log2();
            samples += 1;
        }
    }
    assert!(
        samples > 0,
        "the real-RAW preview contains no measurable pixels"
    );
    (sum / samples as f64) as f32
}

fn whole_preview_adjustments() -> DevelopSettings {
    let mut adjustments = DevelopSettings::default();
    adjustments.camera_profile = CameraProfile::SonyStandard;
    adjustments.texture = 35;
    adjustments.clarity = 45;
    adjustments.vibrance = 30;
    adjustments.saturation = -12;
    adjustments.hsl.blue.hue = -18;
    adjustments.hsl.blue.saturation = 22;
    adjustments
}

/// The settled preview of a real RAW, the whole recipe on the device, against
/// the GPU golden of this box's fixture. Per-operator goldens cannot detect a
/// planner that skips a row; the whole frame does.
#[test]
fn settled_preview_gpu_golden_on_a_real_raw() {
    let Some([bayer_raw]) = harness::fixtures([("whole preview", BAYER_RAW)]) else {
        return;
    };
    harness::require_gpu();
    let frame = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame(&bayer_raw)
        .unwrap_or_else(|error| panic!("decode {}: {error}", bayer_raw.display()));
    let adjustments = whole_preview_adjustments();
    let context = RenderContext {
        max_dimension: Some(2048),
        camera_make: Some(frame.camera_make().to_owned()),
        camera_model: Some(frame.camera_model().to_owned()),
        ..RenderContext::default()
    };
    let base = prepare_preview_base_adjusted(&frame, &context, &adjustments)
        .expect("prepare whole-preview base");
    let gpu = render_from_base(&base, &adjustments).expect("render GPU preview");
    // The golden is the Windows box's fixture; another box's fixture is a
    // different photo, so there it is measured and printed only.
    match SETTLED_PREVIEW_GPU_GOLDEN {
        Some(golden) => {
            harness::assert_gpu_golden("settled preview", harness::image_values(&gpu), golden)
        }
        None => println!(
            "[gpu-golden] settled preview: {:?} (no golden for this box's fixture)",
            harness::digest(harness::image_values(&gpu))
        ),
    }
}

const SETTLED_PREVIEW_GPU_GOLDEN: Option<[f64; 2]> = if cfg!(target_os = "windows") {
    Some([0.20748457706612364, 0.04183948171757902])
} else {
    None
};

#[test]
fn settled_preview_matches_the_cpu_reference_on_a_real_raw_cpu_parity() {
    let Some([bayer_raw]) = harness::fixtures([("whole preview", BAYER_RAW)]) else {
        return;
    };
    assert!(
        context::current().is_none(),
        "the CPU reference must render before this process initializes the GPU"
    );
    let frame = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame(&bayer_raw)
        .unwrap_or_else(|error| panic!("decode {}: {error}", bayer_raw.display()));
    let adjustments = whole_preview_adjustments();
    let context = RenderContext {
        max_dimension: Some(2048),
        camera_make: Some(frame.camera_make().to_owned()),
        camera_model: Some(frame.camera_model().to_owned()),
        ..RenderContext::default()
    };
    let base = prepare_preview_base_adjusted(&frame, &context, &adjustments)
        .expect("prepare whole-preview base");
    let cpu = render_from_base(&base, &adjustments).expect("render CPU preview");

    harness::require_gpu();
    let gpu = render_from_base(&base, &adjustments).expect("render GPU preview");
    let delta_ev = mean_ev_delta(&cpu, &gpu);
    let (p99, max) = harness::diff_stats(&cpu, &gpu);
    println!(
        "[gpu-preview-gain] cpu vs gpu {}x{} mean_ev={delta_ev:.6} p99={p99:.6e} max={max:.6e}",
        gpu.width, gpu.height
    );
    assert!(
        max > 0.0,
        "the whole-preview recipe exercised no GPU-specific arithmetic"
    );
    assert!(
        delta_ev.abs() <= 0.01,
        "settled GPU preview differs from the CPU reference by {delta_ev:.4} EV"
    );
}
