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
// Film-look carousel thumbnails. On the device each requested look-pack LUT
// reruns the settled frame's display tail; the host build makes one mini
// develop of the photo from the session's cached preview base, kept for that
// edit, and applies each LUT to it. Never a full render per look. The pack LUT
// applies at the same post-adjustments seam as preview and export (blends live
// in the LUT's domain, `gpu-editing-architecture`).

use redlnx_common::DevelopSettings;
use serde::Serialize;
use tauri::State;

use super::manual_edit::encode_linear_image_jpeg;
use crate::state::AppState;

const THUMB_MAX_DIM: u32 = 320;
const THUMB_JPEG_QUALITY: u8 = 80;

/// Display-tail inputs of the last settled whole-canvas develop frame: the
/// adjustments the chain consumed and its post-LUTs without any film pack.
/// `params_hash` names the tonescale checkpoints that frame's tail ran on.
#[derive(Clone)]
pub struct SettledDisplay {
    pub params_hash: u64,
    pub adjustments: DevelopSettings,
    pub post_luts: Vec<redlnx_render::PostLut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookThumbStrip {
    pub base_ms: u64,
    pub thumbs: Vec<LookThumb>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookThumb {
    pub key: String,
    pub jpeg: Vec<u8>,
    pub look_ms: u64,
}

/// Render the carousel strip for `keys` (`""` = the look-free develop): each
/// thumb differs from the on-screen render only by the pack LUT it previews.
#[tauri::command]
pub async fn render_look_pack_thumbnails(
    state: State<'_, AppState>,
    keys: Vec<String>,
    adjustments: DevelopSettings,
    lr_seam_v1: Option<bool>,
) -> Result<LookThumbStrip, String> {
    let registry = state.pack_looks();
    let luts: Vec<(String, Option<std::sync::Arc<redlnx_render::Lut3D>>)> = keys
        .into_iter()
        .map(|key| {
            if key.is_empty() {
                Ok((key, None))
            } else {
                let lut = registry
                    .get(&key)
                    .map(|l| l.lut.clone())
                    .ok_or_else(|| format!("unknown look-pack key '{key}'"))?;
                Ok((key, Some(lut)))
            }
        })
        .collect::<Result<_, String>>()?;

    // Each film reruns the settled frame's display tail on the device, as the
    // film sample does: the thumbnails keep the camera look and the look mix
    // the photo shows.
    #[cfg(feature = "gpu")]
    {
        let _ = (adjustments, lr_seam_v1);
        let source = settled_source(&state, THUMB_MAX_DIM)?;
        tauri::async_runtime::spawn_blocking(move || {
            let thumbs = luts
                .into_iter()
                .map(|(key, lut)| {
                    let t_look = std::time::Instant::now();
                    let film = lut.map(|lut| redlnx_render::PostLut { lut, weight: 1.0 });
                    let image = render_settled(source.clone(), film, &[THUMB_MAX_DIM])?
                        .pop()
                        .ok_or("film thumbnail not rendered")?;
                    Ok(LookThumb {
                        key,
                        jpeg: encode_linear_image_jpeg(&image, THUMB_JPEG_QUALITY)?,
                        look_ms: t_look.elapsed().as_millis() as u64,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(LookThumbStrip { base_ms: 0, thumbs })
        })
        .await
        .map_err(|e| format!("thumbnail task panicked: {e}"))?
    }
    #[cfg(not(feature = "gpu"))]
    {
        render_strip_from_base(state, luts, adjustments, lr_seam_v1).await
    }
}

/// The host strip. Its shared mini develop mirrors the preview chain (seam
/// translation, develop, extracted look) without the camera look and the look
/// mix.
#[cfg(not(feature = "gpu"))]
async fn render_strip_from_base(
    state: State<'_, AppState>,
    luts: Vec<(String, Option<std::sync::Arc<redlnx_render::Lut3D>>)>,
    adjustments: DevelopSettings,
    lr_seam_v1: Option<bool>,
) -> Result<LookThumbStrip, String> {
    let look = super::mood_look::snapshot(&state);
    // Everything the shared develop reads beside the base pixels. The base is
    // named by the session and its checkpoint context: both change whenever
    // its pixels can.
    let develop_key = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_string(&adjustments.render_view())
            .map_err(|error| format!("thumbnail adjustments: {error}"))?
            .hash(&mut hasher);
        lr_seam_v1.unwrap_or(false).hash(&mut hasher);
        if let Some(look) = &look {
            look.source_path.hash(&mut hasher);
            for lut in look.luts.values() {
                std::sync::Arc::as_ptr(lut).hash(&mut hasher);
            }
        }
        hasher.finish()
    };

    // The smallest resident base bounds thumbnail resize work after unlock.
    let (base, cached_scene, cached_phase, develop_key, shared, session_id) = {
        let guard = state
            .manual_edit
            .0
            .lock()
            .map_err(|_| "manual-edit session lock poisoned")?;
        let session = guard
            .as_ref()
            .ok_or_else(|| "no photo loaded — open a photo first".to_string())?;
        let long = |b: &redlnx_render::PreviewBase| b.image.width.max(b.image.height);
        let source = match (
            session.derived_bases.smallest(),
            session.preview_base.as_ref(),
        ) {
            (Some(d), Some(p)) => Some(if long(d) <= long(p) { d } else { p }),
            (Some(d), None) => Some(d),
            (None, p) => p,
        }
        .ok_or_else(|| "preview base not built yet".to_string())?;
        let base = source.clone();
        let develop_key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            develop_key.hash(&mut hasher);
            session.session_id.hash(&mut hasher);
            session.checkpoint_context_revision.hash(&mut hasher);
            (base.image.width, base.image.height).hash(&mut hasher);
            session.scene_key.hash(&mut hasher);
            session.phase_key.hash(&mut hasher);
            hasher.finish()
        };
        let shared = session
            .look_thumb_develop
            .as_ref()
            .filter(|(key, _)| *key == develop_key)
            .map(|(_, developed)| developed.clone());
        (
            base,
            session.scene_key.clone(),
            session.phase_key.clone(),
            develop_key,
            shared,
            session.session_id,
        )
    };

    let reused = shared.is_some();
    let (strip, developed) = tauri::async_runtime::spawn_blocking(move || {
        let t_base = std::time::Instant::now();
        let developed = match shared {
            Some(developed) => developed,
            None => {
                let base = base.downscaled_to(THUMB_MAX_DIM);
                let adjustments = if lr_seam_v1.unwrap_or(false) {
                    redlnx_engine::lr_seam::translate_for_render(
                        &adjustments,
                        redlnx_engine::lr_seam::SeamVersion::V1Calibrated,
                    )
                    .0
                } else {
                    adjustments
                };
                let scene = cached_scene.unwrap_or_default();
                let phase = cached_phase;

                let mut developed = redlnx_render::preview::render_from_base(&base, &adjustments)
                    .map_err(|e| format!("thumbnail develop failed: {e}"))?;
                if let Some(look) = &look {
                    look.apply_for_scene(&mut developed, phase.as_deref(), &scene);
                }
                std::sync::Arc::new(developed)
            }
        };
        let base_ms = t_base.elapsed().as_millis() as u64;

        let thumbs = luts
            .into_iter()
            .map(|(key, lut)| {
                let t_look = std::time::Instant::now();
                let jpeg = match lut {
                    Some(lut) => {
                        let mut image = (*developed).clone();
                        redlnx_render::apply_3d_lut(&mut image, &lut);
                        encode_linear_image_jpeg(&image, THUMB_JPEG_QUALITY)?
                    }
                    None => encode_linear_image_jpeg(&developed, THUMB_JPEG_QUALITY)?,
                };
                Ok(LookThumb {
                    key,
                    jpeg,
                    look_ms: t_look.elapsed().as_millis() as u64,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;

        redlnx_common::trace_event!(
            "look_thumbs",
            "base_ms={} thumbs={} reused={}",
            base_ms,
            thumbs.len(),
            reused
        );
        Ok::<_, String>((LookThumbStrip { base_ms, thumbs }, developed))
    })
    .await
    .map_err(|e| format!("thumbnail task panicked: {e}"))??;
    // Kept only for the session it was developed in.
    if let Ok(mut guard) = state.manual_edit.0.lock()
        && let Some(session) = guard.as_mut()
        && session.session_id == session_id
    {
        session.look_thumb_develop = Some((develop_key, developed));
    }
    Ok(strip)
}

/// What a settled-frame render needs, cloned out of the session (Arcs and the
/// recipe only, no pixels).
#[cfg(feature = "gpu")]
#[derive(Clone)]
pub(crate) struct SettledSource {
    pub photo_path: std::path::PathBuf,
    recipe: SettledDisplay,
    checkpoint: redlnx_render::preview::PreviewCheckpoint,
    local_curves: Option<std::sync::Arc<redlnx_render::LocalCurveSelections>>,
    device_twin: Option<redlnx_render::TonescaleDeviceCheckpoint>,
}

#[cfg(feature = "gpu")]
impl SettledSource {
    /// The photo's own film, which the recipe leaves out.
    pub(crate) fn photo_pack(
        &self,
        registry: &redlnx_render::PackRegistry,
    ) -> Option<redlnx_render::PostLut> {
        super::look_packs::resolve_photo_pack(registry, &self.recipe.adjustments)
            .map(|pack| pack.post_lut())
    }
}

/// Above this a settled-frame render would read back a native-resolution
/// tier (a 24 MP readback is ~290 MB): the sample and the library previews
/// skip it instead and wait for a frame at an interactive tier.
const SETTLED_SOURCE_MAX_DIM: u32 = 4096;

/// The settled frame's tonescale checkpoint: the smallest resident tier of
/// that edit still covering `want`, else the largest one under
/// [`SETTLED_SOURCE_MAX_DIM`].
#[cfg(feature = "gpu")]
pub(crate) fn settled_source(state: &AppState, want: u32) -> Result<SettledSource, String> {
    let guard = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?;
    let session = guard
        .as_ref()
        .ok_or_else(|| "no photo loaded — open a photo first".to_string())?;
    source_from_session(session, want)
}

#[cfg(feature = "gpu")]
pub(crate) fn source_from_session(
    session: &super::manual_edit::EditSession,
    want: u32,
) -> Result<SettledSource, String> {
    let recipe = session
        .settled_display
        .clone()
        .ok_or_else(|| "no settled frame yet".to_string())?;
    let (_, slot) = session
        .tonescale
        .iter()
        .filter(|(dim, slot)| {
            slot.params_hash == recipe.params_hash && *dim <= SETTLED_SOURCE_MAX_DIM
        })
        .min_by_key(|(dim, _)| (*dim < want, dim.abs_diff(want)))
        .ok_or_else(|| "the settled checkpoint was evicted".to_string())?;
    Ok(SettledSource {
        photo_path: session.photo_path.clone(),
        recipe,
        checkpoint: slot.checkpoint.clone(),
        local_curves: slot.local_curves.clone(),
        device_twin: slot.device_twin.clone(),
    })
}

#[cfg(feature = "gpu")]
impl SettledSource {
    /// A photo that is not open, developed from `base` as the session develops
    /// it (economic, spatial, tonescale cuts), up to the tonescale checkpoint
    /// on the device: what [`render_settled`] reads. Semantic masks stay with
    /// the open photo's session.
    pub(crate) fn from_base(
        photo_path: std::path::PathBuf,
        base: &redlnx_render::PreviewBase,
        adjustments: &DevelopSettings,
        post_luts: Vec<redlnx_render::PostLut>,
    ) -> Result<Self, String> {
        use redlnx_render::preview::CutOutcome;
        let source_bound =
            redlnx_render::nonraw::bind_source_adjustments(adjustments, base.rendered_source);
        let adjustments =
            redlnx_render::operators::dcp::bind_look(source_bound.as_ref(), base.dcp_look.as_ref())
                .into_owned();
        let never = || false;
        let mut timings = Vec::new();
        let lost = || "device frames lost while developing".to_string();
        let economic = match redlnx_render::preview::render_to_economic_preview_checkpoint_timed(
            base,
            &adjustments,
            &never,
            &mut timings,
        )
        .map_err(|error| error.to_string())?
        {
            CutOutcome::Ready(checkpoint) => checkpoint,
            _ => return Err(lost()),
        };
        let spatial = match redlnx_render::preview::render_economic_to_preview_checkpoint_timed(
            &economic,
            base,
            &adjustments,
            &never,
            &mut timings,
        )
        .map_err(|error| error.to_string())?
        {
            CutOutcome::Ready(checkpoint) => checkpoint,
            _ => return Err(lost()),
        };
        let (checkpoint, device_twin, local_curves) =
            match redlnx_render::preview::render_to_tonescale_preview_checkpoint_timed(
                &spatial,
                base,
                &adjustments,
                &never,
                &redlnx_render::operators::masks_semantic::NoRasterSource,
                &redlnx_render::operators::detail::sharpening_native::NativeDetailRoute::Standard,
                &mut timings,
            )
            .map_err(|error| error.to_string())?
            {
                CutOutcome::Ready(output) => output,
                _ => return Err(lost()),
            };
        Ok(Self {
            photo_path,
            recipe: SettledDisplay {
                params_hash: redlnx_render::param_hash::tonescale_checkpoint_params_hash(
                    &adjustments,
                ),
                adjustments,
                post_luts,
            },
            checkpoint,
            local_curves: local_curves.map(std::sync::Arc::new),
            device_twin,
        })
    }
}

/// `adjustments` developed on `base` as Manual develops the open photo, on the
/// device, fitted inside `max_dim` and read back once: a style card shows the
/// photo as applying the style would show it.
#[cfg(feature = "gpu")]
pub fn develop_on_base(
    photo_path: std::path::PathBuf,
    base: &redlnx_render::PreviewBase,
    adjustments: &DevelopSettings,
    post_luts: Vec<redlnx_render::PostLut>,
    max_dim: u32,
) -> Result<redlnx_render::LinearImage, String> {
    let source = SettledSource::from_base(photo_path, base, adjustments, post_luts)?;
    render_settled(source, None, &[max_dim])?
        .pop()
        .ok_or_else(|| "nothing developed".to_string())
}

/// Rerun the settled frame's display tail with `extra` appended to its
/// post-LUTs and fit it inside each of `max_dims` in turn on the device, one
/// readback per size.
#[cfg(feature = "gpu")]
pub(crate) fn render_settled(
    source: SettledSource,
    extra: Option<redlnx_render::PostLut>,
    max_dims: &[u32],
) -> Result<Vec<redlnx_render::LinearImage>, String> {
    let SettledSource {
        photo_path,
        recipe,
        checkpoint,
        local_curves,
        device_twin,
    } = source;
    let mut post_luts = recipe.post_luts;
    post_luts.extend(extra);
    let (width, height) = checkpoint.dimensions();
    let frame_key = redlnx_render::presenter::PreviewFrameKey::full(
        photo_path.to_string_lossy().into_owned(),
        0,
        0,
        redlnx_render::presenter::PreviewTier::Progressive2048,
        width,
        height,
    );
    let never = || false;
    let frame = device_twin
        .as_ref()
        .and_then(|twin| {
            redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
                twin,
                &checkpoint,
                &recipe.adjustments,
                &post_luts,
                redlnx_render::color::OutputProfile::Srgb,
                local_curves.as_deref(),
                frame_key.clone(),
                &never,
            )
        })
        .map(|resident| resident.frame)
        .or_else(|| {
            redlnx_render::pipeline::render_display_terminal(
                &checkpoint.to_host()?,
                &recipe.adjustments,
                &post_luts,
                redlnx_render::color::OutputProfile::Srgb,
                local_curves.as_deref(),
                frame_key,
                &never,
            )
        })
        .and_then(|frame| frame.into_presented())
        .ok_or("settled display tail unavailable")?;
    let gpu = redlnx_render::gpu::context::current().ok_or("GPU context unavailable")?;
    frame.download_fitted(&gpu, max_dims)
}
