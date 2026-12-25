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
// GPU goldens and CPU-to-GPU parity for the resident MiddleTail colour block.
// Populations include scene-linear extremes and hue-band boundary colours.

use redlnx_common::{
    CameraCalibration, DevelopSettings, FilmSimulation, HSLAdjustments, HSLChannel,
};
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial::chain::{self, ChainOpKind, GeometryCtx};
use redlnx_render::gpu::spatial::film_simulation_gpu;
use redlnx_render::oklab::oklab_to_linear_rgb;
use redlnx_render::operators::basic::vibrance_saturation::{
    self as vibrance_cpu, VibranceSaturationParams,
};
use redlnx_render::operators::colour::calibration as calibration_cpu;
use redlnx_render::operators::colour::color_grading::{self as grading_cpu, ColorGradingParams};
use redlnx_render::operators::colour::hsl as hsl_cpu;
use redlnx_render::operators::film_simulation as film_cpu;
use redlnx_render::pipeline::LinearImage;

const HSL_ANCHORS: [[f32; 2]; 8] = [
    [0.872633, 0.488376],
    [0.133649, 0.991029],
    [-0.338233, 0.941063],
    [-0.793304, 0.608826],
    [-0.966962, -0.254923],
    [-0.103625, -0.994616],
    [0.669049, -0.743218],
    [0.851392, -0.524529],
];

const FILM_TOL: (f32, f32) = (1e-5, 1e-5);

const FILM_GOLDEN: [[f32; 3]; 4] = [
    [0.018974498, 0.019514121, 0.28606346],
    [0.07154071, 0.014804885, 0.23667115],
    [0.049002342, 0.54534936, 0.7691318],
    [1.8310074, 0.97713095, 0.0],
];

fn require_gpu() -> &'static GpuContext {
    context::try_init().expect("MiddleTail colour parity requires a wgpu adapter")
}

fn image(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    LinearImage {
        width,
        height: pixels.len() as u32 / width,
        pixels,
    }
}

fn structured(width: usize, height: usize) -> LinearImage {
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let fy = y as f32 / (height - 1) as f32;
        for x in 0..width {
            let fx = x as f32 / (width - 1) as f32;
            pixels.push([
                0.02 + 1.8 * fx * fx,
                0.01 + 0.9 * fy,
                0.03 + 1.2 * (1.0 - fx) * (0.2 + 0.8 * fy),
            ]);
        }
    }
    image(pixels, width as u32)
}

fn danger(width: usize, height: usize) -> LinearImage {
    let mut values = vec![
        [0.0, 0.0, 0.0],
        [1e-7, 2e-7, 4e-7],
        [0.18, 0.18, 0.18],
        [1.0, 1.0, 1.0],
        [8.0, 0.01, 0.01],
        [0.01, 8.0, 0.01],
        [0.01, 0.01, 8.0],
        [-0.25, 0.5, 1.0],
        [1.0, -0.25, 0.5],
        [0.5, 1.0, -0.25],
    ];
    let half_width = 0.819_f32.acos();
    for axis in HSL_ANCHORS {
        let center = axis[1].atan2(axis[0]);
        for offset in [
            -half_width - 1e-5,
            -half_width + 1e-5,
            half_width - 1e-5,
            half_width + 1e-5,
        ] {
            values.push(oklab_to_linear_rgb(
                0.62,
                0.10 * (center + offset).cos(),
                0.10 * (center + offset).sin(),
            ));
        }
    }
    image(
        (0..width * height)
            .map(|index| values[index % values.len()])
            .collect(),
        width as u32,
    )
}

fn diff_stats(left: &LinearImage, right: &LinearImage) -> (f32, f32) {
    let mut values: Vec<f32> = left
        .pixels
        .iter()
        .zip(&right.pixels)
        .flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs()))
        .collect();
    values.sort_by(|a, b| a.total_cmp(b));
    let max = *values.last().unwrap_or(&0.0);
    let p99 = values[((values.len() as f64 * 0.99) as usize).min(values.len() - 1)];
    (p99, max)
}

