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
// On-demand semantic-mask producer trigger (`editorial-mask-stack`).
//
// When a develop render carries an enabled Subject or Background mask whose
// raster does not resolve in the session's RasterStore, one producer job per
// photo generation starts on the Governor (GPU token, JobKind::MaskProducer).
// It runs BiRefNet on the decoded preview base (no second RAW decode), uploads
// and binds the rasters (`redlnx_engine::mask_producer`), invalidates the
// render session, clears the tonescale checkpoint slot (the only cut that
// bakes mask output: checkpoints hash adjustments, not raster bytes) and
// re-publishes the last edit state so the photo re-renders with the mask.
//
// Every mask job, the click, face-part and selection commands included, reads
// its model input through `input` and holds its memory through `admission`.
// The subject's and the sky's passes and their tails hold the models they
// will load through `job`.

mod admission;
mod commit;
mod edge_tails;
mod export;
mod input;
mod job;
mod models;
mod sky;
mod subject;

use redlnx_common::{DevelopSettings, Mask};
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;

pub(crate) use admission::{
    MaskJob, admit_input, admit_mask_memory, estimated_click_new_bytes, face_detector_load_bytes,
};
pub(crate) use commit::{
    MaskSourceFingerprint, MaskSourceIdentity, SOURCE_IDENTITY_PENDING, commit_staged_rasters,
    invalidate_geometry_for_edit, prime_session_source, prime_source_then, session_geometry_key,
};
pub(crate) use export::{
    ExportMaskSource, export_raster_store, fills_rasters, resolve_export_masks,
};
pub(crate) use input::{
    InputSource, SubjectInput, fitted_subject_input, prepare_subject_input, session_base,
};
pub(crate) use models::MaskModelFamily;
pub use models::feature_model_status;
pub(crate) use sky::{landscape_planes, maybe_start_sky_producer};
pub use subject::smoke_auto_subject_mask;
pub(crate) use subject::{maybe_start_subject_producer, produced_subject_kinds, subject_matting};

/// True when `masks` contains an enabled Subject or Background mask, also as a
/// component of an enabled Combined mask. Sky has its own producer
/// ([`maybe_start_sky_producer`]); a Subject drawn from its own raster is
/// `selection_producer`'s.
fn wants_subject_rasters(masks: &[Mask]) -> bool {
    masks.iter().any(|mask| match mask {
        Mask::Subject(m) => m.enabled && !m.owns_raster(),
        Mask::Background(m) => m.enabled,
        Mask::Combined(m) => m.enabled && wants_subject_rasters(&m.components),
        _ => false,
    })
}

/// True when `masks` contains an enabled Sky mask — including as a component
/// of an enabled Combined mask.
fn wants_sky_rasters(masks: &[Mask]) -> bool {
    masks.iter().any(|mask| match mask {
        Mask::Sky(m) => m.enabled,
        Mask::Combined(m) => m.enabled && wants_sky_rasters(&m.components),
        _ => false,
    })
}

/// The landscape kinds the enabled Sky masks of `masks` read, components of
/// enabled Combined masks included. The sky's colour edge, which the sky's
/// and the vegetation's masks both draw, reads the sky, the vegetation and
/// the mountains, which only the landscape model draws: with the sky-only
/// model the sky stands alone.
fn wanted_landscape_kinds(masks: &[Mask]) -> Vec<SemanticMaskKind> {
    fn collect(masks: &[Mask], kinds: &mut Vec<SemanticMaskKind>, leaves: bool) {
        for mask in masks {
            match mask {
                Mask::Sky(m) if m.enabled => {
                    let region = SemanticMaskKind::landscape(m.region);
                    let beside = [
                        SemanticMaskKind::Sky,
                        SemanticMaskKind::Vegetation,
                        SemanticMaskKind::Mountains,
                    ]
                    .into_iter()
                    .filter(|_| {
                        leaves
                            && matches!(
                                region,
                                SemanticMaskKind::Sky | SemanticMaskKind::Vegetation
                            )
                    });
                    for kind in std::iter::once(region).chain(beside) {
                        if !kinds.contains(&kind) {
                            kinds.push(kind);
                        }
                    }
                }
                Mask::Combined(m) if m.enabled => collect(&m.components, kinds, leaves),
                _ => {}
            }
        }
    }
    let leaves = redlnx_app::runtime_setup::resolve_sky_mask_model_path()
        .is_some_and(|model| !model.ends_with(redlnx_app::runtime_setup::SKY_ONLY_MASK_MODEL_FILE));
    let mut kinds = Vec::new();
    collect(masks, &mut kinds, leaves);
    kinds
}

fn wants_generated_subject(masks: &[Mask]) -> bool {
    masks.iter().any(|mask| match mask {
        Mask::Subject(subject) => subject.enabled && !subject.owns_raster(),
        Mask::Background(background) => background.enabled,
        Mask::Combined(combined) => {
            combined.enabled && wants_generated_subject(&combined.components)
        }
        _ => false,
    })
}

fn wants_depth_rasters(masks: &[Mask]) -> bool {
    masks.iter().any(|mask| match mask {
        Mask::DepthRange(depth) => depth.enabled,
        Mask::Combined(combined) => combined.enabled && wants_depth_rasters(&combined.components),
        _ => false,
    })
}

pub(super) fn wants_depth_export_raster(adjustments: &DevelopSettings) -> bool {
    wants_depth_rasters(&adjustments.masks)
        || adjustments.lens_blur.as_ref().is_some_and(|blur| {
            blur.enabled && blur.depth_focus.is_some() && blur.blur_amount >= 0.5
        })
}

pub(crate) fn needs_mask_geometry(adjustments: &DevelopSettings) -> bool {
    fn exact_click(masks: &[Mask]) -> bool {
        masks.iter().any(|mask| match mask {
            Mask::Subject(subject) => subject.owns_raster(),
            Mask::Combined(combined) => exact_click(&combined.components),
            _ => false,
        })
    }
    super::recipe_master::uses_raster_masks(adjustments) || exact_click(&adjustments.masks)
}

fn retry_latest_producers(app: &AppHandle) {
    let latest = latest_adjustments(app);
    if let Some(latest) = latest {
        maybe_start_subject_producer(app, &latest);
        maybe_start_sky_producer(app, &latest);
    }
}

fn set_producer_status(status: &std::sync::Mutex<MaskProducerStatus>, next: MaskProducerStatus) {
    match status.lock() {
        Ok(mut status) => *status = next,
        Err(error) => tracing::error!(
            target: "redlnx_app::mask_producer",
            error = %error,
            "mask producer status lock poisoned"
        ),
    }
}

fn short_failure_reason(error: &str) -> String {
    const MAX_CHARS: usize = 160;
    let reason = error.lines().next().unwrap_or(error).trim();
    let mut short = reason.chars().take(MAX_CHARS).collect::<String>();
    if reason.chars().count() > MAX_CHARS {
        short.push('…');
    }
    if short.is_empty() {
        "Mask inference failed".to_string()
    } else {
        short
    }
}

pub(crate) fn raster_store_is_current(
    state: &AppState,
    store: &std::sync::Arc<RasterStore>,
) -> bool {
    state.manual_edit.0.lock().ok().is_some_and(|guard| {
        guard
            .as_ref()
            .is_some_and(|session| std::sync::Arc::ptr_eq(&session.raster_store, store))
    })
}

pub(crate) fn latest_adjustments(app: &AppHandle) -> Option<DevelopSettings> {
    app.state::<AppState>()
        .last_develop_state
        .lock()
        .ok()
        .and_then(|state| state.as_ref().map(|edit| edit.adjustments.clone()))
}
