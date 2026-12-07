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
use crate::pipeline::{RenderContext, render_with};
use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;

// sRGB(D65) -> XYZ as the synthetic camera matrix; any finite matrix works,
// both paths apply the same one.
const SYNTH_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [0.4124, 0.3576, 0.1805, 0.0],
    [0.2126, 0.7152, 0.0722, 0.0],
    [0.0193, 0.1192, 0.9505, 0.0],
];

/// Deterministic synthetic LinearRaw frame: a smooth gradient, since a flat
/// frame hides reorderings of ops that are no-ops on constants.
fn synthetic_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width.max(2) - 1) as f32;
            let fy = y as f32 / (height.max(2) - 1) as f32;
            rgb.push(0.15 + 0.7 * fx); // R
            rgb.push(0.15 + 0.7 * fy); // G
            rgb.push(0.15 + 0.35 * (fx + fy)); // B
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        SYNTH_CAM_TO_XYZ,
        [2.0, 1.0, 1.5, 1.0],
        "TestCam",
    )
}

fn synthetic_cfa_frame(width: usize, height: usize, pattern: &str) -> RawLinearFrame {
    let data = (0..width * height)
        .map(|i| match i % 13 {
            0 => 0.0,
            1 => f32::EPSILON,
            2 => 1.0,
            _ => ((i * 43 + 17) % 997) as f32 / 996.0,
        })
        .collect();
    RawLinearFrame::new_synthetic_cfa_for_test(
        width,
        height,
        pattern,
        data,
        SYNTH_CAM_TO_XYZ,
        [2.0, 1.0, 1.5, f32::NAN],
        "TestCam",
    )
}

#[test]
fn cfa_reference_preview_matches_export() {
    for (pattern, width, height, expected_aa) in [
        ("RGGB", 128usize, 126usize, false),
        ("GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG", 128, 127, true),
    ] {
        let frame = synthetic_cfa_frame(width, height, pattern);
        let ctx = RenderContext {
            iso: None,
            camera_make: None,
            camera_model: None,
            exif_orientation: Some(1),
            max_dimension: Some(96),
            denoise: false,
            lens_profile: None,
            denoise_plane: None,
            nr_plan: None,
            nr_model: None,
            source_path: None,
        };
        let base = prepare_preview_base(&frame, &ctx).expect("CFA preview base");
        assert_eq!(base.demosaic_intent, demosaic::DemosaicIntent::Reference);
        assert_eq!(base.demosaic_sharpen, expected_aa);
        let adjustments = DevelopSettings::default();
        let preview = render_from_base(&base, &adjustments).expect("CFA preview");
        let export = render_with(&frame, &adjustments, &ctx).expect("CFA export");
        assert_eq!(
            (preview.width, preview.height),
            (export.width, export.height)
        );
        // Reference demosaic may differ by ULP-class parallel FP noise across
        // the two executions; R1 requires an explicit epsilon, not bit parity.
        const EPSILON: f32 = 1e-5;
        for (pixel, (left, right)) in preview.pixels.iter().zip(&export.pixels).enumerate() {
            for channel in 0..3 {
                let delta = (left[channel] - right[channel]).abs();
                assert!(
                    delta <= EPSILON,
                    "CFA pattern {pattern} pixel {pixel} channel {channel}: \
                         preview {} export {} delta {delta:e}",
                    left[channel],
                    right[channel]
                );
            }
        }

        let fast = prepare_fast_preview_base(&frame, &ctx).expect("fast CFA preview");
        assert_eq!(fast.demosaic_intent, demosaic::DemosaicIntent::FastPreview);
        assert!(!fast.demosaic_sharpen, "provisional frame must stay cheap");
    }
}

