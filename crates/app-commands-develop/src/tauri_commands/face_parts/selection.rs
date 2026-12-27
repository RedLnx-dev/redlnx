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

use super::super::mask_producer::{InputSource, MaskJob, SubjectInput};
use super::FacePartSelection;
use super::detection::{detected_faces, remember_faces};
use super::parser::detect_and_parse_faces;
use super::source::{FaceSource, parser_rgb};
use crate::state::AppState;
use redlnx_common::PeopleMaskOptions;
use redlnx_engine::raster_store::RasterStore;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const CLOSED: &str = "mask request belongs to a closed edit session";

pub(super) async fn select_face_parts(
    app: AppHandle,
    options: Option<PeopleMaskOptions>,
) -> Result<FacePartSelection, String> {
    let state = app.state::<AppState>();
    let request = capture_face_request(&app, &state).await?;
    let input = &request.input;
    let photo = &request.photo;
    let session_id = request.session_id;
    let mask_owner = request.mask_owner;
    let transform = request.transform;
    let detection_key = &request.detection_key;
    if options.is_none()
        && let Some(found) = detected_faces(&input.base, detection_key)
    {
        let mut response = FacePartSelection {
            mask_id: None,
            options: None,
            raster_id: None,
            photo_path: photo.to_string_lossy().into_owned(),
            session_id,
            mask_owner,
            width: found.width,
            height: found.height,
            coverage: 0.0,
            candidates: found.candidates,
            display_boxes: Vec::new(),
            provider: found.provider,
            inference_ms: 0,
        };
        response.project_boxes(&transform);
        return Ok(response);
    }
    // The input is read before the device token, as the click and the sky
    // read theirs: a waiting render does not wait for this readback.
    let (memory, prepared) = prepare_face_input(&app, &request).await?;
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::MaskProducer)
        .await;
    if !super::super::mask_producer::raster_store_is_current(&state, &request.store) {
        return Err(CLOSED.into());
    }
    let expected_store = request.store.clone();
    let worker_app = app.clone();
    let response = quota
        .spawn_blocking("face-part-selection", move |quota| {
            select_worker(&worker_app, request, options, memory, prepared, quota)
        })
        .await
        .map_err(|error| format!("face-part task panicked: {error}"))??;
    if !super::super::mask_producer::raster_store_is_current(&state, &expected_store) {
        return Err(CLOSED.into());
    }
    let (mut response, subject_bound) = response;
    response.project_boxes(&transform);
    // The selection's raster is bound under a new id, which only the state the
    // panel publishes next reads: the edit on screen is drawn again only when
    // the hair bound the Subject its masks read.
    if response.mask_id.is_some() && subject_bound {
        super::super::render_session::republish_after_raster_bind(
            &app,
            &PathBuf::from(&response.photo_path),
        );
    }
    Ok(response)
}

struct FaceRequest {
    photo: PathBuf,
    input: InputSource,
    store: std::sync::Arc<RasterStore>,
    session_id: u64,
    mask_owner: Option<uuid::Uuid>,
    exif_orientation: u16,
    transform: redlnx_common::TransformSettings,
    device: String,
    detection_key: String,
}

async fn capture_face_request(app: &AppHandle, state: &AppState) -> Result<FaceRequest, String> {
    let device = super::super::selection_producer::requested_device(state)?;
    super::super::mask_producer::prime_session_source(app).await?;
    let (lens, film_negative, transform) = state
        .last_develop_state
        .lock()
        .map_err(|_| "develop-state lock poisoned")?
        .as_ref()
        .map(|edit| {
            (
                edit.adjustments.lens_corrections.clone(),
                edit.adjustments.film_negative,
                edit.adjustments.transform,
            )
        })
        .ok_or("preview edit state is not ready")?;
    let (photo, input, store, session_id, mask_owner, exif_orientation) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard.as_ref().ok_or("no manual-edit session open")?;
        let base = super::super::mask_producer::session_base(session)
            .ok_or("preview base is not ready")?;
        (
            session.photo_path.clone(),
            InputSource::new(
                session,
                base,
                &lens,
                &film_negative,
                super::super::mask_producer::session_geometry_key(session, &lens, &film_negative)?,
            ),
            session.raster_store.clone(),
            session.session_id,
            session.active_mask_owner,
            session.orientation_for(&transform),
        )
    };
    let detection_key = format!(
        "{}|{:?}|{exif_orientation}|{device}",
        input.geometry, input.lens_corrections
    );
    Ok(FaceRequest {
        photo,
        input,
        store,
        session_id,
        mask_owner,
        exif_orientation,
        transform,
        device,
        detection_key,
    })
}

