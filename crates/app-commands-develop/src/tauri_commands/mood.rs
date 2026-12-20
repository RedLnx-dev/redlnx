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
// The Mood page's commands: read where a photo or its set stands, preview the
// big photo while a control is dragged (nothing written), write on release.
// A write lands in the catalog before the command returns for every photo
// RedLnx already develops; a photo it never developed is resolved, written and
// shown in the background, which also writes history, XMP and thumbnails —
// the thumbnails the page says are visible first (`mood_jobs`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use redlnx_common::{DevelopSettings, MoodFacts, MoodPositions, MoodState};
use redlnx_engine::mood::{self, MoodEdit};
use serde::Serialize;
use tauri::State;

use super::mood_jobs;
use crate::state::AppState;

/// Where a Mood write reads and writes: the catalog with its collateral, the
/// preview store, the film looks, and who hears that a thumbnail changed.
#[derive(Clone)]
pub struct MoodEnv {
    pub store: Arc<redlnx_catalog::Store>,
    pub previews_root: PathBuf,
    pub packs: Arc<redlnx_render::PackRegistry>,
    pub notify: Option<ThumbnailWritten>,
    pub denoise: Option<PrepareDenoise>,
    pub frames: Option<PrefetchedFrame>,
    pub open: Option<OpenPhoto>,
    pub session: Option<SessionBaseline>,
}

/// A thumbnail was written: `(asset id, photo path)`.
pub type ThumbnailWritten = Arc<dyn Fn(&str, &str) + Send + Sync>;
/// Photos whose AI denoise is to be prepared ahead of their open.
pub type PrepareDenoise = Arc<dyn Fn(Vec<String>) + Send + Sync>;
/// The decoded frame the develop prefetch holds for a photo, left to it.
pub type PrefetchedFrame = Arc<dyn Fn(&Path) -> Option<redlnx_core::RawLinearFrame> + Send + Sync>;
/// `true` when the photo is the one open in Manual or Mood: its previews are
/// published from its own session when it is left, so nothing else develops it.
pub type OpenPhoto = Arc<dyn Fn(&Path) -> bool + Send + Sync>;
/// The baseline of the photo open in the session, when it is this one.
pub type SessionBaseline = Arc<dyn Fn(&Path) -> Option<Baseline> + Send + Sync>;

/// What a develop's Mood is read against besides the develop and the photo's
/// facts: the photo with no edit and its as-shot white (Kelvin, tint). Reading
/// the controls and moving them take the same, or the first move jumps.
#[derive(Clone, PartialEq)]
pub struct Baseline {
    pub fresh: DevelopSettings,
    pub as_shot: Option<[f32; 2]>,
}

/// The open session's baseline when it holds `path`, with the as-shot white
/// the editor sends with a move.
fn session_baseline(state: &AppState, path: &Path) -> Option<Baseline> {
    let guard = state.manual_edit.0.lock().ok()?;
    let session = guard
        .as_ref()
        .filter(|session| session.photo_path == path)?;
    let (kelvin, tint, _) = session.frame.as_shot_neutral();
    Some(Baseline {
        fresh: session.base_adjustments.clone(),
        as_shot: (kelvin > 0).then_some([kelvin as f32, tint]),
    })
}

/// A photo not open: the cold start of its file type, no as-shot white.
fn cold_baseline(path: &str) -> Baseline {
    let raw = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(redlnx_core::files::is_raw_extension);
    Baseline {
        fresh: super::manual_edit::cold_start_base(!raw, None, None),
        as_shot: None,
    }
}

/// A develop that carries no Mood starts from the one its levers read as
/// (`mood::estimate`), no lever moved; one the controls account for in nothing
/// stays without.
pub(crate) fn note(develop: &mut DevelopSettings, baseline: &Baseline, facts: Option<&MoodFacts>) {
    if develop.mood.is_none() {
        let state = mood::estimate(develop, &baseline.fresh, facts, baseline.as_shot);
        develop.mood = (!state.is_neutral()).then_some(state);
    }
}