fn assert_parity(
    label: &str,
    input: &LinearImage,
    cpu: &LinearImage,
    gpu: &LinearImage,
    tolerance: (f32, f32),
) {
    let (_, moved) = diff_stats(input, cpu);
    let (p99, max) = diff_stats(cpu, gpu);
    println!("[gpu-colour] {label}: p99={p99:.6e} max={max:.6e}");
    assert!(moved > 0.0, "{label}: CPU reference did not move pixels");
    assert!(
        p99 <= tolerance.0 && max <= tolerance.1,
        "{label}: p99={p99:.6e} max={max:.6e}"
    );
}

/// A site golden captured from the GPU, judged at `harness::gpu_site_tolerance`.
fn assert_golden(label: &str, actual: &LinearImage, expected: &[[f32; 3]; 4]) {
    let sites = [0, 17, actual.pixels.len() / 2 + 9, actual.pixels.len() - 1];
    let measured = sites.map(|index| actual.pixels[index]);
    println!("[gpu-colour-golden] {label}: {measured:?}");
    for (site, (actual, expected)) in measured.into_iter().zip(expected).enumerate() {
        for channel in 0..3 {
            let delta = (actual[channel] - expected[channel]).abs();
            assert!(
                delta <= crate::harness::gpu_site_tolerance(expected[channel]),
                "{label} site {site} channel {channel}: delta={delta:.6e}"
            );
        }
    }
}

fn hsl_params() -> HSLAdjustments {
    // Moderate colour-stack fixture under the adjacent-node Hue mapping, with
    // 2x saturation and 8x brightness effects.
    let mut params = HSLAdjustments::default();
    params.red = HSLChannel {
        hue: 5,
        saturation: -40,
        luminance: 5,
    };
    params.green = HSLChannel {
        hue: -5,
        saturation: 30,
        luminance: -5,
    };
    params.magenta = HSLChannel {
        hue: 5,
        saturation: 23,
        luminance: 5,
    };
    params
}

fn calibration_params() -> CameraCalibration {
    let mut params = CameraCalibration::default();
    params.red_hue = 100.0;
    params.red_saturation = -80.0;
    params.green_hue = -100.0;
    params.green_saturation = 100.0;
    params.blue_hue = 70.0;
    params.blue_saturation = 90.0;
    params.shadows.tint = -75.0;
    params
}

fn film_simulations() -> [FilmSimulation; 23] {
    use FilmSimulation::*;
    [
        Provia,
        Velvia,
        Astia,
        ClassicChrome,
        ProNegHi,
        ProNegStd,
        ClassicNeg,
        Eterna,
        EternaBleachBypass,
        Acros,
        AcrosYellow,
        AcrosYe,
        AcrosRed,
        AcrosR,
        AcrosGreen,
        AcrosG,
        Monochrome,
        MonochromeYellow,
        MonochromeRed,
        MonochromeGreen,
        Sepia,
        NostalgicNeg,
        RealaAce,
    ]
}

