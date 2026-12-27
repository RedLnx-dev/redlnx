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
// What a Mood write leaves to the background, in this order: the photos RedLnx
// never developed are resolved and written; every written photo gets its
// thumbnail; a photo without facts is measured once (content, then the scene
// classifier) and, when its own rows differ, written and shown again; then its
// viewer preview, published as Manual publishes the photo it leaves; last,
// history and XMP. Within each step the photos the strip shows go first.
// Every photo is developed as Manual develops the open one, on the device up
// to one readback; every batch yields to the develop render through the
// Governor and runs on its share of the cores.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;
use redlnx_app::governor::{JobKind, governor};
use redlnx_common::{DevelopSettings, MoodFacts};
use redlnx_engine::mood::{self, MoodEdit};
use redlnx_render::{LinearImage, PreviewBase, RenderContext};

use super::mood::MoodEnv;

/// Photos resolved per background write.
const DEVELOP_BATCH: usize = 64;
/// Thumbnails decoded side by side.
const THUMB_BATCH: usize = 16;
const FACTS_BATCH: usize = 8;
/// Viewer previews per step; each one decodes its photo at the viewer size.
const LARGE_BATCH: usize = 4;
const PERSIST_BATCH: usize = 32;
/// Thumbnail bases kept between writes: host pixels at the thumbnail size,
/// about 1 MB each (`thumb_base` keeps no RAW plane).
const BASE_CACHE: usize = 256;

#[derive(Default)]
struct Queue {
    env: Option<MoodEnv>,
    /// Photos RedLnx never developed, with the edit still to apply.
    edits: HashMap<String, MoodEdit>,
    thumbs: Vec<String>,
    facts: Vec<String>,
    /// Photos whose thumbnail is shown and whose viewer preview is still old.
    large: Vec<String>,
    persist: Vec<String>,
    visible: Vec<String>,
    known: HashMap<String, MoodFacts>,
    running: bool,
    last_write: Option<std::time::Instant>,
}

/// Quiet after the last write before the off-screen photos are redone.
const WRITE_SETTLE: std::time::Duration = std::time::Duration::from_secs(2);

fn queue() -> &'static Mutex<Queue> {
    static QUEUE: OnceLock<Mutex<Queue>> = OnceLock::new();
    QUEUE.get_or_init(Mutex::default)
}

fn lock() -> std::sync::MutexGuard<'static, Queue> {
    queue()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn push_unique(list: &mut Vec<String>, path: &str) {
    if !list.iter().any(|queued| queued == path) {
        list.push(path.to_string());
    }
}

/// Up to `n` of `list`, the visible ones first, taken off the list.
fn take(list: &mut Vec<String>, visible: &[String], n: usize) -> Vec<String> {
    let rank = |path: &String| {
        visible
            .iter()
            .position(|shown| shown == path)
            .unwrap_or(usize::MAX)
    };
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by_key(|&i| rank(&list[i]));
    let chosen: HashSet<usize> = order.into_iter().take(n).collect();
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    for (i, path) in list.drain(..).enumerate() {
        if chosen.contains(&i) {
            taken.push(path);
        } else {
            kept.push(path);
        }
    }
    *list = kept;
    taken.sort_by_key(rank);
    taken
}

pub(crate) fn remember_facts(facts: impl IntoIterator<Item = (String, MoodFacts)>) {
    lock().known.extend(facts);
}

/// The facts already in memory for `path`; never measured here.
pub(crate) fn known_facts(path: &str) -> Option<MoodFacts> {
    lock().known.get(path).cloned()
}

pub(crate) fn has_pending_edit(path: &str) -> bool {
    lock().edits.contains_key(path)
}

pub(crate) fn set_visible(paths: Vec<String>) {
    lock().visible = paths;
}

/// Hand a write to the background: `written` photos are in the catalog,
/// `queued` ones still need their develop.
pub fn enqueue(env: &MoodEnv, written: Vec<String>, queued: Vec<(String, MoodEdit)>) {
    let start = {
        let mut q = lock();
        q.env = Some(env.clone());
        q.last_write = Some(std::time::Instant::now());
        for path in &written {
            push_unique(&mut q.thumbs, path);
            push_unique(&mut q.persist, path);
        }
        for (path, edit) in queued {
            let merged = match q.edits.remove(&path) {
                Some(earlier) => merge(earlier, edit),
                None => edit,
            };
            q.edits.insert(path, merged);
        }
        let start = !q.running;
        q.running = true;
        start
    };
    if start {
        tauri::async_runtime::spawn(run());
    }
}

