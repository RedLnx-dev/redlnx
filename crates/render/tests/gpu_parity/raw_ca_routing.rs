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
// A Bayer CA toggle must leave highlight reconstruction inside the resident stage.
// Log assertions pin actual dispatch, including the atomic CPU recovery order.

use super::harness;
use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;
use redlnx_render::gpu::export_admission;
use redlnx_render::operators::highlights::HlReconMode;
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture_log(filter: &str, f: impl FnOnce()) -> String {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = Capture(buffer.clone());
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .without_time()
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    let log = String::from_utf8(buffer.lock().unwrap().clone()).unwrap();
    println!("{log}");
    log
}

fn render_log(raw: &RawLinearFrame, adj: &DevelopSettings) -> String {
    capture_log("warn,redlnx_render::ops=info", || {
        redlnx_render::pipeline::render(raw, adj).unwrap();
    })
}

/// The synthetic Bayer CFA the export routing test uses, shared so the two
/// paths are judged on the same plane.
fn routing_frame() -> RawLinearFrame {
    let (w, h) = (193, 177);
    let input = (0..w * h)
        .map(|i| {
            if (i % w > 70 && i % w < 120) && (i / w > 50 && i / w < 100) {
                1.0
            } else {
                0.2 + ((i * 7) % 97) as f32 / 200.0
            }
        })
        .collect();
    RawLinearFrame::new_synthetic_cfa_for_test(
        w,
        h,
        "RGGB",
        input,
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
        [2.1, 1.0, 1.5, 1.0],
        "Synthetic",
    )
}

#[test]
fn raw_ca_routing_retains_rebuild_and_recovers_all_cpu_rows_atomically() {
    let _ = harness::require_gpu();
    let raw = routing_frame();
    let mut adj = DevelopSettings::default();
    adj.hl_recon_mode = HlReconMode::Opposed;
    adj.lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = true;
    let gpu = render_log(&raw, &adj);
    for row in ["highlights_p0_gpu=", "bayer_ca_raw_gpu=", "hotpixels_gpu="] {
        assert!(gpu.contains(row), "missing {row}");
    }
    for row in ["highlights_p0=", "bayer_ca_raw=", "hotpixels="] {
        assert!(!gpu.contains(row), "unexpected CPU row {row}");
    }
    export_admission::set_enabled(false);
    let cpu = render_log(&raw, &adj);
    export_admission::set_enabled(true);
    for row in ["highlights_p0=", "bayer_ca_raw=", "hotpixels="] {
        assert!(cpu.contains(row), "missing recovery row {row}");
    }
    for row in ["highlights_p0_gpu=", "bayer_ca_raw_gpu=", "hotpixels_gpu="] {
        assert!(!cpu.contains(row), "unexpected GPU row {row}");
    }
}