fn film_populations() -> [(&'static str, LinearImage); 2] {
    [
        ("structured", structured(96, 64)),
        ("danger", danger(64, 32)),
    ]
}

#[test]
fn colour_middle_tail_film_simulation_gpu_golden() {
    let ctx = require_gpu();
    for ((label, input), golden) in film_populations().iter().zip(FILM_GPU_GOLDEN) {
        let mut values = Vec::new();
        for simulation in film_simulations() {
            let mut gpu = input.clone();
            film_simulation_gpu::apply_linear(ctx, &mut gpu, Some(simulation), 65, false)
                .expect("gpu film simulation");
            assert_ne!(
                gpu.pixels, input.pixels,
                "film/{simulation:?}/{label} moved nothing"
            );
            if *label == "structured" && simulation == FilmSimulation::ClassicChrome {
                assert_golden("film", &gpu, &FILM_GOLDEN);
            }
            values.extend(crate::harness::image_values(&gpu));
        }
        let mut gpu = input.clone();
        film_simulation_gpu::apply_linear(ctx, &mut gpu, None, -100, true).expect("gpu grayscale");
        assert_ne!(
            gpu.pixels, input.pixels,
            "film/grayscale/{label} moved nothing"
        );
        values.extend(crate::harness::image_values(&gpu));
        crate::harness::assert_gpu_golden(label, values, golden);
    }
}

const FILM_GPU_GOLDEN: [[f64; 2]; 2] = [
    [0.7899638141833539, 0.5901771258760772],
    [0.6565820852506431, 1.7176658423556403],
];

#[test]
fn colour_middle_tail_film_simulation_cpu_parity() {
    let ctx = require_gpu();
    for (label, input) in film_populations() {
        for simulation in film_simulations() {
            let mut cpu = input.clone();
            film_cpu::apply(&mut cpu, Some(simulation), 65, false);
            let mut gpu = input.clone();
            film_simulation_gpu::apply_linear(ctx, &mut gpu, Some(simulation), 65, false)
                .expect("gpu film simulation");
            assert_parity(
                &format!("film/{simulation:?}/{label}"),
                &input,
                &cpu,
                &gpu,
                FILM_TOL,
            );
        }
        let mut cpu = input.clone();
        film_cpu::apply(&mut cpu, None, -100, true);
        let mut gpu = input.clone();
        film_simulation_gpu::apply_linear(ctx, &mut gpu, None, -100, true).expect("gpu grayscale");
        assert_parity("film/grayscale", &input, &cpu, &gpu, FILM_TOL);
    }
}

fn five_ops_adjustments() -> DevelopSettings {
    let mut adjustments = DevelopSettings::default();
    adjustments.vibrance = 73;
    adjustments.saturation = -25;
    adjustments.hsl = hsl_params();
    adjustments.calibration = calibration_params();
    adjustments.shadows_tint.saturation = 100;
    adjustments.shadows_tint.hue = 359;
    adjustments.shadows_tint.luminance = -100;
    adjustments.color_grading_blending = 100;
    adjustments.split_toning_balance = 100;
    adjustments.film_simulation = Some(FilmSimulation::Provia);
    adjustments.film_simulation_strength = 65;
    adjustments
}

/// The five colour rows planned as one resident run and executed on the device.
fn five_ops_gpu(
    ctx: &GpuContext,
    input: &LinearImage,
    adjustments: &DevelopSettings,
) -> LinearImage {
    let mut adjustments = adjustments.clone();
    adjustments.sharpening.amount = 0;
    let (runs, breaks) = chain::plan_middle_tail_with_geometry(
        &adjustments,
        1.0,
        GeometryCtx {
            exif_orientation: None,
            width: 64,
            height: 48,
            native: None,
        },
    )
    .into_parts();
    assert!(breaks.is_empty());
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].kinds(),
        vec![
            ChainOpKind::VibranceSaturation,
            ChainOpKind::Hsl,
            ChainOpKind::Calibration,
            ChainOpKind::ColorGrading,
            ChainOpKind::FilmSimulation,
        ]
    );
    let mut gpu = input.clone();
    chain::execute_run(ctx, &mut gpu, &runs[0]).expect("five-op resident run");
    gpu
}

#[test]
fn colour_middle_tail_five_ops_share_one_resident_run() {
    let ctx = require_gpu();
    let input = structured(96, 64);
    let adjustments = five_ops_adjustments();
    let gpu = five_ops_gpu(ctx, &input, &adjustments);
    crate::harness::assert_gpu_golden(
        "five ops",
        crate::harness::image_values(&gpu),
        FIVE_OPS_GPU_GOLDEN,
    );

    let mut full = super::chain_econ_adjustments();
    full.texture = 60;
    full.clarity = 40;
    full.dehaze = 30;
    full.vibrance = adjustments.vibrance;
    full.saturation = adjustments.saturation;
    full.hsl = adjustments.hsl;
    full.calibration = adjustments.calibration;
    full.shadows_tint = adjustments.shadows_tint;
    full.color_grading_blending = adjustments.color_grading_blending;
    full.split_toning_balance = adjustments.split_toning_balance;
    full.film_simulation = adjustments.film_simulation;
    full.film_simulation_strength = adjustments.film_simulation_strength;
    let (runs, breaks) =
        chain::plan_export_tail(&full, &super::chain_econ_ctx(&input, 1.0)).into_parts();
    assert!(breaks.is_empty(), "unexpected export breaks: {breaks:?}");
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].kinds(),
        vec![
            ChainOpKind::Nr,
            ChainOpKind::LensCa,
            ChainOpKind::Defringe,
            ChainOpKind::Clarity,
            ChainOpKind::Dehaze,
            ChainOpKind::VibranceSaturation,
            ChainOpKind::Hsl,
            ChainOpKind::Calibration,
            ChainOpKind::ColorGrading,
            ChainOpKind::FilmSimulation,
            ChainOpKind::Sharpen,
        ]
    );
}

