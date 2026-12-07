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
// Scene scores of the photos the photographer develops, for the Train page's
// invitation, which tells a folder's scene from the photos of it whose scores
// the catalog stores. A saved develop offers its photo; the background reads its stored viewer
// preview with the scene model once, while its folder has fewer than
// `FOLDER_SAMPLES` photos with stored scores. A photo whose viewer preview is
// not stored yet waits for the one `develop_preview::publish_asset` writes:
// Develop's when the photo is left, Smart's for the photos its strip shows.
// The grid thumbnail is never read: it is smaller than the model's input. The
// photo file is never opened. One photo at a time, once the open photo's
// renders are quiet; the device token covers the model load and the
// inference.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use redlnx_app::governor::{JobKind, governor, is_accelerated_provider};
use redlnx_catalog::Store;
use redlnx_core::preview_store::{self, Tier};

/// Photos of one folder whose scene scores a save stores: a folder with this
/// many photos with stored scores is not sampled.
const FOLDER_SAMPLES: i64 = 15;

struct Queue {
    pending: BTreeSet<String>,
    /// Saved photos without a stored viewer preview.
    waiting: BTreeSet<String>,
    /// Folders found holding [`FOLDER_SAMPLES`] photos with stored scores.
    full: BTreeSet<String>,
    running: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    pending: BTreeSet::new(),
    waiting: BTreeSet::new(),
    full: BTreeSet::new(),
    running: false,
});

fn lock() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Queue the photos of a saved develop: the save waits for nothing else.
pub(crate) fn offer(paths: impl IntoIterator<Item = String>) {
    let start = {
        let mut queue = lock();
        queue.pending.extend(paths);
        let start = !queue.running && !queue.pending.is_empty();
        queue.running |= start;
        start
    };
    if start {
        tauri::async_runtime::spawn(run());
    }
}

/// The viewer preview of the photo at `path` was written: a saved photo that
/// waited for it is queued.
pub(crate) fn published(path: &str) {
    if lock().waiting.remove(path) {
        offer([path.to_string()]);
    }
}

/// The next photo; `None` ends the run.
fn next() -> Option<String> {
    let mut queue = lock();
    let next = queue.pending.pop_first();
    queue.running = next.is_some();
    next
}

async fn run() {
    while let Some(path) = next() {
        // Without the scene model or an open catalog there is nothing to
        // store, and no reason to say so at every save.
        let Some(model) = crate::runtime_setup::resolve_scene_classifier_model_path() else {
            continue;
        };
        let Some(pool) = super::library::library_pool_if_open() else {
            continue;
        };
        if let Err(error) = sample(&Store::new(pool), &model, &path).await {
            tracing::debug!(path, %error, "scene scores of a saved develop not sampled");
        }
    }
}

/// Store the scene scores of the photo at `path` unless it has some or its
/// folder holds [`FOLDER_SAMPLES`] photos with stored scores.
async fn sample(store: &Store, model: &Path, path: &str) -> Result<(), String> {
    let Some(photo) = store
        .scene_sample_photo(path)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(());
    };
    if photo.scored || lock().full.contains(&photo.folder) {
        return Ok(());
    }
    let (root, id) = (super::library::previews_root(), photo.asset_id.to_string());
    {
        // Under the lock: a publish landing after the look finds the photo
        // waiting.
        let mut queue = lock();
        if !preview_store::has(&root, &id, Tier::Large) {
            queue.waiting.insert(path.to_string());
            return Ok(());
        }
        queue.waiting.remove(path);
    }
    let in_folder = store
        .folder_scored_photos(&photo.folder)
        .await
        .map_err(|error| error.to_string())?;
    if in_folder >= FOLDER_SAMPLES {
        lock().full.insert(photo.folder);
        return Ok(());
    }
    super::develop_prefetch::render_quiet_for(|| true).await;
    let image = tauri::async_runtime::spawn_blocking(move || {
        let bytes = preview_store::read_bytes(&root, &id, Tier::Large, false)
            .ok_or("the viewer preview is no longer stored")?;
        image::load_from_memory(&bytes).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("preview read task panicked: {error}"))??;
    let model = model.to_path_buf();
    let scores = governor()
        .acquire(JobKind::Semantic)
        .await
        .spawn_blocking("scene_sample", move |quota| {
            let classifier = redlnx_ml::SceneClassifier::load_preferred_cached_multiaxis(&model)?;
            if !is_accelerated_provider(&classifier.model.execution_provider()) {
                quota.release_gpu();
            }
            let (_, axes) = classifier
                .model
                .classify_with_axes(&image)
                .map_err(|error| error.to_string())?;
            axes.map(|axes| axes.flatten())
                .ok_or_else(|| "the scene model gave no axes".to_string())
        })
        .await
        .map_err(|error| format!("scene sample task panicked: {error}"))??;
    store
        .save_axis_scores(&[(path.to_string(), scores)])
        .await
        .map_err(|error| error.to_string())
}
