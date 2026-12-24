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
// Style sample commands over the bridge render path
// (`redlnx_engine::batch_preview`). Read-only: the sample JPEGs land in a temp
// dir, never next to the RAWs. For the photo open in Manual Edit its decoded
// frame is reused.

use std::path::Path;

use redlnx_common::{DevelopSettings, StyleAdjustmentPreview};
use redlnx_core::RawLinearFrame;
use redlnx_engine::bridge::SeamVersion;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::State;

use crate::state::AppState;

/// One rendered viewer-tier style sample. The open photo develops on its
/// session base; any other photo decodes the RAW through
/// `render_sample_to_file`. Cached by photo, the caller's pack identity and
/// the develop it renders, so revisiting an A/B renders nothing again.
///
/// A library style or an imported preset is shown as applying it would develop
/// the photo: a one-photo plan, which reads the develop the photo has and its
/// job, so it runs before the cache is looked up. The card projection is the
/// fallback for any other style.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleSample {
    pub path_render: String,
    pub cached: bool,
    /// The develop the sample renders: what applying the style writes.
    pub adjustments: DevelopSettings,
}

/// The open photo's session base fitted inside `max_dim`: the smallest
/// resident base that still covers `max_dim`, else the largest one.
fn resident_style_base(
    state: &AppState,
    raw_path: &Path,
    max_dim: u32,
) -> Result<redlnx_render::PreviewBase, String> {
    let guard = state.manual_edit.0.lock().map_err(|e| e.to_string())?;
    let session = guard
        .as_ref()
        .filter(|s| s.photo_path == raw_path)
        .ok_or("sample photo is no longer open")?;
    let long = |b: &redlnx_render::PreviewBase| b.image.width.max(b.image.height);
    let bases = || {
        session
            .derived_bases
            .iter()
            .map(|(_, base)| &**base)
            .chain(session.preview_base.as_deref())
    };
    let source = bases()
        .filter(|base| long(base) >= max_dim)
        .min_by_key(|base| long(base))
        .or_else(|| bases().max_by_key(|base| long(base)))
        .ok_or("preview base not built yet")?;
    // Only the fitted copy leaves the session lock; no RAW decode per sample.
    Ok(source.downscaled_to(max_dim))
}

/// The open photo's decoded frame when `raw_path` is that photo and the frame
/// is still the plain decode a style sample would make (no camera profile or
/// Bayer source re-decode), so the sample skips decoding the RAW again.
fn resident_sample_frame(
    state: &AppState,
    raw_path: &Path,
) -> Option<(std::sync::Arc<RawLinearFrame>, Option<u16>)> {
    let guard = state.manual_edit.0.lock().ok()?;
    guard
        .as_ref()
        .filter(|session| {
            session.photo_path == raw_path
                && session.active_dcp_path.is_none()
                && session.bayer_source_decode_count == 0
        })
        .map(|session| (session.frame.clone(), session.exif_orientation))
}

/// The develop applying the style would write on this photo: its one-photo
/// plan at `style_strength`. An abstention is the error it is.
async fn planned_adjustments(
    app: &tauri::AppHandle,
    style_id: &str,
    raw_path: &str,
    style_strength: Option<f32>,
) -> Result<DevelopSettings, String> {
    let planned = redlnx_app_commands_catalog::tauri_commands::import_apply::build_plan(
        app,
        style_id.to_string(),
        vec![raw_path.to_string()],
        style_strength,
        Default::default(),
        false,
        true,
    )
    .await?;
    let entry = planned
        .plan
        .entries
        .into_iter()
        .next()
        .ok_or("style plan is empty")?;
    match entry.verdict.decision {
        redlnx_engine::predict_style::StyleDecision::Abstain { reason } => Err(reason),
        _ => Ok(entry.verdict.adjustments),
    }
}

/// The develop with its camera look resolved, and that look as a render-tail
/// table; a rendered (non-RAW) source carries none.
fn with_camera_look(
    mut adjustments: DevelopSettings,
    rendered: bool,
) -> (DevelopSettings, Vec<redlnx_render::PostLut>) {
    let look = (!rendered).then(|| redlnx_app::camera_looks::prepare_camera_look(&mut adjustments));
    (adjustments, look.flatten().into_iter().collect())
}