const FIVE_OPS_GPU_GOLDEN: [f64; 2] = [0.7747023037001396, 0.7113540550368633];

#[test]
fn colour_middle_tail_five_ops_cpu_parity() {
    let ctx = require_gpu();
    let input = structured(96, 64);
    let adjustments = five_ops_adjustments();

    let mut cpu = input.clone();
    vibrance_cpu::apply(
        &mut cpu,
        &VibranceSaturationParams {
            vibrance: 0.73,
            saturation: -0.25,
        },
    );
    hsl_cpu::apply(&mut cpu, &adjustments.hsl);
    calibration_cpu::apply(&mut cpu, &adjustments.calibration);
    grading_cpu::apply(
        &mut cpu,
        &ColorGradingParams::from_adjustments(&adjustments),
    );
    film_cpu::apply(
        &mut cpu,
        adjustments.film_simulation,
        adjustments.film_simulation_strength,
        false,
    );

    let gpu = five_ops_gpu(ctx, &input, &adjustments);
    let (p99, max) = diff_stats(&cpu, &gpu);
    println!("[gpu-colour-chain] p99={p99:.6e} max={max:.6e}");
    assert!(p99 <= 2e-5 && max <= 6e-5);
}

/// The original sphere, then a sample shaped by bars, edits in order.
fn point_color_edits(
    picked: redlnx_common::NativePointColorSample,
) -> Vec<redlnx_common::NativePointColorSample> {
    vec![
        redlnx_common::NativePointColorSample {
            hue: 40.0,
            saturation: 1.4,
            variance: 30.0,
            ..picked.clone()
        },
        redlnx_common::NativePointColorSample {
            id: "bars".into(),
            hue: -25.0,
            brightness: 1.3,
            bars: Some(redlnx_common::PointColorBars {
                hue: [-60.0, -10.0, 15.0, 70.0],
                chroma: [-0.08, -0.02, 0.03, 0.1],
                lightness: [-0.4, -0.1, 0.1, 0.3],
            }),
            ..picked
        },
    ]
}

/// The frame-wide Point Color row on the device: measured on its own input
/// right after Color Grading, one resident op, and a sample that moves nothing
/// never reaches the plan.
#[test]
fn frame_point_color_row_follows_color_grading_gpu_golden() {
    let ctx = require_gpu();
    let input = structured(32, 24);
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    adj.global_tint.hue = 40;
    adj.global_tint.saturation = 35;
    let geometry = GeometryCtx {
        exif_orientation: None,
        width: input.width,
        height: input.height,
        native: None,
    };
    let execute = |adj: &DevelopSettings, kinds: Vec<ChainOpKind>| {
        let (runs, breaks) = chain::plan_middle_tail_with_geometry(adj, 1.0, geometry).into_parts();
        assert!(breaks.is_empty());
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].kinds(), kinds);
        let mut gpu = input.clone();
        chain::execute_run(ctx, &mut gpu, &runs[0]).expect("point color resident run");
        gpu
    };
    // The sample is a colour the row really receives: the graded centre pixel.
    let graded = execute(&adj, vec![ChainOpKind::ColorGrading]);
    let picked = redlnx_common::NativePointColorSample {
        id: "frame".into(),
        sample_rgb: graded.pixels[(12 * 32 + 16) as usize],
        range: 60.0,
        ..Default::default()
    };
    adj.native_point_colors = vec![picked.clone()];
    let (runs, _) = chain::plan_middle_tail_with_geometry(&adj, 1.0, geometry).into_parts();
    assert_eq!(runs[0].kinds(), vec![ChainOpKind::ColorGrading]);

    adj.native_point_colors = point_color_edits(picked);
    let gpu = execute(
        &adj,
        vec![ChainOpKind::ColorGrading, ChainOpKind::PointColor],
    );
    assert_ne!(
        gpu.pixels, graded.pixels,
        "the row must move the picked colour"
    );
    crate::harness::assert_gpu_golden(
        "frame point color",
        crate::harness::image_values(&gpu),
        FRAME_POINT_COLOR_GPU_GOLDEN,
    );
}