/// Non-trivial adjustments over the shared operator chain, so the canary sees a
/// reorder/insert/drop. Callers override `camera_profile`.
fn exercised_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    // Pin the flat profile so the cold-start Standard profile adds no
    // character to the goldens.
    adj.camera_profile = redlnx_common::CameraProfile::AdobeNeutral;
    adj.exposure = 0.6;
    adj.contrast = 25;
    adj.highlights = -30;
    adj.shadows = 40;
    adj.whites = 10;
    adj.blacks = -15;
    adj.vibrance = 20;
    adj.saturation = 12;
    adj.temperature = 5800;
    adj.tint = 8;
    adj.texture = 30;
    adj.clarity = 18;
    adj.lens_corrections.defringe.enable_purple = true;
    adj.lens_corrections.defringe.purple_amount = 55.0;
    // Exercise Richardson-Lucy capture-sharpening so the canary proves it
    // is mirrored preview==export (not merely no-op'd by the default OFF).
    adj.capture_sharpen = redlnx_common::CaptureSharpenSettings {
        early_pipeline: false,
        amount: 50,
        sigma: 0.7,
        iterations: 6,
    };
    adj
}

/// Intervento #3 lock: an always-true abort predicate supersedes the
/// render cleanly (Ok(None), not an error), and a never-true one renders.
#[test]
fn cancellable_render_supersedes_cleanly() {
    let frame = synthetic_frame(32, 24);
    let ctx = RenderContext {
        iso: None,
        camera_make: None,
        camera_model: None,
        exif_orientation: Some(1),
        max_dimension: None,
        denoise: false,
        lens_profile: None,
        denoise_plane: None,
        nr_plan: None,
        nr_model: None,
        source_path: None,
    };
    let base = prepare_preview_base(&frame, &ctx).expect("prepare_preview_base");
    let adj = exercised_adjustments();

    let aborted =
        render_from_base_cancellable(&base, &adj, &(|| true)).expect("superseded is not an error");
    assert!(aborted.is_none(), "always-abort must return Ok(None)");

    let rendered = render_from_base_cancellable(&base, &adj, &(|| false))
        .expect("render_from_base_cancellable");
    assert!(rendered.is_some(), "never-abort must produce a frame");
}

#[test]
fn full_res_preview_at_native_max_dim_matches_export() {
    let frame = synthetic_frame(256, 192);
    let native_long = 256u32; // the app passes max(width, height) as max_dim
    let export_ctx = RenderContext {
        iso: None,
        camera_make: None,
        camera_model: None,
        exif_orientation: Some(1),
        max_dimension: None, // native resolution — the export reference
        denoise: false,
        lens_profile: None,
        denoise_plane: None,
        nr_plan: None,
        nr_model: None,
        source_path: None,
    };
    // The full-res preview base is built with max_dim = native long side; the
    // no-op resize leaves it at native density, so it must equal the export.
    let preview_ctx = RenderContext {
        max_dimension: Some(native_long),
        ..export_ctx.clone()
    };

    // Local detail ops engaged so a scale regression would be unmistakable.
    let mut adj = DevelopSettings::default();
    adj.exposure = 0.4;
    adj.contrast = 20;
    adj.vibrance = 15;
    adj.noise_reduction.luminance = 45;
    adj.color_noise_reduction.amount = 30;
    adj.sharpening.amount = 70;
    adj.sharpening.radius = 1.2;
    adj.sharpening.detail = 25;
    adj.capture_sharpen = redlnx_common::CaptureSharpenSettings {
        early_pipeline: false,
        amount: 50,
        sigma: 0.7,
        iterations: 6,
    };

    let base = prepare_preview_base(&frame, &preview_ctx).expect("prepare_preview_base");
    assert_eq!(
        base.detail_scale, 1.0,
        "max_dim >= native long side must not downscale → detail_scale 1.0"
    );
    let preview = render_from_base(&base, &adj).expect("render_from_base");
    let export = render_with(&frame, &adj, &export_ctx).expect("render_with");

    assert_eq!(
        (preview.width, preview.height),
        (export.width, export.height),
        "full-res preview dims diverged from the export"
    );
    for (i, (a, b)) in preview.pixels.iter().zip(export.pixels.iter()).enumerate() {
        assert_eq!(
            a, b,
            "full-res preview != export at pixel {i}: preview={a:?} export={b:?} — \
                 the lazy full-res frame is NOT byte-coherent with the export"
        );
    }
}