/// A later edit over an earlier one still waiting: the later fields win.
fn merge(earlier: MoodEdit, later: MoodEdit) -> MoodEdit {
    MoodEdit {
        set: later.set.or(earlier.set),
        photo: later.photo.or(earlier.photo),
        monochrome: later.monochrome.or(earlier.monochrome),
        smart_nr: later.smart_nr.or(earlier.smart_nr),
        film: later.film.or(earlier.film),
        as_shot: later.as_shot.or(earlier.as_shot),
    }
}

enum Task {
    Settle(std::time::Duration),
    Develop(Vec<(String, MoodEdit)>),
    Thumbs(Vec<String>),
    Facts(Vec<String>),
    Large(Vec<String>),
    Persist(Vec<String>),
}

fn next_task() -> Option<(MoodEnv, Task)> {
    let mut q = lock();
    let env = q.env.clone()?;
    let visible = q.visible.clone();
    // The visible thumbnails go before the photos still to resolve, in one
    // batch of their own: a hidden photo in it would hold them back.
    let mut shown: Vec<String> = q
        .thumbs
        .iter()
        .filter(|path| visible.contains(path))
        .cloned()
        .collect();
    let pending_shown = q.edits.keys().filter(|path| visible.contains(path)).count();
    // Off-screen work waits for the writes to stop: a drag on the set releases
    // one write after another, and each would redo every photo of the set.
    let settle = q
        .last_write
        .map(|at| WRITE_SETTLE.saturating_sub(at.elapsed()))
        .filter(|wait| !wait.is_zero());
    let task = if !shown.is_empty() {
        q.thumbs.retain(|path| !shown.contains(path));
        Task::Thumbs(take(&mut shown, &visible, usize::MAX))
    } else if let (Some(wait), 0) = (settle, pending_shown) {
        Task::Settle(wait)
    } else if !q.edits.is_empty() {
        let mut paths: Vec<String> = q.edits.keys().cloned().collect();
        // The visible ones alone first, so their thumbnails start sooner.
        let batch = if pending_shown > 0 {
            pending_shown
        } else {
            DEVELOP_BATCH
        };
        let paths = take(&mut paths, &visible, batch);
        Task::Develop(
            paths
                .into_iter()
                .filter_map(|path| q.edits.remove(&path).map(|edit| (path, edit)))
                .collect(),
        )
    } else if !q.thumbs.is_empty() {
        Task::Thumbs(take(&mut q.thumbs, &visible, THUMB_BATCH))
    } else if !q.facts.is_empty() {
        Task::Facts(take(&mut q.facts, &visible, FACTS_BATCH))
    } else if q.large.iter().any(|path| visible.contains(path)) {
        // Scrolled past before their turn: not worth a decode any more.
        q.large.retain(|path| visible.contains(path));
        Task::Large(take(&mut q.large, &visible, LARGE_BATCH))
    } else if !q.persist.is_empty() {
        Task::Persist(take(&mut q.persist, &visible, PERSIST_BATCH))
    } else {
        q.running = false;
        return None;
    };
    Some((env, task))
}

async fn run() {
    while let Some((env, task)) = next_task() {
        if let Task::Settle(wait) = task {
            tokio::time::sleep(wait).await;
            continue;
        }
        // A develop render on screen goes first; the batch waits at its edge.
        let _ = tauri::async_runtime::spawn_blocking(|| governor().yield_to_render(|| false)).await;
        let result = match task {
            Task::Settle(_) => Ok(()),
            Task::Develop(batch) => develop(&env, batch).await,
            Task::Thumbs(paths) => thumbs(&env, paths).await,
            Task::Facts(paths) => facts(&env, paths).await,
            Task::Large(paths) => large(&env, paths).await,
            Task::Persist(paths) => persist(&env, paths).await,
        };
        if let Err(error) = result {
            tracing::warn!(target: "redlnx_app::mood", %error, "mood background step failed");
        }
    }
}

