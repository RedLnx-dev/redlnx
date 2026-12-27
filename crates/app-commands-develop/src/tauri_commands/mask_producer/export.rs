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
// The masks of an export: the session's rasters handed to it, and the ones
// an export draws from its own decoded frame.

use redlnx_common::DevelopSettings;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::{MaskRasterSource, SemanticMaskKind};

use super::admission::{MaskJob, admit_mask_memory, export_forecast_bytes};
use super::commit::{MaskSourceFingerprint, is_subject_draft};
use super::input::fitted_subject_input;
use super::{
    needs_mask_geometry, wanted_landscape_kinds, wants_depth_export_raster, wants_generated_subject,
};

pub(crate) fn export_raster_store(store: &RasterStore) -> std::sync::Arc<RasterStore> {
    let exported = std::sync::Arc::new(RasterStore::new());
    exported.set_retouch_fills(store.retouch_fills());
    for kind in SemanticMaskKind::ALL {
        // The people draft is not the subject: the export draws its own.
        let draft = matches!(
            kind,
            SemanticMaskKind::Subject | SemanticMaskKind::Background
        ) && is_subject_draft(store);
        if let Some((id, entry)) = store.kind_binding(kind).filter(|_| !draft) {
            exported.import_raster(id.clone(), entry);
            if let Some(geometry) = store.kind_geometry_key(kind) {
                exported.bind_kind_with_geometry(kind, id, &geometry);
            } else {
                exported.bind_kind(kind, id);
            }
        }
    }
    for (mask_id, id) in store.mask_bindings() {
        let Some(entry) = store.get(&id) else {
            continue;
        };
        exported.import_raster(id.clone(), entry);
        if let Some(geometry) = store.mask_geometry_key(&mask_id) {
            exported.bind_mask_with_geometry(&mask_id, id, &geometry);
        } else {
            exported.bind_mask(&mask_id, id);
        }
        exported.require_exact_mask(&mask_id);
    }
    for id in store.missing_required_masks() {
        match store.unavailable_mask_reason(&id) {
            Some(reason) => exported.mark_mask_unavailable(&id, reason),
            None => exported.require_exact_mask(&id),
        }
    }
    exported
}

fn removes(adjustments: &DevelopSettings) -> bool {
    adjustments
        .spots
        .iter()
        .any(|spot| spot.enabled && spot.mode == redlnx_common::RetouchMode::Remove)
}

/// What an export that resolves no mask hands the render: the photo's kept
/// Remove fills, when it has a Remove spot, so it copies the fill the preview
/// showed instead of searching its own.
pub(crate) fn fills_rasters(
    placement: Option<&redlnx_catalog::CollateralPlacement>,
    photo: &std::path::Path,
    adjustments: &DevelopSettings,
) -> Option<redlnx_render::MaskRasterHandle> {
    if !removes(adjustments) {
        return None;
    }
    let store = RasterStore::new();
    store.set_retouch_fills(Some(redlnx_app::collateral::retouch_fills(
        placement?, photo,
    )?));
    Some(redlnx_render::MaskRasterHandle(std::sync::Arc::new(
        store.snapshot(),
    )))
}

pub(crate) struct ExportMaskSource<'a> {
    pub photo: &'a std::path::Path,
    pub placement: &'a redlnx_catalog::CollateralPlacement,
    pub store: &'a std::sync::Arc<RasterStore>,
    pub restore_collateral: bool,
    pub owner: Option<uuid::Uuid>,
    pub fingerprint_cache: Option<&'a MaskSourceFingerprint>,
}