/// Half-scale masked-op canary: split preview and full export must stay
/// byte-identical at detail_scale 0.5 with `mask` over the exercised
/// adjustments, and the baked in-mask golden samples must hold. The golden
/// catches a regression that moves both paths together (masked detail ops
/// ignoring DetailScale on both sides keeps parity green).
fn assert_half_scale_masked_canary(
    mask: redlnx_common::Mask,
    golden: &[(usize, [f32; 3])],
    label: &str,
) {
    let frame = synthetic_frame(96, 64);
    let ctx = RenderContext {
        iso: None,
        camera_make: None,
        camera_model: None,
        exif_orientation: Some(1),
        max_dimension: Some(48), // 96 → 48 long side ⇒ detail_scale 0.5
        denoise: false,
        lens_profile: None,
        denoise_plane: None,
        nr_plan: None,
        nr_model: None,
        source_path: None,
    };
    let mut adj = exercised_adjustments();
    adj.masks.push(mask);

    let base = prepare_preview_base(&frame, &ctx).expect("prepare_preview_base");
    assert!(
        (base.detail_scale - 0.5).abs() < 1e-3,
        "96 → 48 long side must cache detail_scale 0.5, got {}",
        base.detail_scale
    );

    let split = render_from_base(&base, &adj).expect("render_from_base");
    let full = render_with(&frame, &adj, &ctx).expect("render_with");
    assert_eq!(
        (split.width, split.height),
        (full.width, full.height),
        "half-scale masked preview/export dimensions diverged [{label}]"
    );
    for (i, (a, b)) in split.pixels.iter().zip(full.pixels.iter()).enumerate() {
        assert_eq!(
            a, b,
            "half-scale masked preview != export at pixel {i} [{label}]: \
                split={a:?} full={b:?}"
        );
    }
    for &(idx, want) in golden {
        let got = split.pixels[idx];
        for c in 0..3 {
            assert!(
                (got[c] - want[c]).abs() < 1e-4,
                "half-scale masked GOLDEN drifted at pixel {idx} ch {c} [{label}]: \
                     got {} want {} — masked path no longer honors its contract?",
                got[c],
                want[c]
            );
        }
    }
}

/// Brush-mask canary: same parity + golden contract as the radial one, weight
/// map from `masks_brush::brush_weight_map_oriented`. Halving the stroke radius moves
/// the in-mask samples far beyond the 1e-4 tolerance.
#[test]
fn split_preview_matches_full_pipeline_half_scale_masked_brush() {
    let point = |x: f32, y: f32| redlnx_common::BrushPoint {
        x,
        y,
        pressure: 1.0,
        timestamp: 0,
    };
    let brush = redlnx_common::BrushMask {
        strokes: vec![redlnx_common::BrushStroke {
            points: vec![point(0.25, 0.35), point(0.75, 0.65)],
            size: 0.2,
            feather: 20.0,
            flow: 100.0,
            eraser: false,
        }],
        adjustments: {
            let mut a = redlnx_common::MaskAdjustments::default();
            a.exposure = 0.5;
            a.sharpness = 60.0;
            a
        },
        ..Default::default()
    };
    // In-mask samples along the stroke centreline and edge (48×32 render, stroke
    // px (12,11)→(36,21), radius 6.4 px), captured from this render with the Lab
    // defringe detector, the crs: Temperature/Tint and Saturation scales, and
    // Whites on a raw at the ODT curve's top (`pipeline::scene_whites`). Samples
    // 1129 and 1028 move by ~4e-4 when the masked sharpen ignores DetailScale.
    const GOLDEN: &[(usize, [f32; 3])] = &[
        (540, [0.22166054, 0.6393479, 0.660834]),
        (642, [0.303694, 0.65064645, 0.7009158]),
        (792, [0.36401713, 0.67904484, 0.73909694]),
        (894, [0.42305204, 0.6909294, 0.7646327]),
        (1044, [0.46500984, 0.71308553, 0.7890098]),
        (1129, [0.24161828, 0.69127107, 0.70017505]),
        (1028, [0.18831031, 0.6820782, 0.6720743]),
    ];
    assert_half_scale_masked_canary(redlnx_common::Mask::Brush(brush), GOLDEN, "brush+sharpen");
}

// The split==full lockstep canaries above are the WYSIWYG guard.

