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

use super::checkpoints::{
    CachedTonescale, CheckpointContext, cached_tonescale, reference_tonescale,
};
use super::frame::FrameRequest;
use redlnx_engine::render_session::RenderOutput;
use redlnx_render::preview::PreviewCheckpoint;
use std::path::PathBuf;

pub(super) struct CheckpointSnapshot {
    pub(super) cached_scene: Option<(String, Option<String>)>,
    pub(super) job_scores: crate::tauri_commands::mood_look::JobScores,
    pub(super) cached_checkpoint: Option<(u64, PreviewCheckpoint)>,
    pub(super) tier_dehaze_ambient: Option<redlnx_render::operators::basic::dehaze::DehazeAmbient>,
    pub(super) cached_economic: Option<(u64, PreviewCheckpoint)>,
    pub(super) cached_tonescale: Option<CachedTonescale>,
    pub(super) reference_tonescale: Option<CachedTonescale>,
    pub(super) sharpening_native:
        std::sync::Arc<redlnx_render::operators::detail::sharpening_native::NativeDetailCache>,
    pub(super) native_long: u32,
    pub(super) mask_rasters: redlnx_engine::raster_store::RasterSnapshot,
    pub(super) checkpoint_context: CheckpointContext,
    pub(super) photo_path: PathBuf,
    pub(super) ck_hash: u64,
    pub(super) econ_hash: u64,
    pub(super) sharpening_source_hash: u64,
    pub(super) sharpening_params: redlnx_render::operators::detail::sharpening::SharpeningParams,
}

pub(super) fn take_snapshot(
    request: &FrameRequest<'_>,
    prepared: &super::base_build::PreparedBase,
    early_reference: Option<CachedTonescale>,
) -> Result<RenderOutput<CheckpointSnapshot>, String> {
    let FrameRequest {
        state,
        edit,
        cancel,
        adjustments,
    } = *request;
    let provisional = request.provisional();
    let max_dim = prepared.max_dim;
    let denoise_strength = prepared.denoise_strength;
    let ts_hash = prepared.ts_hash;
    let base_context = prepared.base_context;
    let sharpening_source_hash =
        redlnx_render::param_hash::sharpening_native_source_hash(adjustments)
            ^ (u64::from(denoise_strength.to_bits()).rotate_left(29));
    let sharpening_params =
        redlnx_render::operators::detail::sharpening::SharpeningParams::from_settings(
            &adjustments.sharpening,
        );
    let ck_hash = redlnx_render::param_hash::checkpoint_params_hash(adjustments);
    let econ_hash = redlnx_render::param_hash::economic_params_hash(adjustments);

    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no photo loaded — open a render session first".to_string())?;

    if cancel.is_stale() || (provisional && !base_context.is_current(session)) {
        return Ok(RenderOutput::Superseded);
    }
    let tonescale_hit = !provisional
        && session.tonescale.get(max_dim).is_some_and(|checkpoint| {
            checkpoint.params_hash == ts_hash
                && checkpoint.checkpoint.is_available()
                && (sharpening_params.amount <= 0.0
                    || max_dim < session.frame.width.max(session.frame.height) as u32
                    || session.sharpening_native.has_source(sharpening_source_hash))
        });
    // Handles, not pixels: the next cut copies only what it writes, on the
    // side it writes on. A device-only checkpoint an external-compute
    // pause revoked is a miss.
    let checkpoint = (!provisional && !tonescale_hit)
        .then(|| session.checkpoint.get(max_dim))
        .flatten()
        .filter(|c| c.params_hash == ck_hash && c.checkpoint.is_available())
        .map(|c| (c.params_hash, c.checkpoint.clone()));
    let economic = (!provisional && !tonescale_hit && checkpoint.is_none())
        .then(|| session.economic.get(max_dim))
        .flatten()
        .filter(|c| c.params_hash == econ_hash && c.checkpoint.is_available())
        .map(|c| (c.params_hash, c.checkpoint.clone()));
    let context = CheckpointContext::from_session(session);
    let tonescale = (!provisional)
        .then(|| cached_tonescale(session, max_dim))
        .flatten();
    let reference = (!provisional)
        .then(|| reference_tonescale(session, max_dim, ts_hash))
        .flatten()
        .or(early_reference);
    if reference.is_none() && !provisional && edit.refine_region.is_some() {
        // Which tiers held a tonescale canvas, and of which edit, when a
        // refine found no reference for its display analysis.
        let tiers: Vec<(u32, bool)> = session
            .tonescale
            .iter()
            .map(|(tier, slot)| (tier, slot.params_hash == ts_hash))
            .collect();
        redlnx_common::trace_event!("preview_region", "max_dim={} tiers={:?}", max_dim, tiers);
    }

    Ok(RenderOutput::Frame(CheckpointSnapshot {
        cached_scene: session
            .scene_key
            .clone()
            .map(|scene| (scene, session.phase_key.clone())),
        job_scores: session.job_scores.clone(),
        cached_checkpoint: checkpoint,
        // The ambient the tier's spatial checkpoint measured on this
        // edit's dehaze input, whatever its own dehaze amount: a Dehaze
        // drag reuses it instead of measuring it again every frame.
        tier_dehaze_ambient: (!provisional)
            .then(|| session.checkpoint.get(max_dim))
            .flatten()
            .and_then(|slot| {
                slot.checkpoint.dehaze_ambient_for(
                    redlnx_render::param_hash::dehaze_input_params_hash(adjustments),
                )
            }),
        cached_economic: economic,
        cached_tonescale: tonescale,
        reference_tonescale: reference,
        sharpening_native: session.sharpening_native.clone(),
        native_long: session.frame.width.max(session.frame.height) as u32,
        // Point-in-time view of the producer-fed raster store (ids and
        // Arcs, no pixels): the render seam resolves semantic masks
        // through it; an empty store skips them.
        mask_rasters: session.raster_store.snapshot(),
        checkpoint_context: context,
        photo_path: session.photo_path.clone(),
        ck_hash,
        econ_hash,
        sharpening_source_hash,
        sharpening_params,
    }))
}