/// Resolve the edit's exact click assets and missing editorial families from
/// the already-decoded export frame. The outer photo owns a memory grant; this
/// callback reserves only its additional base/model peak without waiting.
pub(crate) fn resolve_export_masks(
    source: ExportMaskSource<'_>,
    frame: &redlnx_core::RawLinearFrame,
    ctx: &redlnx_render::RenderContext,
    adjustments: &mut DevelopSettings,
    denoise_strength: f32,
    mask_quota: &mut Option<redlnx_app::governor::Quota>,
    is_cancelled: impl Fn() -> bool,
) -> Result<Option<redlnx_render::MaskRasterHandle>, String> {
    let ExportMaskSource {
        photo,
        placement,
        store,
        restore_collateral,
        owner,
        fingerprint_cache,
    } = source;
    if store.retouch_fills().is_none() {
        store.set_retouch_fills(redlnx_app::collateral::retouch_fills(placement, photo));
    }
    if !needs_mask_geometry(adjustments) {
        return Ok(removes(adjustments)
            .then(|| redlnx_render::MaskRasterHandle(std::sync::Arc::new(store.snapshot()))));
    }
    let local_cache = MaskSourceFingerprint::default();
    let source_tag = fingerprint_cache
        .unwrap_or(&local_cache)
        .fingerprint(photo)?;
    let geometry = redlnx_engine::mask_geometry::geometry_key(
        &source_tag,
        &adjustments.lens_corrections,
        &adjustments.film_negative,
        ctx.lens_profile.as_ref(),
    );
    if restore_collateral {
        redlnx_app::mask_selection::restore_owner(
            photo,
            placement,
            store,
            adjustments,
            owner,
            Some(&geometry),
        )?;
    }
    for kind in SemanticMaskKind::ALL {
        if store.kind_binding(kind).is_some()
            && store.kind_geometry_key(kind).as_deref() != Some(&geometry)
        {
            store.unbind_kind(kind);
        }
    }
    // A selection drawn from its own prompt is drawn again from this frame when
    // the edit holds no raster for it; every other exact selection must resolve.
    redlnx_app::mask_selection::require_resolved_exact_masks(store, adjustments)?;
    let selections = crate::tauri_commands::selection_producer::pending(store, adjustments);
    let snapshot = store.snapshot();
    let subject = wants_generated_subject(&adjustments.masks)
        && (snapshot.raster("", SemanticMaskKind::Subject).is_none()
            || snapshot.raster("", SemanticMaskKind::Background).is_none());
    let landscape = wanted_landscape_kinds(&adjustments.masks);
    let sky = landscape
        .iter()
        .any(|kind| snapshot.raster("", *kind).is_none());
    let depth = wants_depth_export_raster(adjustments)
        && snapshot.raster("", SemanticMaskKind::Depth).is_none();
    if !subject && !sky && !depth && selections.is_empty() {
        redlnx_app::mask_selection::validate_required_rasters_for_geometry(
            store,
            adjustments,
            Some(&geometry),
        )?;
        *mask_quota = None;
        return Ok(Some(redlnx_render::MaskRasterHandle(std::sync::Arc::new(
            snapshot,
        ))));
    }
    if is_cancelled() {
        return Err("mask export cancelled".into());
    }
    // Only a photo that produces a raster takes the device, after its decode.
    if mask_quota.is_none() {
        *mask_quota = Some(
            redlnx_app::governor::governor()
                .acquire_blocking_cancellable(
                    redlnx_app::governor::JobKind::MaskProducer,
                    &is_cancelled,
                )?
                .ok_or("mask export cancelled")?,
        );
    }
    let quota = mask_quota.as_mut().expect("acquired above");
    // The base's AI NR runs under this token: the worker must not take it again.
    let _nr_requests = redlnx_app::nr_worker_client::TokenScope::enter(false);
    let objects = selections.iter().any(|subject| {
        matches!(
            subject.selection,
            redlnx_common::SubjectSelection::Object(_)
        )
    });
    let forecast =
        export_forecast_bytes((frame.width, frame.height), subject, sky, depth, objects)?;
    let mut job = MaskJob::with_forecast(quota, admit_mask_memory(forecast, &is_cancelled));
    if is_cancelled() {
        return Err("mask export cancelled".into());
    }
    let mut preview_ctx = ctx.clone();
    preview_ctx.max_dimension = Some(2048);
    let preview = redlnx_render::prepare_preview_base_adjusted_with_denoise(
        frame,
        &preview_ctx,
        adjustments,
        denoise_strength,
    )
    .map_err(|error| format!("mask export base preparation failed: {error}"))?;
    let orientation = preview.exif_orientation.unwrap_or(1);
    // Drawn at the placement side already: read back as it is.
    let base = fitted_subject_input(
        &preview,
        u32::MAX,
        ctx.lens_profile.as_ref(),
        &adjustments.lens_corrections,
        &adjustments.film_negative,
    )?;
    if subject {
        super::subject::run_subject_producer(
            &base,
            orientation,
            store,
            &mut job,
            sky || depth,
            &is_cancelled,
        )?;
        for kind in [SemanticMaskKind::Subject, SemanticMaskKind::Background] {
            let (id, _) = store
                .kind_binding(kind)
                .ok_or("produced subject raster unavailable")?;
            store.bind_kind_with_geometry(kind, id, &geometry);
        }
    }
    if sky {
        let produced = super::sky::run_sky_producer(
            &base,
            orientation,
            store,
            &job,
            &landscape,
            &is_cancelled,
        )?;
        super::sky::take_people_out_of_sky(&base, orientation, store, &mut job, &is_cancelled)?;
        super::sky::matte_sky_edge_in_line(&base, store, &job, &is_cancelled)?;
        for kind in produced.kinds {
            let (id, _) = store
                .kind_binding(kind)
                .ok_or("produced sky raster unavailable")?;
            store.bind_kind_with_geometry(kind, id, &geometry);
        }
        if let Some((id, _)) = store
            .kind_binding(SemanticMaskKind::SkyEdge)
            .filter(|_| store.kind_geometry_key(SemanticMaskKind::SkyEdge).is_none())
        {
            store.bind_kind_with_geometry(SemanticMaskKind::SkyEdge, id, &geometry);
        }
    }
    if depth {
        let produced = crate::tauri_commands::depth_map::run_depth_map(
            &base,
            orientation,
            store,
            true,
            &is_cancelled,
        )?;
        let (id, _) = store
            .kind_binding(SemanticMaskKind::Depth)
            .ok_or("produced depth raster unavailable")?;
        store.bind_kind_with_geometry(SemanticMaskKind::Depth, id.clone(), &geometry);
        store.bind_mask_with_geometry(&produced.depth_ref, id, &geometry);
    }
    let device = redlnx_ml::requested_device().trim().to_ascii_lowercase();
    let source = crate::tauri_commands::face_parts::FaceSource {
        base: &preview,
        lens_profile: ctx.lens_profile.as_ref(),
        lens: &adjustments.lens_corrections,
        film_negative: &adjustments.film_negative,
    };
    for subject in &selections {
        let staging = RasterStore::new();
        let drawn = crate::tauri_commands::selection_producer::draw(
            subject,
            (store, &staging),
            (&base, source),
            ctx.exif_orientation.unwrap_or(1),
            &device,
            &job,
            &is_cancelled,
        )
        .and_then(|()| {
            staging
                .bound_mask_entry(&subject.id)
                .ok_or_else(|| "drawn selection raster unavailable".to_string())
        });
        match drawn {
            Ok((id, entry)) => {
                store.import_raster(id.clone(), entry);
                store.bind_mask_with_geometry(&subject.id, id, &geometry);
                store.require_exact_mask(&subject.id);
            }
            Err(reason) => store.mark_mask_unavailable(
                &subject.id,
                format!(
                    "{}: {reason}",
                    crate::tauri_commands::selection_producer::NOT_DRAWN
                ),
            ),
        }
    }
    redlnx_app::mask_selection::validate_required_rasters_for_geometry(
        store,
        adjustments,
        Some(&geometry),
    )?;
    drop(job);
    *mask_quota = None;
    Ok(Some(redlnx_render::MaskRasterHandle(std::sync::Arc::new(
        store.snapshot(),
    ))))
}
