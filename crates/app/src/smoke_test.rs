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

//! `redlnx-app --smoke-test <raw> <out-dir> [--skip-download]`: a headless
//! check of a portable install. It goes through the
//! same seams the desktop app uses — GPU context, ONNX Runtime core and
//! provider probe, the Settings feature-model download, `prepare_render` +
//! `encode_watermarked`, the automatic subject mask — and prints one Markdown
//! table row per step, so a fresh machine reports what works without anyone
//! clicking through the UI.

use crate::runtime_setup::{
    LightMattingModel, MaskEngineTier, apply_runtime_settings_environment,
    configure_onnxruntime_runtime, resolve_birefnet_model_path, resolve_light_matting_model,
    resolve_mask_engine_tier,
};
use redlnx_app::app_paths::{default_runtime_settings_path, load_runtime_settings};
use redlnx_engine::mask_producer::ProducedSubjectMasks;
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::{BirefnetSegmenter, ModnetMattingSegmenter, RvmMattingSegmenter};
use redlnx_render::{OutputFormat, RenderOptions};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

const EXPORT_MAX_DIMENSION: u32 = 2048;

enum Outcome {
    Pass(String),
    Warn(String),
    Fail(String),
    Skip(String),
}

struct Report {
    failures: usize,
}

impl Report {
    fn row(&mut self, step: &str, outcome: Outcome) {
        let (label, detail) = match outcome {
            Outcome::Pass(detail) => ("PASS", detail),
            Outcome::Warn(detail) => ("WARN", detail),
            Outcome::Fail(detail) => {
                self.failures += 1;
                ("FAIL", detail)
            }
            Outcome::Skip(detail) => ("SKIP", detail),
        };
        println!("| {step} | {label} | {} |", detail.replace('|', "/"));
    }
}

pub fn run_if_requested() -> Option<ExitCode> {
    let mut args = crate::arguments_without_data_root().into_iter();
    if args.next().as_deref() != Some("--smoke-test") {
        return None;
    }
    let rest: Vec<String> = args.collect();
    let skip_download = rest.iter().any(|argument| argument == "--skip-download");
    let positional: Vec<&String> = rest
        .iter()
        .filter(|argument| !argument.starts_with("--"))
        .collect();
    let [raw, out_dir] = positional.as_slice() else {
        eprintln!("usage: redlnx-app --smoke-test <raw> <out-dir> [--skip-download]");
        return Some(ExitCode::from(2));
    };
    let (raw, out_dir) = (PathBuf::from(raw), PathBuf::from(out_dir));
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_max_level(tracing::Level::INFO)
        .init();
    let joined = redlnx_ml::spawn_onnx_inference_thread("smoke-test", move || {
        run(&raw, &out_dir, skip_download)
    })
    .and_then(|thread| {
        thread
            .join()
            .map_err(|_| std::io::Error::other("smoke-test thread panicked"))
    });
    Some(match joined {
        Ok(0) => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("smoke test aborted: {error}");
            ExitCode::FAILURE
        }
    })
}

fn run(raw: &Path, out_dir: &Path, skip_download: bool) -> usize {
    let mut report = Report { failures: 0 };
    println!("| Step | Result | Detail |");
    println!("|---|---|---|");
    report.row(
        "build",
        Outcome::Pass(format!(
            "{} {} | {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            redlnx_render::build_features_line()
        )),
    );
    report.row("gpu backend", gpu_backend());

    configure_onnxruntime_runtime();
    apply_runtime_settings_environment(&load_runtime_settings(&default_runtime_settings_path()));
    let ort_ready = ort_core(&mut report);

    if skip_download {
        report.row(
            "model download",
            Outcome::Skip("--skip-download".to_string()),
        );
    } else {
        report.row("model download", model_download());
    }

    if let Err(error) = std::fs::create_dir_all(out_dir) {
        report.row("develop + export", Outcome::Fail(format!("{error}")));
        return report.failures;
    }
    let export = out_dir.join("smoke-export.jpg");
    let exported = develop_and_export(raw, &export);
    let export_ok = matches!(exported, Outcome::Pass(_));
    report.row("develop + export", exported);

    let mask = if !export_ok {
        Outcome::Skip("no developed image to mask".to_string())
    } else if !ort_ready {
        Outcome::Skip("ONNX Runtime core not loaded".to_string())
    } else {
        auto_mask(&export, &out_dir.join("smoke-subject-mask.png"))
    };
    report.row("automatic mask", mask);

    redlnx_ml::begin_ort_shutdown();
    report.failures
}