/// Resolve the develop of photos RedLnx never developed, apply their edit and
/// write them.
async fn develop(env: &MoodEnv, batch: Vec<(String, MoodEdit)>) -> Result<(), String> {
    let started = std::time::Instant::now();
    let paths: Vec<String> = batch.iter().map(|(path, _)| path.clone()).collect();
    let (develops, photos) = tokio::join!(
        env.store.imported_master_develop_for_paths(&paths),
        env.store.mood_photos_by_paths(&paths)
    );
    let develops = develops.map_err(|error| error.to_string())?;
    let photos = photos.map_err(|error| error.to_string())?;
    let quota = governor().acquire(JobKind::DevelopPreview).await;
    let env_inner = env.clone();
    let resolved = tauri::async_runtime::spawn_blocking(move || {
        let pool = share_pool(&quota)?;
        let _quota = quota;
        Ok::<_, String>(pool.install(|| {
            batch
            .into_par_iter()
            .filter_map(|(path, edit)| {
                let photo = photos.get(&path)?;
                let imported = develops.get(&path);
                let (mut adjustments, xmp) = match imported.filter(|develop| develop.redlnx_saved) {
                    Some(develop) => (develop.adjustments.clone(), develop.xmp_stamp),
                    None => match super::mood::resolve_develop(Path::new(&path), imported) {
                        Ok(resolved) => resolved,
                        Err(error) => {
                            tracing::warn!(target: "redlnx_app::mood", path, %error, "mood photo skipped");
                            return None;
                        }
                    },
                };
                if adjustments.iso.is_none() {
                    adjustments.iso = photo.iso.and_then(|iso| u32::try_from(iso).ok());
                }
                // A photo left before its turn keeps the as-shot white its edit came with.
                let (mut baseline, _) = env_inner.baseline(&path);
                baseline.as_shot = baseline.as_shot.or(edit.as_shot);
                super::mood::note(&mut adjustments, &baseline, photo.facts.as_ref());
                mood::edit_photo(&mut adjustments, &edit, photo.facts.as_ref());
                Some(redlnx_catalog::MoodDevelop {
                    path,
                    adjustments,
                    xmp,
                })
            })
            .collect::<Vec<_>>()
        }))
    })
    .await
    .map_err(|error| format!("mood develop task panicked: {error}"))??;
    env.store
        .save_native_develops(&resolved, chrono::Utc::now())
        .await
        .map_err(|error| error.to_string())?;
    super::scene_sample::offer(resolved.iter().map(|develop| develop.path.clone()));
    redlnx_common::trace_event!(
        "mood_develops",
        "photos={} elapsed_ms={}",
        resolved.len(),
        started.elapsed().as_millis() as u64
    );
    let mut q = lock();
    for develop in &resolved {
        push_unique(&mut q.thumbs, &develop.path);
        push_unique(&mut q.persist, &develop.path);
    }
    Ok(())
}

/// The RedLnx develops of `paths` and their catalog identity.
async fn current(
    env: &MoodEnv,
    paths: &[String],
) -> Result<Vec<(String, DevelopSettings, redlnx_catalog::MoodPhoto)>, String> {
    let (develops, photos) = tokio::join!(
        env.store.imported_master_develop_for_paths(paths),
        env.store.mood_photos_by_paths(paths)
    );
    let mut develops = develops.map_err(|error| error.to_string())?;
    let mut photos = photos.map_err(|error| error.to_string())?;
    Ok(paths
        .iter()
        .filter_map(|path| {
            let develop = develops
                .remove(path)
                .filter(|develop| develop.redlnx_saved)?;
            Some((path.clone(), develop.adjustments, photos.remove(path)?))
        })
        .collect())
}

/// Thumbnail bases by photo, oldest first.
type BaseCache = Mutex<VecDeque<(String, BaseKey, Arc<PreviewBase>)>>;

fn base_cache() -> &'static BaseCache {
    static CACHE: OnceLock<BaseCache> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// What a thumbnail base depends on besides the file.
#[derive(Clone, PartialEq)]
struct BaseKey {
    dcp: Option<std::path::PathBuf>,
    temperature: i32,
    hl_recon_mode: redlnx_common::HlReconMode,
}

/// The photo's thumbnail-sized base: prepared once and kept for the next write
/// as host pixels alone, without the RAW plane a device base keeps to rebuild
/// itself.
fn thumb_base(
    env: &MoodEnv,
    path: &str,
    adjustments: &DevelopSettings,
) -> Result<Arc<PreviewBase>, String> {
    let dcp = redlnx_app::camera_looks::resolve_imported_dcp(&adjustments.camera_profile);
    let key = BaseKey {
        dcp,
        temperature: redlnx_render::operators::basic::film_negative::camera_temperature(
            adjustments,
        ),
        hl_recon_mode: adjustments.hl_recon_mode,
    };
    let cached = base_cache().lock().ok().and_then(|cache| {
        cache
            .iter()
            .find(|(p, k, _)| p == path && *k == key)
            .map(|(_, _, base)| base.clone())
    });
    if let Some(base) = cached {
        return Ok(base);
    }
    let base = develop_base(env, path, adjustments, redlnx_core::previews::THUMB_MAX_DIM)?
        .detached()
        .map_err(|error| format!("thumbnail base {path}: {error}"))?;
    let base = Arc::new(base);
    if let Ok(mut cache) = base_cache().lock() {
        cache.retain(|(p, _, _)| p != path);
        if cache.len() >= BASE_CACHE {
            cache.pop_front();
        }
        cache.push_back((path.to_string(), key, base.clone()));
    }
    Ok(base)
}