impl MoodEnv {
    pub async fn for_app(app: &tauri::AppHandle, state: &AppState) -> Result<Self, String> {
        let pool = super::library::library_pool().await?;
        let app = app.clone();
        let frames_app = app.clone();
        let open_app = app.clone();
        let session_app = app.clone();
        Ok(Self {
            store: Arc::new(
                redlnx_catalog::Store::new(pool)
                    .with_collateral_placement(state.collateral_placement()?),
            ),
            previews_root: super::library::previews_root(),
            packs: state.pack_looks(),
            notify: Some(Arc::new(super::develop_preview::notify_library_preview)),
            denoise: Some(Arc::new(move |paths| {
                let _ = super::denoise_precompute::denoise_precompute_enqueue(app.clone(), paths);
            })),
            frames: Some(Arc::new(move |path| {
                use tauri::Manager;
                frames_app.state::<AppState>().develop_prefetch.peek(path)
            })),
            open: Some(Arc::new(move |path| {
                use tauri::Manager;
                let state = open_app.state::<AppState>();
                let open = state
                    .manual_edit
                    .0
                    .lock()
                    .ok()
                    .and_then(|guard| {
                        guard.as_ref().map(|session| {
                            session.photo_path == path && session.active_mask_owner.is_none()
                        })
                    })
                    .unwrap_or(false);
                if open {
                    super::develop_preview::mark_dirty(&state, path);
                }
                open
            })),
            session: Some(Arc::new(move |path| {
                use tauri::Manager;
                session_baseline(&session_app.state::<AppState>(), path)
            })),
        })
    }

    /// `path`'s baseline, and whether it is the photo open in the session.
    pub(crate) fn baseline(&self, path: &str) -> (Baseline, bool) {
        match self.session.as_ref().and_then(|of| of(Path::new(path))) {
            Some(baseline) => (baseline, true),
            None => (cold_baseline(path), false),
        }
    }
}

/// One photo of a Mood read.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodPhotoState {
    pub path: String,
    /// Where this photo's controls stand: the set's value plus its offset.
    pub positions: MoodPositions,
    pub offset: MoodPositions,
    pub monochrome: bool,
    pub smart_nr: bool,
    pub film: Option<String>,
    pub film_amount: Option<f32>,
    /// The scene and content measures are in: the photo takes its own rows.
    pub has_facts: bool,
}

/// A set as the Mood page shows it: the set's controls (the first photo
/// that carries a Mood) and every photo's own.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodSetState {
    pub set: MoodPositions,
    pub monochrome: bool,
    pub smart_nr: bool,
    pub photos: Vec<MoodPhotoState>,
}

/// What a write did before returning.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodWriteReceipt {
    /// Photos whose new levers are in the catalog.
    pub written: usize,
    /// Photos RedLnx never developed, written in the background.
    pub queued: usize,
    /// Photos outside the catalog or with virtual copies, left as they are.
    pub skipped: usize,
    pub elapsed_ms: u64,
}

/// Queries a set read runs side by side: decoding every develop in one task
/// holds a single thread.
const READ_STREAMS: usize = 4;

/// The develops the catalog holds for `paths` with their facts.
async fn catalog_photos(
    env: &MoodEnv,
    paths: &[String],
) -> Result<
    (
        HashMap<String, redlnx_catalog::ImportedDevelop>,
        HashMap<String, redlnx_catalog::MoodPhoto>,
    ),
    String,
> {
    let mut reads = tokio::task::JoinSet::new();
    for part in paths.chunks(paths.len().div_ceil(READ_STREAMS).max(1)) {
        let (store, part) = (env.store.clone(), part.to_vec());
        reads.spawn(async move {
            let (develops, photos) = tokio::join!(
                store.imported_master_develop_for_paths(&part),
                store.mood_photos_by_paths(&part)
            );
            Ok::<_, redlnx_catalog::CatalogError>((develops?, photos?))
        });
    }
    let (mut develops, mut photos) = (HashMap::new(), HashMap::new());
    while let Some(read) = reads.join_next().await {
        let (part_develops, part_photos) = read
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        develops.extend(part_develops);
        photos.extend(part_photos);
    }
    mood_jobs::remember_facts(
        photos
            .iter()
            .filter_map(|(path, photo)| Some((path.clone(), photo.facts.clone()?))),
    );
    Ok((develops, photos))
}