#[tauri::command]
pub async fn preview_style_sample(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    raw_path: String,
    style_id: Option<String>,
    pack_hash: String,
    adjustments: Option<StyleAdjustmentPreview>,
    style_strength: Option<f32>,
) -> Result<StyleSample, String> {
    let seam = SeamVersion::V0Identity;
    let planned = style_id
        .as_deref()
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .is_some_and(|id| {
            let library = state.style_library.lock();
            library.is_ok_and(|library| library.get_profile(id).is_some())
                || super::imported_styles::fixed_preset(&state.style_library_path, id)
                    .is_ok_and(|preset| preset.is_some())
        });
    let rendered = Path::new(&raw_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(redlnx_render::nonraw::is_nonraw_render_extension);
    let (adjustments, post_luts) = match (planned, adjustments) {
        (true, _) => {
            let style_id = style_id.as_deref().unwrap_or_default();
            let develop = planned_adjustments(&app, style_id, &raw_path, style_strength).await?;
            with_camera_look(develop, rendered)
        }
        (false, Some(card)) => with_camera_look(
            super::imported_styles::adjustments_from_preview(&card),
            rendered,
        ),
        (false, None) => return Err("style not found".to_string()),
    };
    let shown = adjustments.clone();
    let style_key = serde_json::to_vec(&adjustments.render_view())
        .map_err(|error| format!("style sample adjustments: {error}"))?;
    let max_dim = redlnx_engine::batch_preview::SAMPLE_MAX_DIM;
    // The open photo's viewer sample develops on its session base, on the
    // device, as Manual shows it; a photo that is not open keeps the export
    // path from its RAW. The two cache apart, so the base is taken first.
    let device_base = resident_style_base(&state, Path::new(&raw_path), max_dim).ok();
    let mut hasher = Sha256::new();
    hasher.update(raw_path.as_bytes());
    if rendered {
        hasher.update(b"rendered-develop-v2");
    }
    hasher.update([0]);
    hasher.update(pack_hash.as_bytes());
    hasher.update([0]);
    hasher.update(&style_key);
    if device_base.is_some() {
        hasher.update(b"viewer-device-v1");
    }
    let digest = hex::encode(hasher.finalize());
    let output_dir = std::env::temp_dir().join("redlnx").join("style-samples");
    let output_path = output_dir.join(format!("{digest}.jpg"));
    if output_path.is_file() {
        return Ok(StyleSample {
            path_render: output_path.to_string_lossy().into_owned(),
            cached: true,
            adjustments: shown,
        });
    }

    let resident = device_base
        .is_none()
        .then(|| resident_sample_frame(&state, Path::new(&raw_path)))
        .flatten();
    // The export path decodes and develops in the Governor's share, not on the
    // global pool where the open photo's render operators run.
    let export_quota = match device_base {
        Some(_) => None,
        None => Some(
            redlnx_app::governor::governor()
                .acquire(redlnx_app::governor::JobKind::DevelopPreview)
                .await,
        ),
    };
    let rendered_path = output_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&output_dir)
            .map_err(|error| format!("cannot create style sample cache: {error}"))?;
        let staging = output_dir.join(format!(".{digest}.{}.tmp", std::process::id()));
        if let Some(base) = device_base {
            let (view, _) = redlnx_engine::lr_seam::translate_for_render(&adjustments, seam);
            #[cfg(feature = "gpu")]
            let image = redlnx_app_commands_develop::tauri_commands::look_thumbs::develop_on_base(
                std::path::PathBuf::from(&raw_path),
                &base,
                &view,
                post_luts,
                max_dim,
            )
            .map_err(|error| format!("style sample render: {error}"))?;
            #[cfg(not(feature = "gpu"))]
            let image = {
                let mut image = redlnx_render::preview::render_from_base(&base, &view)
                    .map_err(|error| format!("style sample render: {error}"))?;
                for look in &post_luts {
                    redlnx_render::apply_3d_lut_weighted(&mut image, &look.lut, look.weight);
                }
                image
            };
            let options = redlnx_render::RenderOptions {
                quality: 85,
                metadata: Some(redlnx_render::ExportMetadata::default()),
                ..Default::default()
            };
            return redlnx_render::encoders::encode(&image, &staging, &options)
                .map_err(|error| error.to_string())
                .and_then(|_| {
                    std::fs::rename(&staging, &rendered_path).map_err(|error| error.to_string())
                })
                .map_err(|error| {
                    let _ = std::fs::remove_file(&staging);
                    format!("publish style sample: {error}")
                });
        }
        let pool = redlnx_app::job_runner::build_worker_pool(
            "style-sample",
            export_quota
                .as_ref()
                .map_or(1, |quota| quota.decode_workers),
        )?;
        let _quota = export_quota;
        let result = pool
            .install(|| {
                let (frame, orientation) = match resident {
                    Some(resident) => resident,
                    None => {
                        let frame = redlnx_render::nonraw::decode_photo_frame(
                            Path::new(&raw_path),
                            None,
                            Default::default(),
                        )
                        .map_err(|error| format!("RAW decode failed: {error}"))?;
                        let orientation = redlnx_core::RawProcessor::new()
                            .extract_exif_metadata(Path::new(&raw_path))
                            .orientation;
                        (std::sync::Arc::new(frame), orientation)
                    }
                };
                redlnx_engine::batch_preview::render_sample_to_file(
                    &frame,
                    orientation,
                    &adjustments,
                    seam,
                    &post_luts,
                    &staging,
                )
            })
            .and_then(|()| {
                std::fs::rename(&staging, &rendered_path)
                    .map_err(|error| format!("publish style sample: {error}"))
            });
        if result.is_err() {
            let _ = std::fs::remove_file(staging);
        }
        result
    })
    .await
    .map_err(|error| format!("style sample task panicked: {error}"))??;

    Ok(StyleSample {
        path_render: output_path.to_string_lossy().into_owned(),
        cached: false,
        adjustments: shown,
    })
}