/// What a base preparation gives back when the open photo renders: the photo
/// goes back in its queue.
const STEPPED_ASIDE: &str = "stepped aside for the open photo";

fn render_running() -> bool {
    *governor().render_signal().borrow()
}

/// The photo open in the session: its previews are published when it is left
/// (`develop_preview`), so the background never develops it.
fn is_open(env: &MoodEnv, path: &str) -> bool {
    env.open.as_ref().is_some_and(|open| open(Path::new(path)))
}

/// The photo's base at `max_dim`, from the frame the develop prefetch already
/// holds when it has it, else decoded here.
fn develop_base(
    env: &MoodEnv,
    path: &str,
    adjustments: &DevelopSettings,
    max_dim: u32,
) -> Result<PreviewBase, String> {
    let dcp = redlnx_app::camera_looks::resolve_imported_dcp(&adjustments.camera_profile);
    let started = std::time::Instant::now();
    let source = Path::new(path);
    // The prefetch decodes without a DCP: its frame stands only for a photo
    // that has none.
    let prefetched = dcp
        .is_none()
        .then(|| env.frames.as_ref().and_then(|peek| peek(source)))
        .flatten();
    let from_prefetch = prefetched.is_some();
    let frame = match prefetched {
        Some(frame) => frame,
        None => {
            redlnx_render::nonraw::decode_photo_frame(source, dcp.as_deref(), Default::default())
                .map_err(|error| format!("decode {path}: {error}"))?
        }
    };
    let decode_ms = started.elapsed().as_millis() as u64;
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(source);
    let aspect = if frame.height > 0 {
        frame.width as f64 / frame.height as f64
    } else {
        1.5
    };
    let lens_profile = redlnx_engine::lens_profile::resolve_for_source(
        source,
        &exif,
        aspect,
        adjustments.lens_corrections.profile_override.as_deref(),
    )
    .map(|(_, correction)| correction);
    let ctx = RenderContext {
        exif_orientation: exif.orientation,
        max_dimension: Some(max_dim),
        denoise: false,
        lens_profile,
        source_path: Some(source.to_path_buf()),
        nr_model: Some(adjustments.ai_denoise.model),
        ..RenderContext::from_exif(&exif)
    };
    // Manual's reference base: the demosaic runs on the device stage, and
    // steps aside at its next seam when the open photo renders. It waits for
    // device memory in the background lane, behind the open photo.
    let base = redlnx_render::admission_lane::scope(
        redlnx_render::admission_lane::Lane::Background,
        || {
            redlnx_render::prepare_preview_base_adjusted_with_denoise_cancellable(
                &frame,
                &ctx,
                adjustments,
                0.0,
                redlnx_render::operators::ai_denoise_bayer::BayerExecutionMode::ReuseOnly,
                &render_running,
                &render_running,
            )
        },
    )
    .map_err(|error| format!("photo base {path}: {error}"))?
    .ok_or(STEPPED_ASIDE)?;
    redlnx_common::trace_event!(
        "mood_base",
        "path={} max_dim={} from_prefetch={} decode_ms={} total_ms={}",
        path,
        max_dim,
        from_prefetch,
        decode_ms,
        started.elapsed().as_millis() as u64
    );
    Ok(base)
}

/// The base of a photo that is not open, prepared again as often as the open
/// photo's renders interrupt it.
pub(super) fn closed_base(
    env: &MoodEnv,
    path: &str,
    adjustments: &DevelopSettings,
    max_dim: u32,
) -> Result<PreviewBase, String> {
    loop {
        match develop_base(env, path, adjustments, max_dim) {
            Err(error) if error == STEPPED_ASIDE => governor().yield_to_render(|| false),
            base => return base,
        };
    }
}

/// The develop of `adjustments` on `base` as Manual develops the open photo:
/// the session's cuts up to the tonescale checkpoint on the device, then its
/// display tail with the camera look and the photo's own film.
#[cfg(feature = "gpu")]
fn settled(
    path: &str,
    base: &PreviewBase,
    adjustments: &DevelopSettings,
    packs: &redlnx_render::PackRegistry,
) -> Result<
    (
        super::look_thumbs::SettledSource,
        Option<redlnx_render::PostLut>,
    ),
    String,