#[cfg(feature = "gpu")]
fn gpu_backend() -> Outcome {
    match redlnx_render::gpu::probe::adapter_snapshot() {
        Some(adapter) => Outcome::Pass(format!(
            "{} on {} (vendor 0x{:04x}, driver {})",
            adapter.backend, adapter.name, adapter.vendor, adapter.driver
        )),
        None => Outcome::Fail("no wgpu adapter: render falls back to CPU".to_string()),
    }
}

#[cfg(not(feature = "gpu"))]
fn gpu_backend() -> Outcome {
    Outcome::Skip("built without the gpu feature".to_string())
}

/// Loads the core the way the launcher's `runtime` warm-up step does, then
/// reports one row per accelerated provider this platform probes.
fn ort_core(report: &mut Report) -> bool {
    let dylib = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from);
    if let Err(error) = redlnx_ml::initialize_onnxruntime(dylib.as_deref()) {
        report.row("onnx runtime core", Outcome::Fail(error.to_string()));
        return false;
    }
    redlnx_ml::probe_execution_providers();
    let core = redlnx_ml::loaded_core_path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "unknown path".to_string());
    report.row("onnx runtime core", Outcome::Pass(core));
    let mut accelerated = Vec::new();
    let mut unprobed_acceleration = false;
    for snapshot in redlnx_ml::provider_snapshots() {
        let outcome = match &snapshot.probe {
            redlnx_ml::ProviderProbe::Registered => {
                accelerated.push(snapshot.provider);
                Outcome::Pass("registered".to_string())
            }
            redlnx_ml::ProviderProbe::Rejected { reason } => {
                Outcome::Warn(format!("rejected: {reason}"))
            }
            redlnx_ml::ProviderProbe::Unknown => {
                unprobed_acceleration |= snapshot.assets_present;
                Outcome::Skip(format!(
                    "not probed (assets present: {})",
                    snapshot.assets_present
                ))
            }
        };
        report.row(&format!("ort provider {}", snapshot.provider), outcome);
    }
    let chain = format!(
        "registered: {:?}; preferred: {}; fallback chain: {:?}",
        accelerated,
        redlnx_ml::preferred_provider_hint(),
        redlnx_ml::provider_fallback_chain()
    );
    report.row(
        "ort acceleration",
        if accelerated.is_empty() && unprobed_acceleration {
            Outcome::Skip(format!("acceleration not yet probed; {chain}"))
        } else if accelerated.is_empty() {
            Outcome::Warn(format!("CPU only; {chain}"))
        } else {
            Outcome::Pass(chain)
        },
    );
    true
}

fn model_download() -> Outcome {
    let started = Instant::now();
    if let Err(error) = crate::tauri_commands::settings::install_feature_models(
        &redlnx_app::runtime_download::no_progress,
    ) {
        return Outcome::Fail(error);
    }
    let status = crate::tauri_commands::settings::feature_model_status();
    let not_ready: Vec<&str> = status
        .models
        .iter()
        .filter(|model| !model.ready)
        .map(|model| model.id)
        .collect();
    let detail = format!(
        "{}/{} feature models ready in {:.1}s; not ready: {not_ready:?}",
        status.installed_count,
        status.total_count,
        started.elapsed().as_secs_f32()
    );
    if status.installed_count == status.total_count {
        Outcome::Pass(detail)
    } else {
        Outcome::Fail(detail)
    }
}

fn develop_and_export(raw: &Path, output: &Path) -> Outcome {
    let mut adjustments = redlnx_render::neutral_baseline_adjustments();
    adjustments.exposure = 0.3;
    adjustments.contrast = 15;
    let options = RenderOptions {
        format: OutputFormat::Jpeg,
        quality: 90,
        max_dimension: Some(EXPORT_MAX_DIMENSION),
        ..RenderOptions::default()
    };
    let prepared = match redlnx_render::prepare_render(raw, &adjustments, &options) {
        Ok(prepared) => prepared,
        Err(error) => return Outcome::Fail(format!("develop {}: {error}", raw.display())),
    };
    let started = Instant::now();
    if let Err(error) = redlnx_render::encode_watermarked(&prepared.image, output, &options) {
        return Outcome::Fail(format!("encode: {error}"));
    }
    let bytes = std::fs::metadata(output)
        .map(|meta| meta.len())
        .unwrap_or(0);
    if bytes == 0 {
        return Outcome::Fail(format!("{} is empty", output.display()));
    }
    Outcome::Pass(format!(
        "decode {} ms, develop {} ms, encode {} ms -> {} ({} KB)",
        prepared.decode_us / 1000,
        prepared.develop_us / 1000,
        started.elapsed().as_millis(),
        output.display(),
        bytes / 1024
    ))
}

