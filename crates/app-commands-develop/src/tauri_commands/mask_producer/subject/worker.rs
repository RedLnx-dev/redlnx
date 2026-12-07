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
use super::super::commit::{commit_staged_rasters, pass_is_current};
use super::super::models::{subject_hr_model, subject_matte_model};
use super::PEOPLE_DRAFT_MIN_COVERAGE;
use super::inference::run_subject_producer;
use super::landscape::bind_landscape_subject;
use super::request::{PreparedInput, subject_request_is_current};
use crate::state::AppState;
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

pub(super) struct ProducedSubject {
    pub(super) produced: redlnx_engine::mask_producer::ProducedSubjectMasks,
    pub(super) matte: Option<(std::path::PathBuf, image::RgbImage)>,
    pub(super) hr: Option<std::path::PathBuf>,
}

pub(super) fn produce_subject_rasters(
    worker_app: &AppHandle,
    session_id: u64,
    store: &std::sync::Arc<RasterStore>,
    geometry: &str,
    prepared: PreparedInput,
    quota: &mut redlnx_app::governor::Quota,
) -> Result<ProducedSubject, String> {
    let (base_image, orientation) = prepared?;
    if !subject_request_is_current(&worker_app.state::<AppState>(), session_id) {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let staging = RasterStore::new();
    let is_cancelled = || !pass_is_current(&worker_app.state::<AppState>(), store, geometry);
    let mut job = MaskJob::stepwise(quota);
    let mut produced = run_subject_producer(
        &base_image,
        orientation,
        &staging,
        &mut job,
        false,
        is_cancelled,
    )?;
    let landscape = if produced.subject_coverage < PEOPLE_DRAFT_MIN_COVERAGE {
        bind_landscape_subject(
            store,
            &staging,
            geometry,
            &base_image,
            orientation,
            &job,
            is_cancelled,
        )?
    } else {
        None
    };
    let mut kinds = vec![SemanticMaskKind::Subject, SemanticMaskKind::Background];
    if let Some(landscape) = &landscape {
        (produced.raster_width, produced.raster_height) = landscape.size;
        produced.subject_coverage = landscape.coverage;
        kinds.extend(landscape.sky_drawn.then_some(SemanticMaskKind::Sky));
    }
    commit_staged_rasters(
        &worker_app.state::<AppState>(),
        store,
        &staging,
        geometry,
        &kinds,
        &[],
    )?;
    // The landscape's edge is the sky's, already placed on the
    // photo: the hair matte has nothing to add there.
    let matte = landscape
        .is_none()
        .then(subject_matte_model)
        .flatten()
        .map(|model| (model, base_image.model_rgb().clone()));
    let hr = landscape.is_none().then(subject_hr_model).flatten();
    Ok(ProducedSubject {
        produced,
        matte,
        hr,
    })
}