> {
    let (effective, camera_look) =
        super::render_session::prepare_effective_preview_adjustments(adjustments, false, None);
    let source = super::look_thumbs::SettledSource::from_base(
        std::path::PathBuf::from(path),
        base,
        &effective,
        camera_look.into_iter().collect(),
    )?;
    let pack =
        super::look_packs::resolve_photo_pack(packs, adjustments).map(|pack| pack.post_lut());
    Ok((source, pack))
}

/// [`settled`], fitted inside the thumbnail size on the device and read back.
#[cfg(feature = "gpu")]
fn render(
    path: &str,
    base: &PreviewBase,
    adjustments: &DevelopSettings,
    packs: &redlnx_render::PackRegistry,
) -> Result<LinearImage, String> {
    let (source, pack) = settled(path, base, adjustments, packs)?;
    super::look_thumbs::render_settled(source, pack, &[redlnx_core::previews::THUMB_MAX_DIM])?
        .pop()
        .ok_or_else(|| format!("thumbnail develop {path}: nothing rendered"))
}

#[cfg(not(feature = "gpu"))]
fn render(
    _path: &str,
    _base: &PreviewBase,
    _adjustments: &DevelopSettings,
    _packs: &redlnx_render::PackRegistry,
) -> Result<LinearImage, String> {
    Err("Mood thumbnails need the GPU build".to_string())
}

fn display_rgb(image: &LinearImage) -> image::DynamicImage {
    image::DynamicImage::ImageRgb8(redlnx_render::pipeline::to_output_u8_dithered(
        image,
        redlnx_render::color::OutputProfile::Srgb,
    ))
}

/// The Governor's share of the cores for one background step: its parallel
/// work runs there, never on the global pool the open photo renders on.
pub(crate) fn share_pool(quota: &redlnx_app::governor::Quota) -> Result<rayon::ThreadPool, String> {
    redlnx_app::job_runner::build_worker_pool("mood", quota.decode_workers)
}

/// `job` on the Governor's CPU share, on the blocking pool.
async fn on_share<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let quota = governor().acquire(JobKind::DevelopPreview).await;
    tauri::async_runtime::spawn_blocking(move || {
        let pool = share_pool(&quota)?;
        let _quota = quota;
        pool.install(job)
    })
    .await
    .map_err(|error| format!("mood task panicked: {error}"))?
}

/// One photo at a time, each once the open photo's renders are quiet: a base
/// holds device memory and queue time the open photo needs, and two bases
/// side by side on one pool can each wait for the memory the other holds
/// further down the same worker's stack (see `job_runner::ExportPool`).
async fn thumbs(env: &MoodEnv, paths: Vec<String>) -> Result<(), String> {
    let started = std::time::Instant::now();
    let rows = current(env, &paths).await?;
    let count = rows.len();
    let mut missing_facts = Vec::new();
    let mut shown = Vec::new();
    for (path, adjustments, photo) in rows {
        super::develop_prefetch::render_quiet_for(|| true).await;
        if is_open(env, &path) {
            continue;
        }
        let id = photo.asset_id.to_string();
        let env_inner = env.clone();
        let (task_path, task_id) = (path.clone(), id.clone());
        let written = on_share(move || {
            let base = thumb_base(&env_inner, &task_path, &adjustments)?;
            let image = render(&task_path, &base, &adjustments, &env_inner.packs)?;
            redlnx_core::preview_store::write_webp(
                &env_inner.previews_root,
                &task_id,
                redlnx_core::preview_store::Tier::Thumb,
                &display_rgb(&image),
                redlnx_core::previews::DEFAULT_WEBP_QUALITY,
            )
            .map(|_| ())
            .map_err(|error| format!("thumbnail {task_path} not written: {error}"))
        })
        .await;
        match written {
            Ok(()) => {
                if let Some(notify) = &env.notify {
                    notify(&id, &path);
                }
                shown.push(path.clone());
            }
            Err(error) if error == STEPPED_ASIDE => push_unique(&mut lock().thumbs, &path),
            Err(error) => {
                tracing::warn!(target: "redlnx_app::mood", path, %error, "mood thumbnail skipped")
            }
        }
        if photo.facts.is_none() {
            missing_facts.push(path);
        }
    }
    redlnx_common::trace_event!(
        "mood_thumbs",
        "photos={} elapsed_ms={}",
        count,
        started.elapsed().as_millis() as u64
    );
    let mut q = lock();
    for path in missing_facts {
        if !q.known.contains_key(&path) {
            push_unique(&mut q.facts, &path);
        }
    }
    // The viewer preview decodes the photo again at its size: only for the
    // photos the strip shows. The others keep their new thumbnail and get their
    // viewer preview when they are opened and left.
    let visible = q.visible.clone();
    for path in shown.iter().filter(|path| visible.contains(path)) {
        push_unique(&mut q.large, path);
    }
    Ok(())
}