const FRAME_POINT_COLOR_GPU_GOLDEN: [f64; 2] = [0.7516805344996721, 0.6838949257330521];

/// The frame-wide Point Color row: measured on its own input right after
/// Color Grading, one resident op on the device that matches the CPU row, and
/// a sample that moves nothing never reaches the plan.
#[test]
fn frame_point_color_row_follows_color_grading_cpu_parity() {
    let ctx = require_gpu();
    let input = structured(32, 24);
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    adj.global_tint.hue = 40;
    adj.global_tint.saturation = 35;
    let geometry = GeometryCtx {
        exif_orientation: None,
        width: input.width,
        height: input.height,
        native: None,
    };
    let run_rows = |adj: &DevelopSettings, image: &mut redlnx_render::LinearImage| {
        let op_ctx = redlnx_render::op_table::OpCtx {
            adj,
            detail_scale: redlnx_render::operators::detail::DetailScale::from_factor(1.0),
            output_scale: redlnx_render::operators::detail::DetailScale::NATIVE,
            frame: redlnx_render::frame_context::FrameContext::unknown(),
            demosaic_sharpen: false,
            iso: None,
            sensor_to_buffer: None,
            camera_make: None,
            camera_model: None,
            as_shot_cct: 6500.0,
            as_shot_tint: 0.0,
            capture_white: None,
            camera_hue_sat: None,
            exif_orientation: None,
            lens_profile: None,
            starved_chroma: None,
            rasters: &redlnx_render::operators::masks_semantic::NoRasterSource,
            cancel_probe: None,
            local_curves: None,
            selection_colours: None,
        };
        for index in redlnx_render::op_table::op_range("color_grading", "point_color") {
            redlnx_render::op_table::apply_op(index, image, &op_ctx);
        }
    };
    // The sample is a colour the row really receives: the graded centre pixel.
    let mut graded = input.clone();
    run_rows(&adj, &mut graded);
    let centre = graded.pixels[(12 * 32 + 16) as usize];
    let picked = redlnx_common::NativePointColorSample {
        id: "frame".into(),
        sample_rgb: centre,
        range: 60.0,
        ..Default::default()
    };
    adj.native_point_colors = vec![picked.clone()];
    let (runs, _) = chain::plan_middle_tail_with_geometry(&adj, 1.0, geometry).into_parts();
    assert_eq!(runs[0].kinds(), vec![ChainOpKind::ColorGrading]);

    adj.native_point_colors = point_color_edits(picked);
    let mut cpu = input.clone();
    run_rows(&adj, &mut cpu);
    let (runs, breaks) = chain::plan_middle_tail_with_geometry(&adj, 1.0, geometry).into_parts();
    assert!(breaks.is_empty());
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].kinds(),
        vec![ChainOpKind::ColorGrading, ChainOpKind::PointColor]
    );
    let mut gpu = input.clone();
    chain::execute_run(ctx, &mut gpu, &runs[0]).expect("point color resident run");
    let (p99, max) = diff_stats(&cpu, &gpu);
    println!("[frame point color] p99={p99:.6e} max={max:.6e}");
    assert!(p99 <= 2e-5 && max <= 6e-5);
    assert_ne!(
        cpu.pixels, graded.pixels,
        "the row must move the picked colour"
    );
}
