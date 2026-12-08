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
// A style from the Mood gallery on a photo or a set: the styles drawer's
// plan, predicted from each photo's develop without its Mood, then the Mood
// put back on top of the style's levers. The command returns once the catalog
// holds the style; the thumbnails follow in the background. The photo open in
// the page (`open`) takes it on the develop its session holds, a virtual
// copy's own included, and the session saves it.

use std::collections::HashMap;
use std::path::Path;

use rayon::prelude::*;
use redlnx_app_commands_develop::tauri_commands::{mood, mood_jobs};
use redlnx_common::DevelopSettings;
use redlnx_engine::mood::{rebase, without_mood};
use redlnx_engine::predict_style::StyleDecision;
use tauri::{AppHandle, Manager};

use super::log_command_error;
use crate::state::AppState;

#[derive(serde::Deserialize)]
pub struct OpenDevelop {
    path: String,
    adjustments: DevelopSettings,
}

#[tauri::command]
pub async fn mood_apply_style(
    app: AppHandle,
    style_id: String,
    paths: Vec<String>,
    strength: Option<f32>,
    open: Option<OpenDevelop>,
) -> Result<Option<DevelopSettings>, String> {
    // Tauri builds a command's future on the main thread (1 MB on Windows):
    // the plan's future lives on the heap.
    Box::pin(apply(app, style_id, paths, strength, open))
        .await
        .inspect_err(|error| log_command_error("mood_apply_style", error))
}

/// The develop a photo has now, with the sidecar's stamp it was read from: the
/// one RedLnx saved as it is, else the one Manual opens
/// ([`mood::resolve_develop`]). `imported` is what the catalog holds of it.
pub(super) fn current_develop(
    path: &Path,
    imported: Option<&redlnx_catalog::ImportedDevelop>,
) -> Result<(DevelopSettings, Option<redlnx_catalog::XmpStamp>), String> {
    match imported.filter(|develop| develop.redlnx_saved) {
        Some(develop) => Ok((develop.adjustments.clone(), develop.xmp_stamp)),
        None => mood::resolve_develop(path, imported),
    }
}

async fn apply(
    app: AppHandle,
    style_id: String,
    paths: Vec<String>,
    strength: Option<f32>,
    open: Option<OpenDevelop>,
) -> Result<Option<DevelopSettings>, String> {
    // Saved as of this read: a set write landing while the style plans is
    // newer and keeps its levers.
    let read_at = chrono::Utc::now();
    let state = app.state::<AppState>();
    let env = mood::MoodEnv::for_app(&app, &state).await?;
    let (develops, photos) = tokio::join!(
        env.store.imported_master_develop_for_paths(&paths),
        env.store.mood_photos_by_paths(&paths)
    );
    let develops = develops.map_err(|error| error.to_string())?;
    let photos = photos.map_err(|error| error.to_string())?;
    let open_path = open.as_ref().map(|open| open.path.clone());
    let targets: Vec<String> = paths
        .into_iter()
        .filter(|path| {
            photos
                .get(path)
                .is_some_and(|photo| open_path.as_ref() == Some(path) || !photo.has_copies)
        })
        .collect();
    // The photos never developed here read their XMP and EXIF, from a NAS too:
    // on the Governor's share, not on the global pool the open photo renders on.
    let quota = redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::DevelopPreview)
        .await;
    let current: HashMap<_, _> = tauri::async_runtime::spawn_blocking(move || {
        let pool = redlnx_app::job_runner::build_worker_pool("mood", quota.decode_workers)?;
        let _quota = quota;
        Ok::<_, String>(pool.install(|| {
            targets
                .into_par_iter()
                .filter_map(|path| {
                    if let Some(open) = open.as_ref().filter(|open| open.path == path) {
                        return Some((path, (open.adjustments.clone(), None)));
                    }
                    let resolved = current_develop(Path::new(&path), develops.get(&path)).ok()?;
                    Some((path, resolved))
                })
                .collect()
        }))
    })
    .await
    .map_err(|error| format!("mood style task panicked: {error}"))??;
    let bases = current
        .iter()
        .map(|(path, (adjustments, _))| (path.clone(), without_mood(adjustments)))
        .collect();
    let plan = super::import_apply::build_plan(
        &app,
        style_id,
        current.keys().cloned().collect(),
        strength,
        bases,
        false,
        false,
    )
    .await?;
    let mut written = Vec::new();
    let mut opened = None;
    for entry in &plan.plan.entries {
        if matches!(entry.verdict.decision, StyleDecision::Abstain { .. }) {
            continue;
        }
        let Some((adjustments, xmp)) = current.get(&entry.raw_path) else {
            continue;
        };
        let mut adjustments = adjustments.clone();
        let facts = photos
            .get(&entry.raw_path)
            .and_then(|photo| photo.facts.as_ref());
        rebase(&mut adjustments, entry.verdict.adjustments.clone(), facts);
        if open_path.as_ref() == Some(&entry.raw_path) {
            opened = Some(adjustments);
            continue;
        }
        written.push(redlnx_catalog::MoodDevelop {
            path: entry.raw_path.clone(),
            adjustments,
            xmp: *xmp,
        });
    }
    env.store
        .save_native_develops(&written, read_at)
        .await
        .map_err(|error| error.to_string())?;
    let mut saved: HashMap<_, _> = written
        .iter()
        .map(|develop| (develop.path.clone(), develop.adjustments.clone()))
        .collect();
    // The journal keeps a photo's own develop, which a virtual copy's is not.
    if let (Some(path), Some(adjustments)) = (&open_path, &opened)
        && photos.get(path).is_some_and(|photo| !photo.has_copies)
    {
        saved.insert(path.clone(), adjustments.clone());
    }
    if let Err(error) = super::import_apply::record_predictions(&plan.plan, &saved, false).await {
        tracing::warn!(%error, "style prediction not journaled");
    }
    mood_jobs::enqueue(
        &env,
        written.into_iter().map(|develop| develop.path).collect(),
        Vec::new(),
    );
    Ok(opened)
}