/// A photo that is not open, developed at the viewer size on the Governor's
/// share. [`STEPPED_ASIDE`] when the open photo asked for the device.
#[cfg(feature = "gpu")]
async fn develop_large(
    env: &MoodEnv,
    path: &str,
    adjustments: DevelopSettings,
    large_dim: u32,
) -> Result<
    (
        super::look_thumbs::SettledSource,
        Option<redlnx_render::PostLut>,
    ),
    String,
> {
    let quota = governor().acquire(JobKind::DevelopPreview).await;
    let (env, path) = (env.clone(), path.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        let pool = share_pool(&quota)?;
        let _quota = quota;
        pool.install(|| {
            let base = develop_base(&env, &path, &adjustments, large_dim)?;
            settled(&path, &base, &adjustments, &env.packs)
        })
    })
    .await
    .map_err(|error| format!("mood preview task panicked: {error}"))?
}

/// [`develop_large`] as many times as the open photo interrupts it.
#[cfg(feature = "gpu")]
pub(crate) async fn develop_when_quiet(
    env: &MoodEnv,
    path: &str,
    adjustments: &DevelopSettings,
    large_dim: u32,
) -> Result<
    (
        super::look_thumbs::SettledSource,
        Option<redlnx_render::PostLut>,
    ),
    String,
> {
    loop {
        super::develop_prefetch::render_quiet_for(|| true).await;
        match develop_large(env, path, adjustments.clone(), large_dim).await {
            Err(error) if error == STEPPED_ASIDE => {}
            developed => return developed,
        }
    }
}

/// The viewer preview and the thumbnail of each photo, as Manual publishes the
/// photo it leaves (`develop_preview::publish_asset`): a base at the viewer
/// size developed on the device, one photo at a time once the open photo's
/// renders are quiet. Until then the strip shows the thumbnail above.
#[cfg(feature = "gpu")]
async fn large(env: &MoodEnv, paths: Vec<String>) -> Result<(), String> {
    let large_dim = super::library_previews::configured_large_target();
    for (path, adjustments, photo) in current(env, &paths).await? {
        super::develop_prefetch::render_quiet_for(|| true).await;
        if is_open(env, &path) {
            continue;
        }
        let published = match develop_large(env, &path, adjustments, large_dim).await {
            Ok((source, pack)) => {
                super::develop_preview::publish_asset(
                    &env.store,
                    photo.asset_id,
                    source,
                    pack,
                    large_dim,
                )
                .await
            }
            Err(error) => Err(error),
        };
        match published {
            Err(error) if error == STEPPED_ASIDE => push_unique(&mut lock().large, &path),
            Err(error) => {
                tracing::warn!(target: "redlnx_app::mood", path, %error, "mood preview not published")
            }
            Ok(_) => {}
        }
    }
    Ok(())
}

#[cfg(not(feature = "gpu"))]
async fn large(_env: &MoodEnv, _paths: Vec<String>) -> Result<(), String> {
    Ok(())
}

/// Content measures of a display rendition (sRGB, 8 bit).
fn measure(rgb: &image::RgbImage) -> MoodFacts {
    let n = (rgb.width() as usize * rgb.height() as usize).max(1) as f32;
    let (mut sum, mut sum2, mut bright) = (0.0f32, 0.0f32, 0.0f32);
    let (mut warm_rb, mut warm_sum) = (0.0f32, 0.0f32);
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0.map(|v| f32::from(v) / 255.0);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        sum += y;
        sum2 += y * y;
        if r.max(g).max(b) > 0.92 {
            bright += 1.0;
        }
        if (0.2..0.8).contains(&y) {
            warm_rb += r - b;
            warm_sum += r + b;
        }
    }
    let luma = sum / n;
    MoodFacts {
        scene: String::new(),
        person: false,
        luma,
        highlights: bright / n,
        warmth: if warm_sum > 0.0 {
            (warm_rb / warm_sum * 2.5).clamp(-1.0, 1.0)
        } else {
            0.0
        },
        contrast: (sum2 / n - luma * luma).max(0.0).sqrt(),
    }
}