async fn prepare_face_input(
    app: &AppHandle,
    request: &FaceRequest,
) -> Result<(Option<redlnx_common::resource_budget::Permit>, SubjectInput), String> {
    let (read_app, read_store, read_input) = (
        AppHandle::clone(app),
        request.store.clone(),
        request.input.clone(),
    );
    let (memory, prepared) = tauri::async_runtime::spawn_blocking(move || {
        let is_cancelled = || {
            !super::super::mask_producer::raster_store_is_current(
                &read_app.state::<AppState>(),
                &read_store,
            )
        };
        let base = read_input.base.upgrade().ok_or(CLOSED)?;
        let memory = super::super::mask_producer::admit_input(
            base.image.width,
            base.image.height,
            redlnx_render::operators::masks_edge::PLACEMENT_LONG_SIDE,
            is_cancelled,
        );
        Ok::<_, String>((memory, read_input.model_input(CLOSED)?))
    })
    .await
    .map_err(|error| format!("face-part input task panicked: {error}"))??;
    Ok((memory, prepared))
}

fn select_worker(
    worker_app: &AppHandle,
    request: FaceRequest,
    options: Option<PeopleMaskOptions>,
    memory: Option<redlnx_common::resource_budget::Permit>,
    prepared: SubjectInput,
    quota: &mut redlnx_app::governor::Quota,
) -> Result<(FacePartSelection, bool), String> {
    let FaceRequest {
        photo,
        input,
        store,
        session_id,
        mask_owner,
        exif_orientation,
        device,
        detection_key,
        ..
    } = request;
    let _memory = memory;
    let is_cancelled = || {
        !super::super::mask_producer::raster_store_is_current(
            &worker_app.state::<AppState>(),
            &store,
        )
    };
    if is_cancelled() {
        return Err(CLOSED.into());
    }
    let base = input.base.upgrade().ok_or(CLOSED)?;
    let source = FaceSource {
        base: &base,
        lens_profile: input.lens_profile.as_ref(),
        lens: &input.lens_corrections,
        film_negative: &input.film_negative,
    };
    let parsed_rgb = options
        .as_ref()
        .map(|options| parser_rgb(source, &prepared, options, exif_orientation, is_cancelled))
        .transpose()?
        .flatten();
    let rgb = parsed_rgb.as_ref().unwrap_or_else(|| prepared.model_rgb());
    if is_cancelled() {
        return Err("mask request belongs to a closed edit session".into());
    }
    // Hair continues past the face crop through the Subject's matting.
    let staging = RasterStore::new();
    let matting = if options.as_ref().is_some_and(|options| options.hair) {
        super::super::mask_producer::subject_matting(
            &store,
            &staging,
            &prepared,
            exif_orientation,
            &MaskJob::stepwise(quota),
            is_cancelled,
        )?
    } else {
        None
    };
    let edges = redlnx_engine::face_parts::FacePartEdges {
        frame: options.is_some().then_some(&prepared),
        subject: matting.as_deref().map(|entry| {
            redlnx_render::operators::masks_semantic::RasterRef {
                width: entry.width,
                height: entry.height,
                weights: &entry.weights,
            }
        }),
    };
    let mut response = detect_and_parse_faces(
        rgb,
        options
            .as_ref()
            .map(|options| (options, redlnx_common::masking::redlnx_mask_id())),
        edges,
        &device,
        exif_orientation,
        &staging,
        &is_cancelled,
    )?;
    response.photo_path = photo.to_string_lossy().into_owned();
    response.session_id = session_id;
    response.mask_owner = mask_owner;
    let kinds = super::super::mask_producer::produced_subject_kinds(&staging);
    if let Some(id) = response.mask_id.as_deref() {
        super::super::mask_producer::commit_staged_rasters(
            &worker_app.state::<AppState>(),
            &store,
            &staging,
            &input.geometry,
            &kinds,
            &[id],
        )?;
    } else {
        remember_faces(&input.base, &detection_key, &response);
    }
    Ok::<_, String>((response, !kinds.is_empty()))
}