// ------------------------------------------------------------------
// Regional display tail: the prefix (through the tonescale checkpoint) stays
// full-frame; the per-pixel tail runs on the region only and must reproduce
// that rectangle of the full tail bit for bit.

/// The canvas the regional tests develop: a deterministic gradient with
/// highlights above 1 so the ODT tonescale and the curve stack both move.
fn regional_canvas(width: u32, height: u32) -> LinearImage {
    LinearImage {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| {
                let x = (i % width) as f32 / width.max(1) as f32;
                let y = (i / width) as f32 / height.max(1) as f32;
                [0.02 + 1.6 * x, 0.015 + 1.1 * y, 0.03 + 0.9 * (x + y) * 0.5]
            })
            .collect(),
    }
}

fn regional_adjustments() -> DevelopSettings {
    let mut adj = DevelopSettings::default();
    adj.exposure = 0.35;
    adj.highlights = 30;
    adj.shadows = -20;
    adj.vibrance = 25;
    adj.contrast = 15;
    adj.tone_curve_settings.use_point_curve = true;
    adj.tone_curve_settings.point_curve.points = vec![
        redlnx_common::ToneCurvePoint::new(0.0, 0.0),
        redlnx_common::ToneCurvePoint::new(0.35, 0.28),
        redlnx_common::ToneCurvePoint::new(0.7, 0.78),
        redlnx_common::ToneCurvePoint::new(1.0, 1.0),
    ];
    adj
}

/// The regional tail must equal the rectangle of the full-frame canvas exactly,
/// at corners, interior and non-multiple origins.
#[test]
fn regional_tail_matches_the_full_frame_crop() {
    let canvas = regional_canvas(384, 256);
    let adj = regional_adjustments();
    let mut full = canvas.clone();
    assert!(
        render_tonescale_tail_with_local_curves_timed_cancellable(
            &mut full,
            &adj,
            crate::color::OutputProfile::Srgb,
            None,
            &mut Vec::new(),
            &|| false,
        ),
        "full-frame reference tail must complete"
    );

    let regions = [
        crate::frame_context::FrameRegion::new(0, 0, 97, 61),
        crate::frame_context::FrameRegion::new(37, 23, 193, 131),
        crate::frame_context::FrameRegion::new(384 - 64, 256 - 48, 64, 48),
        crate::frame_context::FrameRegion::new(191, 128, 2, 2),
    ];
    for region in regions {
        let mut timings = Vec::new();
        let got = render_tonescale_tail_region_with_local_curves_timed_cancellable(
            &canvas,
            region,
            &adj,
            None,
            &mut timings,
            &|| false,
        )
        .unwrap_or_else(|| panic!("region {region:?} must be served"));
        assert_eq!(
            (got.width, got.height),
            region.extent(),
            "region {region:?}: the output extent is the region"
        );
        let expected = crate::pipeline::region_image(&full, region);
        assert_eq!(
            got.pixels, expected.pixels,
            "region {region:?}: the regional tail diverged from the full-frame crop"
        );
    }
}

/// Cancellation drops the half-developed region (as the full tail returns
/// `false`), so a stale region is never published.
#[test]
fn regional_tail_cancellation_publishes_nothing() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let canvas = regional_canvas(96, 64);
    let adj = regional_adjustments();
    let region = crate::frame_context::FrameRegion::new(8, 8, 32, 24);
    assert!(
        render_tonescale_tail_region_with_local_curves_timed_cancellable(
            &canvas,
            region,
            &adj,
            None,
            &mut Vec::new(),
            &|| true,
        )
        .is_none(),
        "an already-aborted predicate must not publish a frame"
    );

    // Mid-run: the analysis' row bands probe the predicate, so an abort
    // after a few probes reaches the same refusal with work in flight.
    let probes = AtomicUsize::new(0);
    let after_warmup = || probes.fetch_add(1, Ordering::SeqCst) >= 3;
    assert!(
        render_tonescale_tail_region_with_local_curves_timed_cancellable(
            &canvas,
            region,
            &adj,
            None,
            &mut Vec::new(),
            &after_warmup,
        )
        .is_none(),
        "a mid-run abort must not publish a partial region"
    );
    assert!(probes.load(Ordering::SeqCst) >= 3);
}
