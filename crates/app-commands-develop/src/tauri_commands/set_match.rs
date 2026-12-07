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
// "Match to this photo": the photos marked in the filmstrip levelled onto the
// one open in the develop. The proposal is the plan value itself: the preview
// renders it, and the style apply's own commit and undo write and restore it
// (`commit_import_apply`, `undo_import_apply`), so a match has no writer of
// its own. As there, a plan photo's id is its library path.

use std::path::PathBuf;

use redlnx_common::DevelopSettings;
use redlnx_engine::batch_plan::BatchPlan;
use redlnx_engine::lr_seam::SeamVersion;
use redlnx_engine::set_match::selection::{UniformSetOutcome, UniformSetPhoto, uniform_set_plan};
use serde::Serialize;

use super::library::library_pool;
use super::settings_paste::photo_settings;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedPhoto {
    path: String,
    changed: bool,
    /// The correction it needed passed the solver's caps.
    clamped: bool,
    /// Photometric outlier of the set, still matched.
    outlier: bool,
    adjustments: DevelopSettings,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MatchProposal {
    #[serde(rename_all = "camelCase")]
    Plan {
        plan: BatchPlan,
        /// Most photos hit the caps: the set is a continuum of lights.
        hetero_warning: bool,
        photos: Vec<MatchedPhoto>,
    },
    /// Distinct lights in one selection: matched one group at a time.
    MultiEnvironment { groups: Vec<Vec<String>> },
}

/// Solve the match of `paths` onto `guide`, the photo open in the develop,
/// whose unsaved state is `guide_adjustments`. Nothing is written.
#[tauri::command]
pub async fn set_match_propose(
    paths: Vec<String>,
    guide: String,
    guide_adjustments: DevelopSettings,
) -> Result<MatchProposal, String> {
    let store = redlnx_catalog::Store::new(library_pool().await?);
    let mut paths = paths;
    if !paths.contains(&guide) {
        paths.insert(0, guide.clone());
    }
    let mut imported = store
        .imported_master_develop_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    // The match the user waits on, under the Governor's foreground grant.
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::Processing)
        .await;
    tauri::async_runtime::spawn_blocking(move || {
        let mut set = Vec::with_capacity(paths.len());
        let mut hero = None;
        for path in paths {
            let raw_path = PathBuf::from(&path);
            let base = if path == guide {
                hero = Some(set.len());
                guide_adjustments.clone()
            } else {
                photo_settings(&raw_path, imported.remove(&path))?
            };
            set.push(UniformSetPhoto {
                id: path,
                raw_path,
                base,
            });
        }
        // As many photos decoded side by side as the grant and the RAM render
        // part hold, each holding its memory there.
        let caps = [Some(redlnx_engine::set_match::stats_tap::TAP_BASE_DIM)];
        let raws: Vec<&PathBuf> = set.iter().map(|photo| &photo.raw_path).collect();
        let admit = |path: &std::path::Path| {
            redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                .acquire(
                    redlnx_app::export_budget::estimate_photo(path, &caps).unwrap_or(0),
                    || false,
                )
        };
        let decode = redlnx_engine::photo_threads::DecodeAdmission {
            threads: redlnx_app::export_budget::plan(&raws, &caps, quota.decode_workers).workers,
            admit: &admit,
        };
        Ok(match uniform_set_plan(&set, hero, &decode)? {
            UniformSetOutcome::MultiEnvironment { clusters, .. } => {
                MatchProposal::MultiEnvironment { groups: clusters }
            }
            UniformSetOutcome::Plan(matched) => {
                let photos = matched
                    .plan
                    .entries
                    .iter()
                    .zip(&matched.per_photo)
                    .map(|(entry, (_, delta))| MatchedPhoto {
                        path: entry.raw_path.clone(),
                        changed: !delta.is_zero(),
                        clamped: delta.clamped,
                        outlier: delta.outlier,
                        adjustments: entry.verdict.adjustments.clone(),
                    })
                    .collect();
                MatchProposal::Plan {
                    plan: matched.plan,
                    hetero_warning: matched.hetero_warning,
                    photos,
                }
            }
        })
    })
    .await
    .map_err(|error| format!("set match task panicked: {error}"))?
}

/// One photo of a proposal as the commit will write it: the bridge's sample
/// render, the same path its WYSIWYG gate compares against the committed
/// photo. Returns the JPEG's path.
#[tauri::command]
pub async fn set_match_preview(
    path: String,
    adjustments: DevelopSettings,
) -> Result<String, String> {
    let identity =
        serde_json::to_vec(&adjustments.render_view()).map_err(|error| error.to_string())?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(path.as_bytes());
    hasher.update(&identity);
    let dir = std::env::temp_dir().join("redlnx").join("set-match");
    let out = dir.join(format!("{}.jpg", hasher.finalize().to_hex()));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let raw_path = PathBuf::from(&path);
        let mut adjustments = adjustments;
        let post_luts: Vec<redlnx_render::PostLut> =
            redlnx_app::camera_looks::prepare_camera_look(&mut adjustments)
                .into_iter()
                .collect();
        let frame = redlnx_render::nonraw::decode_photo_frame(&raw_path, None, Default::default())
            .map_err(|error| format!("decode {path}: {error}"))?;
        let orientation = redlnx_core::RawProcessor::new()
            .extract_exif_metadata(&raw_path)
            .orientation;
        let staging = dir.join(format!(".{}.{}.tmp", std::process::id(), hasher_tag(&out)));
        redlnx_engine::batch_preview::render_sample_to_file(
            &frame,
            orientation,
            &adjustments,
            SeamVersion::V0Identity,
            &post_luts,
            &staging,
        )?;
        std::fs::rename(&staging, &out).map_err(|error| error.to_string())?;
        Ok(out.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| format!("set match preview task panicked: {error}"))?
}

/// The output's stem: concurrent previews of one process stage apart.
fn hasher_tag(out: &std::path::Path) -> String {
    out.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}
