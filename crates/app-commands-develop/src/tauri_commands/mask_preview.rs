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

use redlnx_common::mask_codec::{mask_adjustments, mask_id};
use redlnx_common::{Mask, MaskSelectionRefinement, TransformSettings};
use redlnx_render::operators::geometry::project_grid;
use redlnx_render::operators::masks_refinement::refine_weight_map;
use redlnx_render::operators::masks_semantic::{
    MaskRasterSource, SemanticMaskKind, semantic_weight_map,
};
use redlnx_render::operators::orientation;
use serde::Serialize;
use tauri::State;
use tauri::ipc::Response;

use crate::state::AppState;
use crate::tauri_commands::manual_edit::MaskProducerStatus;

/// The overlay shows a raster at its own size up to this long side: the
/// effect's edge, not a coarser copy of it.
const PREVIEW_LONG_SIDE: u32 = 2048;

/// An answer without weights, as JSON.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskPreview {
    status: &'static str,
    width: u32,
    height: u32,
    reason: Option<String>,
}

impl MaskPreview {
    fn reply(self) -> Result<Response, String> {
        serde_json::to_string(&self)
            .map(Response::new)
            .map_err(|error| format!("mask preview reply: {error}"))
    }
}

/// The weights of a ready selection travel as raw bytes, `[width, height]`
/// u32 LE then one byte a pixel: as a JSON number array a 2048 px map is
/// megabytes of text. Any other answer is a [`MaskPreview`].
#[tauri::command(async)]
pub fn get_mask_preview(
    state: State<'_, AppState>,
    mask_id: String,
    mask_kind: String,
    density: f32,
    invert: bool,
    include_weights: bool,
    transform: TransformSettings,
) -> Result<Response, String> {
    let kind = semantic_kind(&mask_kind)?;
    // Read before the session lock, in the order the producers take them.
    let (drawn_selection, refinement) = state
        .last_develop_state
        .lock()
        .ok()
        .and_then(|edit| {
            edit.as_ref().map(|edit| {
                (
                    super::selection_producer::drawable_selections(&edit.adjustments)
                        .iter()
                        .any(|subject| subject.id == mask_id),
                    selection_refinement(&edit.adjustments.masks, &mask_id),
                )
            })
        })
        .unwrap_or_default();
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned".to_string())?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no manual-edit session open".to_string())?;
    let producer_status = if kind.is_landscape() {
        &session.sky_producer_status
    } else if kind == SemanticMaskKind::Depth {
        &session.depth_producer_status
    } else {
        &session.mask_producer_status
    }
    .lock()
    .map_err(|_| "mask producer status lock poisoned".to_string())?
    .clone();
    let snapshot = session.raster_store.snapshot();
    let exif_orientation = session.orientation_for(&transform);
    let Some(raster) = snapshot.raster(&mask_id, kind) else {
        if snapshot.requires_exact_id(&mask_id) {
            let reason = session.raster_store.unavailable_mask_reason(&mask_id);
            // A selection drawn from its own prompt is being drawn until it fails.
            let drawing = drawn_selection
                && !reason
                    .as_deref()
                    .is_some_and(|reason| reason.starts_with(super::selection_producer::NOT_DRAWN));
            return MaskPreview {
                status: if drawing { "in-flight" } else { "unavailable" },
                width: 0,
                height: 0,
                reason: (!drawing).then_some(reason).flatten(),
            }
            .reply();
        }
        return missing_raster_preview(&producer_status).reply();
    };
    // The snapshot owns its rasters: the weights are built without the lock
    // every render takes.
    drop(guard);

    if !include_weights {
        return MaskPreview {
            status: "ready",
            width: 0,
            height: 0,
            reason: None,
        }
        .reply();
    }
    let (mut width, mut height) = preview_dimensions(raster.width, raster.height);
    // The selection as the render resolves it: the raster, density and
    // invert, then the mask's own refinement.
    let selection = semantic_weight_map(width, height, raster, density, invert);
    let mut weights = refine_weight_map(selection, width, height, &refinement.unwrap_or_default())
        .into_iter()
        .map(|weight| (weight.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    orientation::apply_to_grid(&mut weights, &mut width, &mut height, exif_orientation);
    let projected = project_grid(weights, width, height, &transform)
        .ok_or_else(|| "invalid mask preview geometry".to_string())?;
    let mut bytes = Vec::with_capacity(8 + projected.weights.len());
    bytes.extend_from_slice(&projected.width.to_le_bytes());
    bytes.extend_from_slice(&projected.height.to_le_bytes());
    bytes.extend_from_slice(&projected.weights);
    Ok(Response::new(bytes))
}

/// The refinement of mask `id`, a top-level mask or a component.
fn selection_refinement(masks: &[Mask], id: &str) -> Option<MaskSelectionRefinement> {
    masks.iter().find_map(|mask| match mask {
        _ if mask_id(mask) == id => Some(mask_adjustments(mask).selection_refinement),
        Mask::Combined(combined) => selection_refinement(&combined.components, id),
        _ => None,
    })
}

fn missing_raster_preview(producer_status: &MaskProducerStatus) -> MaskPreview {
    let (status, reason) = match producer_status {
        MaskProducerStatus::NotStarted => ("not-started", None),
        MaskProducerStatus::InFlight => ("in-flight", None),
        // Ready from an earlier pass, but this raster is not bound yet: a
        // region or a selection added since waits for the next pass, not
        // drawn.
        MaskProducerStatus::Ready => ("not-started", None),
        MaskProducerStatus::Failed { reason } => ("failed", Some(reason.clone())),
    };
    MaskPreview {
        status,
        width: 0,
        height: 0,
        reason,
    }
}

fn semantic_kind(value: &str) -> Result<SemanticMaskKind, String> {
    match value {
        "Subject" => Ok(SemanticMaskKind::Subject),
        "Sky" => Ok(SemanticMaskKind::Sky),
        "Background" => Ok(SemanticMaskKind::Background),
        "DepthRange" => Ok(SemanticMaskKind::Depth),
        // A Sky mask's `region`, as the frontend sends it.
        "Mountains" => Ok(SemanticMaskKind::Mountains),
        "Water" => Ok(SemanticMaskKind::Water),
        "Vegetation" => Ok(SemanticMaskKind::Vegetation),
        "NaturalGround" => Ok(SemanticMaskKind::NaturalGround),
        "ArtificialGround" => Ok(SemanticMaskKind::ArtificialGround),
        "Architecture" => Ok(SemanticMaskKind::Architecture),
        _ => Err(format!("unsupported semantic mask kind: {value}")),
    }
}

fn preview_dimensions(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    if longest <= PREVIEW_LONG_SIDE {
        return (width.max(1), height.max(1));
    }
    let scale = PREVIEW_LONG_SIDE as f32 / longest as f32;
    (
        ((width as f32 * scale).round() as u32).max(1),
        ((height as f32 * scale).round() as u32).max(1),
    )
}
