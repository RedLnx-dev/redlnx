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

use redlnx_common::{GuidedLine, TransformSettings, UprightMode};
use redlnx_ml::{GeoCalibEstimator, ModelLoadCache};
use redlnx_render::operators::geometry::upright::{self, AutoOptions, Engine, GravityPrior};
use serde::Serialize;
use std::sync::OnceLock;
use tauri::State;

use crate::state::AppState;

static GEOCALIB_CACHE: OnceLock<ModelLoadCache<GeoCalibEstimator>> = OnceLock::new();

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UprightAutoResult {
    transform: TransformSettings,
    /// What produced the correction: `lines`, `linesGeoCalib` or `geocalib`.
    /// `None` when Auto left the photo as shot.
    engine: Option<&'static str>,
    provider: Option<String>,
}

#[tauri::command]
pub async fn upright_auto(
    state: State<'_, AppState>,
    mode: UprightMode,
    settings: TransformSettings,
) -> Result<UprightAutoResult, String> {
    if !upright::is_auto_mode(mode) {
        return Err("unsupported automatic upright mode".to_string());
    }
    let (lens_corrections, film_negative) = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned".to_string())?
        .as_ref()
        .map(|edit| {
            (
                edit.adjustments.lens_corrections.clone(),
                edit.adjustments.film_negative,
            )
        })
        .ok_or_else(|| "preview edit state is not ready".to_string())?;
    let (base, exif_orientation, exif, lens_profile) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        let base = session
            .preview_base
            .as_ref()
            .ok_or_else(|| "preview is not ready for upright analysis".to_string())?;
        (
            std::sync::Arc::clone(base),
            session.orientation_for(&settings),
            session.exif.clone(),
            session.lens_profile,
        )
    };
    // GeoCalib only on a GPU provider; otherwise Auto runs on its lines alone.
    let with_prior = redlnx_ml::runtime::preferred_provider_hint() != "CPU"
        && redlnx_app::runtime_setup::resolve_geocalib_model_path().is_some();
    let analyse = move || {
        let focal_35mm = redlnx_engine::lens_profile::equivalent_focal_35mm(&exif);
        // The geometry the user sees: lens-corrected, oriented and flipped as
        // the transform row receives it. Read here, outside the session lock,
        // at the masks' input side whatever tier the base is: fitted and
        // lens-corrected on the device where it holds the frame.
        let mut frame = crate::tauri_commands::mask_producer::fitted_subject_input(
            &base,
            redlnx_render::operators::masks_edge::PLACEMENT_LONG_SIDE,
            lens_profile.as_ref(),
            &lens_corrections,
            &film_negative,
        )?;
        redlnx_render::operators::orientation::apply(&mut frame, exif_orientation);
        if settings.flip_horizontal {
            redlnx_render::operators::orientation::apply(&mut frame, 2);
        }
        if settings.flip_vertical {
            redlnx_render::operators::orientation::apply(&mut frame, 4);
        }
        // Line detection does not need the prior: run it beside GeoCalib.
        let (segments, prior) = std::thread::scope(|scope| {
            let lines = scope.spawn(|| upright::detect_segments(&frame));
            let prior = with_prior
                .then(|| match geocalib_prior(&frame, focal_35mm) {
                    Ok(prior) => Some(prior),
                    Err(error) => {
                        tracing::warn!(target: "redlnx_app::upright", %error, "GeoCalib unavailable; lines only");
                        None
                    }
                })
                .flatten();
            (
                lines
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                prior,
            )
        });
        let options = AutoOptions {
            focal: focal_35mm
                .and_then(|focal| upright::focal_from_35mm(focal, frame.width, frame.height)),
            gravity: prior.as_ref().map(|(gravity, _)| *gravity),
        };
        let decision = upright::decide(
            &upright::analyze_segments(frame.width, frame.height, segments, &options),
            mode,
            settings.constrain_crop,
        );
        Ok::<_, String>((decision, prior.map(|(_, provider)| provider)))
    };
    let (decision, provider) = if with_prior {
        let quota = redlnx_app::governor::governor()
            .acquire(redlnx_app::governor::JobKind::GeoCalib)
            .await;
        quota
            .spawn_blocking("upright", move |_| analyse())
            .await
            .map_err(|error| format!("upright analysis task panicked: {error}"))??
    } else {
        tauri::async_runtime::spawn_blocking(analyse)
            .await
            .map_err(|error| format!("upright analysis task panicked: {error}"))??
    };
    tracing::info!(
        target: "redlnx_app::upright",
        ?mode,
        engine = ?decision.engine,
        abstention = ?decision.abstention,
        correction = ?decision.correction,
        provider = ?provider,
        "upright solved"
    );
    let Some(solution) = decision.solution else {
        if mode != UprightMode::Auto {
            return Err("no upright correction found".to_string());
        }
        // Auto found nothing to straighten: the photo stays as shot.
        return Ok(UprightAutoResult {
            transform: TransformSettings {
                upright_mode: UprightMode::Off,
                rotation: 0.0,
                perspective: Default::default(),
                ..settings
            },
            engine: None,
            provider: None,
        });
    };
    let engine = decision.engine.unwrap_or(Engine::Lines);
    let mut automatic = settings;
    automatic.upright_mode = mode;
    Ok(UprightAutoResult {
        transform: upright::apply_to_settings(&automatic, &solution),
        engine: Some(match engine {
            Engine::Lines => "lines",
            Engine::LinesAndModel => "linesGeoCalib",
            Engine::Model => "geocalib",
        }),
        provider: (engine != Engine::Lines).then_some(provider).flatten(),
    })
}