/// Where each photo of `paths` stands; the photo open in the session as
/// `open` has it, when given, unsaved edits included.
pub fn read(
    env: &MoodEnv,
    paths: &[String],
    develops: &HashMap<String, redlnx_catalog::ImportedDevelop>,
    photos: &HashMap<String, redlnx_catalog::MoodPhoto>,
    open: Option<&DevelopSettings>,
) -> MoodSetState {
    let photos: Vec<MoodPhotoState> = paths
        .iter()
        .map(|path| {
            let (baseline, is_open) = env.baseline(path);
            let saved = develops
                .get(path)
                .filter(|develop| develop.redlnx_saved)
                .map(|develop| &develop.adjustments);
            let facts = photos.get(path).and_then(|photo| photo.facts.as_ref());
            let mut adjustments = open.filter(|_| is_open).or(saved).cloned();
            if let Some(adjustments) = &mut adjustments {
                if is_open {
                    note_open(path, adjustments, &baseline, facts);
                } else {
                    note(adjustments, &baseline, facts);
                }
            }
            let adjustments = adjustments.as_ref();
            let state = adjustments
                .and_then(|adjustments| adjustments.mood.clone())
                .unwrap_or_default();
            MoodPhotoState {
                path: path.clone(),
                positions: state.positions(),
                offset: state.offset,
                monochrome: state.monochrome,
                smart_nr: state.smart_nr,
                film: adjustments.and_then(|adjustments| adjustments.look_pack.clone()),
                film_amount: adjustments.and_then(|adjustments| adjustments.look_pack_amount),
                has_facts: facts.is_some(),
            }
        })
        .collect();
    let set = paths
        .iter()
        .filter_map(|path| develops.get(path).filter(|develop| develop.redlnx_saved))
        .find_map(|develop| develop.adjustments.mood.clone())
        .unwrap_or_default();
    MoodSetState {
        set: set.set,
        monochrome: set.monochrome,
        smart_nr: set.smart_nr,
        photos,
    }
}

/// Where each photo of `paths` stands, from the catalog; the open photo from
/// `open`, its develop in the editor.
#[tauri::command]
pub async fn mood_read(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    open: Option<DevelopSettings>,
) -> Result<MoodSetState, String> {
    // Tauri builds a command's future on the main thread (1 MB on Windows):
    // the catalog reads live on the heap, as the open's do.
    Box::pin(async move {
        let env = MoodEnv::for_app(&app, &state).await?;
        let (develops, photos) = catalog_photos(&env, &paths).await?;
        Ok(read(&env, &paths, &develops, &photos, open.as_ref()))
    })
    .await
}

/// What the open photo's Mood was last read on (path, develop, baseline,
/// facts) and the Mood read: a drag previews the same develop at every sample.
type Noted = (
    (String, DevelopSettings, Baseline, Option<MoodFacts>),
    Option<MoodState>,
);
static NOTED: Mutex<Option<Noted>> = Mutex::new(None);

/// [`note`] on the open photo's develop, kept in [`NOTED`]: the page's read
/// and the previews of a drag estimate the same develop once.
fn note_open(
    path: &str,
    develop: &mut DevelopSettings,
    baseline: &Baseline,
    facts: Option<&MoodFacts>,
) {
    if develop.mood.is_some() {
        return;
    }
    let read = (
        path.to_string(),
        develop.clone(),
        baseline.clone(),
        facts.cloned(),
    );
    let mut noted = NOTED.lock().unwrap_or_else(PoisonError::into_inner);
    if noted.as_ref().is_none_or(|(last, _)| *last != read) {
        note(develop, baseline, facts);
        *noted = Some((read, develop.mood.clone()));
    }
    develop.mood = noted.as_ref().and_then(|(_, mood)| mood.clone());
}

/// The big photo's levers with `edit` applied, for the preview while a control
/// is dragged. Pure: nothing is written, the facts come from memory only.
#[tauri::command(async)]
pub fn mood_preview(
    app: tauri::AppHandle,
    path: String,
    adjustments: DevelopSettings,
    edit: MoodEdit,
) -> DevelopSettings {
    use tauri::Manager;
    let facts = mood_jobs::known_facts(&path);
    let mut adjustments = adjustments;
    if adjustments.mood.is_none() {
        let baseline = session_baseline(&app.state::<AppState>(), Path::new(&path))
            .unwrap_or_else(|| cold_baseline(&path));
        note_open(&path, &mut adjustments, &baseline, facts.as_ref());
    }
    mood::edit_photo(&mut adjustments, &edit, facts.as_ref());
    adjustments
}