/// One photo's scene-model scores, `(axis, value, score)` as
/// `ImageFeatures::axis_scores` holds them.
type AxisScores = Vec<(String, String, f32)>;

/// The scene model's scores kept for the photo's job
/// ([`redlnx_catalog::Store::job_neighbours`]); none when the catalog cannot
/// tell them.
async fn job_scores(store: &redlnx_catalog::Store, path: &str) -> Vec<AxisScores> {
    let limit = redlnx_engine::adaptive_model::JOB_NEIGHBOURS as i64;
    let read = async {
        let neighbours = store.job_neighbours(path, limit).await?;
        store.axis_scores_by_paths(&neighbours).await
    };
    read.await.unwrap_or_else(|error| {
        tracing::warn!(target: "redlnx_app::mood", %error, "mood scene keyed on the photo alone");
        Vec::new()
    })
}

/// The scene key and whether a person is in it; empty when the classifier is
/// unavailable. The key is the event of the photo's job (`job`, the scores
/// kept for its neighbours, with the photo's own), as the Auto's Smart option
/// reads a job; the photo's own event when none of its neighbours has scores.
fn classify(rgb: &image::DynamicImage, job: &[AxisScores]) -> (String, bool) {
    // A runtime that fails to load panics inside ort: the content measures
    // still stand, on the row without scene.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| classify_scene(rgb, job)))
        .unwrap_or_else(|_| {
            tracing::warn!(
                target: "redlnx_app::mood",
                "mood scene skipped: the classifier panicked"
            );
            (String::new(), false)
        })
}

fn classify_scene(rgb: &image::DynamicImage, job: &[AxisScores]) -> (String, bool) {
    let Some(model_path) = crate::runtime_setup::resolve_scene_classifier_model_path() else {
        return (String::new(), false);
    };
    let loaded = match redlnx_ml::SceneClassifier::load_preferred_cached_multiaxis(&model_path) {
        Ok(loaded) => loaded,
        Err(error) => {
            tracing::warn!(target: "redlnx_app::mood", %error, "mood scene skipped");
            return (String::new(), false);
        }
    };
    let Ok((_, Some(axes))) = loaded.model.classify_with_axes(rgb) else {
        return (String::new(), false);
    };
    let own = axes.flatten();
    let prediction = axes.prediction;
    let event = if job.is_empty() {
        prediction.event
    } else {
        use redlnx_engine::adaptive_model::{kind_scores, kind_top};
        let photos = std::iter::once(own.as_slice()).chain(job.iter().map(Vec::as_slice));
        kind_top(&kind_scores(photos), "event")
    };
    let scene = event
        .filter(|event| event != "none")
        .map(|event| redlnx_common::native_look_key("event", &event))
        .unwrap_or_default();
    (
        scene,
        prediction.subject.iter().any(|subject| subject == "person"),
    )
}

