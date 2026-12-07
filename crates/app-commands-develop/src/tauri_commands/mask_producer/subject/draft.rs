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

use super::super::input::InputSource;
use super::super::input::SubjectInput;
use super::super::models::load_rvm;
use super::super::models::people_draft_on_cpu;
use super::super::raster_store_is_current;
use super::PEOPLE_DRAFT_MIN_COVERAGE;
use super::request::PreparedInput;
use crate::state::AppState;
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

/// The people draft: RVM on the CPU (0.2 s at 2048 px on a Radeon 780M
/// laptop) bound as Subject and Background while the subject model waits its
/// turn. `false` where RVM is not installed, would run on a GPU (the subject
/// model is quick there), finds nobody, or the subject is already drawn.
fn bind_people_draft(
    store: &RasterStore,
    base_image: &SubjectInput,
    orientation: u16,
    threads: usize,
) -> Result<bool, String> {
    let Some(resolved) = redlnx_app::runtime_setup::resolve_light_matting_model()
        .filter(|resolved| resolved.model == redlnx_app::runtime_setup::LightMattingModel::Rvm)
    else {
        return Ok(false);
    };
    let light = load_rvm(&resolved.path, threads)?;
    if light.model.execution_provider() != "CPU" {
        return Ok(false);
    }
    let rgb = base_image.model_rgb();
    let staging = RasterStore::new();
    let produced = redlnx_engine::mask_producer::produce_subject_light_with_cancel(
        None::<&redlnx_ml::BirefnetSegmenter>,
        light.model.as_ref(),
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        orientation,
        &staging,
        || false,
    )?;
    if produced.subject_coverage < PEOPLE_DRAFT_MIN_COVERAGE
        || store.kind_geometry_key(SemanticMaskKind::Subject).is_some()
    {
        return Ok(false);
    }
    for kind in [SemanticMaskKind::Subject, SemanticMaskKind::Background] {
        let (id, entry) = staging
            .kind_binding(kind)
            .ok_or("produced draft raster is unavailable")?;
        store.import_raster(id.clone(), entry);
        store.bind_kind(kind, id);
    }
    Ok(true)
}

pub(super) async fn prepare_input_with_draft(
    app: &AppHandle,
    store: &std::sync::Arc<RasterStore>,
    photo_path: &std::path::Path,
    source: InputSource,
    orientation: u16,
) -> (PreparedInput, u64) {
    // The raster is placed at `PLACEMENT_LONG_SIDE` and the models see
    // less, so a zoomed base is fitted on the device first: a 40 MP
    // base read back whole, cached and cloned cost 1.3 GB of RAM.
    let prepare_started = std::time::Instant::now();
    // Shared with the people draft, which draws its model RGB first.
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        Ok::<_, String>((
            std::sync::Arc::new(source.model_input(SUBJECT_PRODUCER_CANCELLED)?),
            orientation,
        ))
    })
    .await
    .map_err(|e| format!("mask-producer task panicked: {e}"))
    .and_then(|r| r);
    let prepare_ms = prepare_started.elapsed().as_millis() as u64;

    // The people draft, off the GPU token, where RVM runs on the CPU:
    // the subject shows while its model waits behind the click model's
    // encode.
    if redlnx_app::runtime_setup::resolve_mask_engine_tier()
        != redlnx_app::runtime_setup::MaskEngineTier::Light
        && redlnx_app::runtime_setup::resolve_light_matting_model().is_some_and(|resolved| {
            resolved.model == redlnx_app::runtime_setup::LightMattingModel::Rvm
                && people_draft_on_cpu(&resolved.path)
        })
        && let Ok((base_image, orientation)) = &prepared
    {
        let quota = redlnx_app::governor::governor()
            .acquire(redlnx_app::governor::JobKind::InteractiveCpuInference)
            .await;
        let (draft_app, draft_store) = (AppHandle::clone(app), std::sync::Arc::clone(store));
        let (draft_base, draft_orientation) = (base_image.clone(), *orientation);
        let drawn = quota
            .spawn_blocking("subject-draft", move |quota| {
                if !raster_store_is_current(&draft_app.state::<AppState>(), &draft_store) {
                    return Ok(false);
                }
                bind_people_draft(
                    &draft_store,
                    &draft_base,
                    draft_orientation,
                    quota.onnx_cpu_threads(),
                )
            })
            .await
            .map_err(|e| format!("subject-draft task panicked: {e}"))
            .and_then(|r| r);
        match drawn {
            Ok(true) => {
                crate::tauri_commands::render_session::republish_after_raster_bind(app, photo_path)
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(
                target: "redlnx_app::mask_producer",
                photo = %photo_path.display(),
                %error,
                "people draft skipped"
            ),
        }
    }
    (prepared, prepare_ms)
}