/// GeoCalib's gravity for `frame`, with the provider that ran it.
fn geocalib_prior(
    frame: &crate::tauri_commands::mask_producer::SubjectInput,
    focal_35mm: Option<f64>,
) -> Result<(GravityPrior, String), String> {
    let rgb = frame.model_rgb();
    let model_path = redlnx_app::runtime_setup::resolve_geocalib_model_path()
        .ok_or_else(|| "GeoCalib model not found".to_string())?;
    let cached = GEOCALIB_CACHE.get().is_some_and(ModelLoadCache::is_loaded);
    let weights = if cached {
        0
    } else {
        std::fs::metadata(&model_path)
            .map_err(|error| format!("GeoCalib model size: {error}"))?
            .len()
    };
    let estimate = weights.saturating_add(u64::from(rgb.width()) * u64::from(rgb.height()) * 32);
    let _memory = redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Onnx)
        .acquire(estimate, || false);
    // A device lost under the estimator: its session reopens on the new
    // device and the fields are predicted once more.
    let (provider, fields) = redlnx_common::resource_budget::retry_after_device_loss(|| {
        let loaded = GEOCALIB_CACHE
            .get_or_init(ModelLoadCache::new)
            .get_or_load(|| {
                GeoCalibEstimator::load(&model_path).map_err(|error| error.to_string())
            })?;
        let provider = loaded.model.execution_provider();
        if provider.eq_ignore_ascii_case("CPU") {
            return Err("GeoCalib settled on the CPU provider".to_string());
        }
        let fields = loaded
            .model
            .predict_fields(rgb.as_raw(), rgb.width(), rgb.height())
            .map_err(|error| error.to_string())?;
        Ok((provider, fields))
    })?;
    let calibration = redlnx_ml::geocalib::lm::solve(
        &fields,
        focal_35mm.and_then(|focal| {
            redlnx_ml::geocalib::lm::focal_prior(focal, frame.width, frame.height)
        }),
    )
    .ok_or_else(|| "GeoCalib LM did not converge".to_string())?;
    let (up, focal, confidence) =
        redlnx_ml::geocalib::image_gravity(&calibration, &fields, frame.width, frame.height);
    Ok((
        GravityPrior {
            up,
            focal,
            confidence,
        },
        provider,
    ))
}

#[tauri::command]
pub fn upright_guided(
    state: State<'_, AppState>,
    lines: Vec<GuidedLine>,
    settings: TransformSettings,
) -> Result<TransformSettings, String> {
    let image_dims = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned".to_string())?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no manual-edit session open".to_string())?;
        redlnx_render::operators::orientation::display_dimensions(
            session.frame.width as u32,
            session.frame.height as u32,
            session.orientation_for(&settings),
        )
    };
    let solution = upright::solve_with_segments(image_dims, &lines, UprightMode::Guided)
        .ok_or_else(|| {
            "guided upright needs at least two horizontal or vertical lines".to_string()
        })?;
    let mut guided = settings;
    guided.upright_mode = UprightMode::Guided;
    Ok(upright::apply_to_settings(&guided, &solution))
}