/// Measure the photos once, keep the facts, and write again the ones whose
/// own rows change their levers.
async fn facts(env: &MoodEnv, paths: Vec<String>) -> Result<(), String> {
    // Saved as of this read: a set write landing while the photos are measured
    // is newer and keeps its levers.
    let read_at = chrono::Utc::now();
    let mut measured = Vec::new();
    // One photo per device token: the classifier holds it, and an interactive
    // render waiting for it gets it back between two photos. The base (a RAW
    // decode, from a NAS too) is made before the token, which every render
    // with a Mood look waits for.
    for (path, mut adjustments, photo) in current(env, &paths).await? {
        super::develop_prefetch::render_quiet_for(|| true).await;
        // Its levers are the session's; a later write measures it once left.
        if is_open(env, &path) {
            continue;
        }
        let queued = path.clone();
        let env_inner = env.clone();
        let (base_path, base_adjustments) = (path.clone(), adjustments.clone());
        let base =
            match on_share(move || thumb_base(&env_inner, &base_path, &base_adjustments)).await {
                Ok(base) => base,
                Err(error) if error == STEPPED_ASIDE => {
                    push_unique(&mut lock().facts, &queued);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(target: "redlnx_app::mood", %error, "mood facts skipped");
                    continue;
                }
            };
        let job = job_scores(&env.store, &path).await;
        let quota = governor().acquire(JobKind::Semantic).await;
        let env_inner = env.clone();
        let row = tauri::async_runtime::spawn_blocking(move || {
            let pool = share_pool(&quota)?;
            let _quota = quota;
            pool.install(|| {
                // The photo as it is under the Mood: what the recipes bend to.
                let plain = mood::without_mood(&adjustments);
                let rgb = display_rgb(&render(&path, &base, &plain, &env_inner.packs)?);
                let mut facts = measure(&rgb.to_rgb8());
                (facts.scene, facts.person) = classify(&rgb, &job);
                let before = adjustments.clone();
                mood::reapply(&mut adjustments, Some(&facts));
                let changed = adjustments != before;
                Ok::<_, String>((path, photo.asset_id, facts, changed.then_some(adjustments)))
            })
        })
        .await
        .map_err(|error| format!("mood facts task panicked: {error}"))?;
        match row {
            Ok(row) => measured.push(row),
            Err(error) if error == STEPPED_ASIDE => push_unique(&mut lock().facts, &queued),
            Err(error) => tracing::warn!(target: "redlnx_app::mood", %error, "mood facts skipped"),
        }
    }
    redlnx_common::trace_event!("mood_facts", "photos={}", measured.len());
    let mut rewritten = Vec::new();
    for (path, asset_id, facts, adjustments) in measured {
        env.store
            .save_mood_facts(asset_id, &facts)
            .await
            .map_err(|error| error.to_string())?;
        remember_facts([(path.clone(), facts)]);
        if let Some(adjustments) = adjustments {
            rewritten.push(redlnx_catalog::MoodDevelop {
                xmp: None,
                path,
                adjustments,
            });
        }
    }
    // Keep the stamp each develop already had: only the levers move.
    let stamps = env
        .store
        .imported_master_develop_for_paths(
            &rewritten.iter().map(|d| d.path.clone()).collect::<Vec<_>>(),
        )
        .await
        .map_err(|error| error.to_string())?;
    for develop in &mut rewritten {
        develop.xmp = stamps.get(&develop.path).and_then(|d| d.xmp_stamp);
    }
    env.store
        .save_native_develops(&rewritten, read_at)
        .await
        .map_err(|error| error.to_string())?;
    let mut q = lock();
    for develop in &rewritten {
        push_unique(&mut q.thumbs, &develop.path);
        push_unique(&mut q.persist, &develop.path);
    }
    Ok(())
}

/// History, XMP and its stamp for each written photo, as a Manual save does.
/// The develop is in the catalog already: a history or XMP write that fails
/// is listed in the system status with the photo, and the batch goes on.
async fn persist(env: &MoodEnv, paths: Vec<String>) -> Result<(), String> {
    use redlnx_app::command_support::security_block::{self, Feature};
    let rows = current(env, &paths).await?;
    let mut denoise = Vec::new();
    let mut pending = Vec::new();
    for (path, adjustments, _) in rows {
        let photo = Path::new(&path).to_path_buf();
        let saved_at = chrono::Utc::now();
        let writing = super::manual_edit::sidecar_writes().lock().await;
        let history = env
            .store
            .append_user_history(&photo, adjustments.clone(), saved_at)
            .await;
        let xmp_photo = photo.clone();
        let xmp_adjustments = adjustments.clone();
        let written = tauri::async_runtime::spawn_blocking(move || {
            super::manual_edit::write_xmp_sidecar(
                &xmp_photo,
                &xmp_adjustments,
                &xmp_adjustments,
                Some(redlnx_common::RENDER_VERSION),
            )
        })
        .await
        .map_err(|error| format!("mood XMP task panicked: {error}"))?;
        if let Some(stamp) = written
            .as_ref()
            .ok()
            .and_then(|xmp| redlnx_catalog::XmpStamp::of(xmp))
        {
            env.store
                .record_xmp_stamp(&path, stamp)
                .await
                .map_err(|error| error.to_string())?;
        }
        match &history {
            Ok(history) => {
                env.store
                    .project_native_history(history)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            // An XMP that failed too is listed already.
            Err(error) if written.is_ok() => {
                security_block::record(Feature::Sidecar, None, &photo, error);
            }
            Err(_) => {}
        }
        drop(writing);
        if history.is_err() || written.is_err() {
            pending.push(path.clone());
        }
        if adjustments.ai_denoise.render_strength() > 0.0 {
            denoise.push(path);
        }
    }
    if let (Some(enqueue), false) = (&env.denoise, denoise.is_empty()) {
        enqueue(denoise);
    }
    if !pending.is_empty() {
        tracing::warn!(target: "redlnx_app::mood", photos = ?pending, "mood develops kept in the catalog; their sidecars are listed in the system status");
    }
    Ok(())
}
