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

use super::super::admission::MaskJob;
use super::super::edge_tails;
use super::super::input::{InputSource, SubjectInput};
use super::SKY_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::AppHandle;

/// The sky's edge matte behind the sky, where its model applies on this
/// machine and the session's sky has its vegetation plane beside it.
pub(super) fn start_sky_edge(
    app: &AppHandle,
    store: &std::sync::Arc<RasterStore>,
    geometry: String,
    photo_path: &std::path::Path,
    source: InputSource,
) {
    if store.kind_binding(SemanticMaskKind::Vegetation).is_none() {
        return;
    }
    if let Some(model) = redlnx_app::runtime_setup::resolve_sky_edge_model_path() {
        edge_tails::start_sky_edge(
            app.clone(),
            store.clone(),
            geometry,
            photo_path.to_path_buf(),
            source,
            model,
        );
    }
}

/// The sky's edge matte drawn in line, for a job that draws its own sky (the
/// export): where its model applies and the sky in `store` has its vegetation
/// plane and no matte yet. A failure leaves the sky its placed edge, as in the
/// editor; only a cancel is an error.
pub(in super::super) fn matte_sky_edge_in_line(
    base_image: &SubjectInput,
    store: &RasterStore,
    job: &MaskJob<'_>,
    is_cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let (Some((_, sky)), Some((_, vegetation)), None) = (
        store
            .kind_binding(SemanticMaskKind::Sky)
            .filter(|(_, sky)| redlnx_engine::mask_producer::sky_has_edge(sky)),
        store.kind_binding(SemanticMaskKind::Vegetation),
        store.kind_binding(SemanticMaskKind::SkyEdge),
    ) else {
        return Ok(());
    };
    let Some(model) = redlnx_app::runtime_setup::resolve_sky_edge_model_path() else {
        return Ok(());
    };
    let rgb = base_image.model_rgb();
    let matted = redlnx_ml::VitMatteRefiner::load_as(
        &model,
        "mask_sky_edge",
        job.quota.onnx_cpu_threads(),
        false,
    )
    .map_err(|e| e.to_string())
    .and_then(|refiner| {
        redlnx_engine::mask_producer::produce_sky_edge(
            &refiner,
            rgb.as_raw(),
            (rgb.width(), rgb.height()),
            &sky,
            Some(&vegetation),
            store,
            &mut || !is_cancelled(),
        )
    });
    match matted {
        Ok(_) => Ok(()),
        Err(_) if is_cancelled() => Err(SKY_PRODUCER_CANCELLED.to_string()),
        Err(error) => {
            tracing::warn!(
                target: "redlnx_app::mask_producer",
                %error,
                "sky edge matte skipped; the sky keeps its placed edge"
            );
            Ok(())
        }
    }
}