/// The subject mask on the tier the app itself would pick on this machine.
fn auto_mask(image_path: &Path, dump: &Path) -> Outcome {
    let rgb = match image::open(image_path) {
        Ok(image) => image.to_rgb8(),
        Err(error) => return Outcome::Fail(format!("read {}: {error}", image_path.display())),
    };
    let (width, height) = (rgb.width(), rgb.height());
    let store = RasterStore::new();
    let tier = resolve_mask_engine_tier();
    // The exported JPEG is already upright.
    let produced = if tier == MaskEngineTier::Auto {
        crate::tauri_commands::mask_producer::smoke_auto_subject_mask(&rgb, &store)
    } else {
        let coarse = match resolve_birefnet_model_path()
            .map(|path| BirefnetSegmenter::load(&path).map_err(|error| error.to_string()))
            .transpose()
        {
            Ok(coarse) => coarse,
            Err(error) => return Outcome::Fail(format!("load BiRefNet: {error}")),
        };
        match tier {
            MaskEngineTier::Quality => {
                let Some(coarse) = coarse.as_ref() else {
                    return Outcome::Fail("quality tier without a BiRefNet model".to_string());
                };
                redlnx_engine::mask_producer::produce_subject_background(
                    coarse,
                    rgb.as_raw(),
                    width,
                    height,
                    1,
                    &store,
                )
                .map(|produced| (produced, coarse.execution_provider()))
            }
            MaskEngineTier::Light => light_mask(coarse.as_ref(), &rgb, &store),
            MaskEngineTier::Auto => unreachable!("auto handled by the production planner"),
        }
    };
    let (produced, provider) = match produced {
        Ok(produced) => produced,
        Err(error) => return Outcome::Fail(format!("{tier:?} tier: {error}")),
    };
    let dumped = dump_mask(&store, &produced, dump)
        .map(|()| dump.display().to_string())
        .unwrap_or_else(|error| format!("dump failed: {error}"));
    let detail = format!(
        "{tier:?} tier{} on {provider}, {} ms, coverage {:.3} -> {dumped}",
        if tier == MaskEngineTier::Light {
            " (people only)"
        } else {
            ""
        },
        produced.inference_ms,
        produced.subject_coverage
    );
    if produced.subject_coverage > 0.0 {
        Outcome::Pass(detail)
    } else {
        Outcome::Fail(format!("empty mask; {detail}"))
    }
}

fn light_mask(
    coarse: Option<&BirefnetSegmenter>,
    rgb: &image::RgbImage,
    store: &RasterStore,
) -> Result<(ProducedSubjectMasks, String), String> {
    let resolved = resolve_light_matting_model().ok_or("no light matting model installed")?;
    let (width, height) = (rgb.width(), rgb.height());
    match resolved.model {
        LightMattingModel::Rvm => {
            let light =
                RvmMattingSegmenter::load(&resolved.path).map_err(|error| error.to_string())?;
            redlnx_engine::mask_producer::produce_subject_light_with_cancel(
                coarse,
                &light,
                rgb.as_raw(),
                width,
                height,
                1,
                store,
                || false,
            )
            .map(|produced| (produced, light.execution_provider()))
        }
        LightMattingModel::Modnet => {
            let light =
                ModnetMattingSegmenter::load(&resolved.path).map_err(|error| error.to_string())?;
            redlnx_engine::mask_producer::produce_subject_light_with_cancel(
                coarse,
                &light,
                rgb.as_raw(),
                width,
                height,
                1,
                store,
                || false,
            )
            .map(|produced| (produced, light.execution_provider()))
        }
    }
}

fn dump_mask(
    store: &RasterStore,
    produced: &ProducedSubjectMasks,
    path: &Path,
) -> Result<(), String> {
    let entry = store
        .get(&produced.subject)
        .ok_or("subject raster is not in the store")?;
    let gray: Vec<u8> = entry
        .weights
        .iter()
        .map(|weight| (weight.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    image::GrayImage::from_raw(entry.width, entry.height, gray)
        .ok_or("raster size does not match its weights")?
        .save(path)
        .map_err(|error| error.to_string())
}