#[test]
#[ignore = "requires local X-Trans/Bayer RAWs and CUDA NR model/runtime"]
fn xtrans_nr_keeps_export_and_editor_raw_corrections_on_gpu() {
    use redlnx_render::nr_execution::{
        AdapterVendor, HostPlatform, NrAdapterIdentity, NrExecutionPlan, NrModelPaths, NrPlanInput,
        NrProvider, NrRuntimeIdentity, ShaderBackend,
    };
    let Some([xtrans_raw, clipped_raw, bayer_raw]) = harness::fixtures([
        ("X-Trans", crate::XTRANS_RAW),
        ("clipped X-Trans", crate::XTRANS_CLIPPED_RAW),
        ("Bayer", crate::BAYER_RAW),
    ]) else {
        return;
    };
    let gpu = harness::require_gpu();
    let model = std::env::var_os("REDLNX_AI_DENOISE_MODEL").expect("local linear NR model");
    let runtime = std::env::var_os("ORT_DYLIB_PATH").expect("local CUDA runtime");
    let plan = NrExecutionPlan::resolve(NrPlanInput {
        host: HostPlatform::current(),
        device: "cuda".to_string(),
        priority: vec!["cuda".to_string()],
        runtime: NrRuntimeIdentity {
            dylib_path: Some(runtime.into()),
            build: "local-cuda".to_string(),
        },
        adapter: NrAdapterIdentity {
            name: gpu.adapter_name.clone(),
            vendor: AdapterVendor::Nvidia,
            device: 0,
            backend: ShaderBackend::from_wgpu_label(&gpu.backend),
            driver: String::new(),
        },
        available: vec![NrProvider::Cuda],
        models: NrModelPaths {
            linear: Some(model.into()),
            bayer: None,
        },
        ncnn: None,
    });
    let ctx = redlnx_render::pipeline::RenderContext {
        max_dimension: Some(2048),
        denoise: true,
        nr_plan: Some(Arc::new(plan)),
        ..Default::default()
    };
    let adj = DevelopSettings::default();
    let log = capture_log(
        "warn,redlnx_render::ops=info,redlnx_render::nr_ledger=info,redlnx_render::preview=info",
        || {
            for path in [&xtrans_raw, &clipped_raw] {
                let raw = redlnx_core::RawProcessor::new()
                    .extract_raw_linear_frame(path)
                    .expect("decode X-Trans fixture");
                redlnx_render::pipeline::render_with(&raw, &adj, &ctx).unwrap();
                redlnx_render::preview::prepare_preview_base_adjusted_with_denoise(
                    &raw, &ctx, &adj, 1.0,
                )
                .unwrap();
            }
        },
    );
    for row in [
        "highlights_p0_gpu=",
        "hotpixels_gpu=",
        "device_stage_ran=true",
        "hl_recon_staged=true",
    ] {
        assert!(log.contains(row), "missing {row}");
    }
    for row in [
        "highlights_p0=",
        "hotpixels=",
        "bayer_ca_raw=",
        "cpu-fallback",
        "ep=\"CPU\"",
    ] {
        assert!(!log.contains(row), "unexpected CPU route {row}");
    }
    assert_eq!(log.matches("demosaic=\"wgpu-markesteijn\"").count(), 4);
    assert_eq!(log.matches("ep=\"CUDA\"").count(), 4);

    let xtrans_exports: Vec<_> = log
        .lines()
        .filter(|line| line.contains("render ops"))
        .collect();
    assert_eq!(xtrans_exports.len(), 2);
    for row in xtrans_exports {
        assert!(
            row.contains("colour_matrix_gpu="),
            "missing GPU matrix: {row}"
        );
        assert!(!row.contains("colour_matrix="), "CPU matrix ran: {row}");
    }

    // A Bayer photo the NR Bayer route could take keeps its raw corrections on
    // the device: the stage reports what the admission reads, the CPU recovery
    // reports the same, and a second render reads it back from the classic
    // camera-RGB cache without running the corrections at all.
    let planes = tempfile::tempdir().unwrap();
    let bayer_ctx = redlnx_render::pipeline::RenderContext {
        denoise_plane: Some(redlnx_render::denoise_plane::DenoisePlaneStore::at(
            planes.path().join("plane.rnrp"),
        )),
        ..ctx.clone()
    };
    let bayer_raw = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame_with_dcp_options(
            &bayer_raw,
            None,
            redlnx_core::RawDecodeOptions {
                bayer_model_source: true,
            },
        )
        .expect("decode Bayer fixture");
    // Raw CA would refuse the Bayer route before any fact is read.
    let mut bayer_adj = adj.clone();
    bayer_adj
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    let filter = "warn,redlnx_render::ops=info,redlnx_render::nr_ledger=info,redlnx_render::ai_denoise_route=info,redlnx_render::preview=info";
    let bayer_log = capture_log(filter, || {
        for _ in 0..2 {
            redlnx_render::pipeline::render_with(&bayer_raw, &bayer_adj, &bayer_ctx).unwrap();
        }
        redlnx_render::preview::prepare_preview_base_adjusted_with_denoise(
            &bayer_raw, &bayer_ctx, &bayer_adj, 1.0,
        )
        .unwrap();
    });
    export_admission::set_enabled(false);
    let recovery_log = capture_log(filter, || {
        redlnx_render::pipeline::render_with(&bayer_raw, &bayer_adj, &ctx).unwrap();
    });
    export_admission::set_enabled(true);
    let rows = |log: &str| -> Vec<String> {
        log.lines()
            .filter(|line| line.contains("render ops"))
            .map(str::to_owned)
            .collect()
    };
    let reasons = |log: &str| -> Vec<String> {
        log.lines()
            .filter(|line| line.contains("ai-denoise route"))
            .filter_map(|line| line.split("fallback_reason=").nth(1))
            .map(|rest| {
                rest.split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    };
    let (bayer_exports, recovery) = (rows(&bayer_log), rows(&recovery_log));
    assert_eq!(bayer_exports.len(), 2);
    let (fresh, cached) = (&bayer_exports[0], &bayer_exports[1]);
    for row in ["highlights_p0_gpu=", "hotpixels_gpu=", "colour_matrix_gpu="] {
        assert!(fresh.contains(row), "missing {row}: {fresh}");
    }
    for row in ["highlights_p0", "hotpixels"] {
        assert!(!cached.contains(row), "cache hit reran {row}: {cached}");
    }
    for export in [fresh, cached] {
        for row in ["highlights_p0=", "hotpixels=", "colour_matrix="] {
            assert!(!export.contains(row), "CPU row {row}: {export}");
        }
    }
    assert!(recovery[0].contains("highlights_p0=") && recovery[0].contains("hotpixels="));
    let (gpu_reasons, cpu_reasons) = (reasons(&bayer_log), reasons(&recovery_log));
    assert_eq!(gpu_reasons.len(), 3);
    assert!(!gpu_reasons[0].contains("raw-auto-ca"), "{gpu_reasons:?}");
    assert!(
        gpu_reasons.iter().all(|reason| *reason == gpu_reasons[0]),
        "cached facts changed the route: {gpu_reasons:?}"
    );
    assert!(
        bayer_log.contains("device_stage_ran=false"),
        "preview missed the cache"
    );
    assert_eq!(
        &gpu_reasons[..1],
        &cpu_reasons[..],
        "device facts differ from the CPU's"
    );
    assert!(bayer_log.contains("cfa=\"bayer\""));
    assert!(bayer_log.contains("nr=\"onnx-linear\""));
    assert!(bayer_log.contains("ep=\"CUDA\""));
}

#[test]
fn camera_linear_colour_matrix_gpu_golden() {
    for ((maker, input, raw), golden) in colour_matrix_cases()
        .into_iter()
        .zip(COLOUR_MATRIX_GPU_GOLDEN)
    {
        let actual = colour_matrix_on_gpu(&input, &raw);
        harness::assert_gpu_golden(maker, harness::image_values(&actual), golden);
    }
}

const COLOUR_MATRIX_GPU_GOLDEN: [[f64; 2]; 2] = [
    [2.848108445938982, 12.092650427677919],
    [4.789928190520291, 34.20317796115453],
];

/// The camera matrix and gain the CPU derives from the frame, applied by the
/// device to a resident plane.
fn colour_matrix_on_gpu(
    input: &redlnx_render::pipeline::LinearImage,
    raw: &RawLinearFrame,
) -> redlnx_render::pipeline::LinearImage {
    use redlnx_render::gpu::spatial::{GpuImage, cam_matrix_gpu};
    let gpu = harness::require_gpu();
    let (matrix, gain) = redlnx_render::operators::demosaic::colour_matrix_terms(raw);
    let resident = GpuImage::upload(gpu, input).unwrap();
    cam_matrix_gpu::apply_resident(gpu, &resident, &matrix, gain).unwrap();
    let mut actual = input.clone();
    resident.download_into(gpu, &mut actual).unwrap();
    actual
}

/// A Bayer and an X-Trans frame with the same camera matrix, over a plane that
/// runs negative and past one.
fn colour_matrix_cases() -> Vec<(
    &'static str,
    redlnx_render::pipeline::LinearImage,
    RawLinearFrame,
)> {
    use redlnx_render::pipeline::LinearImage;
    let (width, height) = (37_u32, 29_u32);
    let input = LinearImage {
        width,
        height,
        pixels: (0..width * height)
            .map(|i| {
                let x = (i % width) as f32 / width as f32;
                let y = (i / width) as f32 / height as f32;
                [-0.2 + 3.2 * x, 0.01 + 0.8 * y, 0.03 + 1.7 * x * y]
            })
            .collect(),
    };
    [
        ("RGGB", "Sony"),
        ("GGBGGRGGRGGBRBGBRGGGRGGBGGBGGRBRGRBG", "FUJIFILM"),
    ]
    .into_iter()
    .map(|(pattern, maker)| {
        let raw = RawLinearFrame::new_synthetic_cfa_for_test(
            width as usize,
            height as usize,
            pattern,
            vec![0.5; (width * height) as usize],
            [
                [1.0065111, 0.44159356, 0.01945548, 0.0],
                [0.34699893, 1.005157, -0.3350132, 0.0],
                [0.023373617, -0.14973979, 1.7745401, 0.0],
            ],
            [2.1, 1.0, 1.5, f32::NAN],
            maker,
        );
        (maker, input.clone(), raw)
    })
    .collect()
}

#[test]
fn camera_linear_colour_matrix_cpu_parity() {
    for (maker, input, raw) in colour_matrix_cases() {
        let mut expected = input.clone();
        redlnx_render::operators::demosaic::apply_colour_matrix(&raw, &mut expected).unwrap();
        let actual = colour_matrix_on_gpu(&input, &raw);
        let (p99, max) = harness::diff_stats(&expected, &actual);
        println!("{maker} camera matrix CPU/GPU: p99={p99:.3e} max={max:.3e}");
        assert!(
            p99 <= 1e-5 && max <= 3e-5,
            "{maker} camera matrix parity drift"
        );
    }
}