/// Write `edit` on every photo of `paths` (one path: that photo alone).
#[tauri::command]
pub async fn mood_write(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    edit: MoodEdit,
) -> Result<MoodWriteReceipt, String> {
    Box::pin(async move {
        let env = MoodEnv::for_app(&app, &state).await?;
        write(&env, &paths, &edit).await
    })
    .await
}

/// The thumbnails the page shows: they are made first.
#[tauri::command]
pub fn mood_visible(paths: Vec<String>) {
    mood_jobs::set_visible(paths);
}

/// The set write: photos RedLnx develops take the edit now, from the catalog;
/// the others are queued with it.
pub async fn write(
    env: &MoodEnv,
    paths: &[String],
    edit: &MoodEdit,
) -> Result<MoodWriteReceipt, String> {
    let started = std::time::Instant::now();
    let (develops, photos) = catalog_photos(env, paths).await?;
    let read_ms = started.elapsed().as_millis() as u64;
    let saved_at = chrono::Utc::now();
    let mut written = Vec::new();
    let mut queued = Vec::new();
    let mut skipped = 0;
    for path in paths {
        // Outside the catalog nothing can hold the develop; a photo with
        // virtual copies keeps it in their records.
        let Some(photo) = photos.get(path).filter(|photo| !photo.has_copies) else {
            skipped += 1;
            continue;
        };
        let develop = develops.get(path).filter(|develop| develop.redlnx_saved);
        let Some(develop) = develop.filter(|_| !mood_jobs::has_pending_edit(path)) else {
            queued.push((path.clone(), edit.clone()));
            continue;
        };
        let mut adjustments = develop.adjustments.clone();
        if adjustments.iso.is_none() {
            adjustments.iso = photo.iso.and_then(|iso| u32::try_from(iso).ok());
        }
        note(
            &mut adjustments,
            &env.baseline(path).0,
            photo.facts.as_ref(),
        );
        mood::edit_photo(&mut adjustments, edit, photo.facts.as_ref());
        written.push(redlnx_catalog::MoodDevelop {
            path: path.clone(),
            adjustments,
            xmp: develop.xmp_stamp,
        });
    }
    let compute_ms = started.elapsed().as_millis() as u64 - read_ms;
    env.store
        .save_native_develops(&written, saved_at)
        .await
        .map_err(|error| format!("Mood levers not saved: {error}"))?;
    super::scene_sample::offer(written.iter().map(|develop| develop.path.clone()));
    let receipt = MoodWriteReceipt {
        written: written.len(),
        queued: queued.len(),
        skipped,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    mood_jobs::enqueue(
        env,
        written.into_iter().map(|develop| develop.path).collect(),
        queued,
    );
    redlnx_common::trace_event!(
        "mood_write",
        "written={} queued={} skipped={} elapsed_ms={} read_ms={} compute_ms={}",
        receipt.written,
        receipt.queued,
        receipt.skipped,
        receipt.elapsed_ms,
        read_ms,
        compute_ms
    );
    Ok(receipt)
}

/// The develop of a photo RedLnx has not saved, as Manual opens it: the XMP
/// over the lrcat-imported develop, else that develop, else Manual's cold
/// start. Also the sidecar's stamp, the state this develop was read from.
pub fn resolve_develop(
    path: &Path,
    imported: Option<&redlnx_catalog::ImportedDevelop>,
) -> Result<(DevelopSettings, Option<redlnx_catalog::XmpStamp>), String> {
    let xmp_path = redlnx_core::files::get_xmp_path(path);
    let stamp = redlnx_catalog::XmpStamp::of(&xmp_path);
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(path);
    let mut adjustments = match redlnx_catalog::ImportedDevelop::load_sidecar(imported, &xmp_path) {
        redlnx_xmp::XmpLoadState::Parsed(adjustments) => *adjustments,
        redlnx_xmp::XmpLoadState::Absent => match imported {
            Some(develop) => develop.adjustments.clone(),
            None => super::manual_edit::cold_start_develop(path, &exif),
        },
        redlnx_xmp::XmpLoadState::Invalid(error) => {
            return Err(format!(
                "unreadable sidecar {}: {error}",
                xmp_path.display()
            ));
        }
    };
    adjustments.fill_capture_metadata_from(&exif);
    Ok((adjustments, stamp))
}
