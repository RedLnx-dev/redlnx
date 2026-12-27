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
// Apply-on-import over the bridge facade (`redlnx_engine::bridge`). The modal
// holds no apply logic: it asks for a plan over the imported photos, then
// commits it through the journaled writer every apply uses (PG journal,
// the develop's record, byte-identical undo). Heavy work runs on the blocking
// pool.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use redlnx_app::profiling_core::pack::personal::{self, PERSONAL_PACK_ID};
use redlnx_app_commands_develop::tauri_commands::{develop_preview, imported_styles};
use redlnx_common::{DevelopSettings, ImageFeatures};
use redlnx_engine::adaptive_model::work_anchors::is_hand_edit;
use redlnx_engine::adaptive_model::{choose_style, kind_scores};
use redlnx_engine::batch_commit::{
    BatchJournal, BatchReport, CommitOutcome, CommitStamp, RollbackReport, committed_adjustments,
};
use redlnx_engine::batch_plan::{
    BatchPlan, PLAN_SCHEMA_VERSION, PlanEntry, PlanGroup, PlanPhase, PlanPhotoInput, PlanSource,
    PlanWatch, TRANSLATION_SEAM_VERSION, sidecar_fingerprint_for_raw,
};
use redlnx_engine::bridge;
use redlnx_engine::job_corrections::{
    CorrectionSuggestions, JobPhoto, SUGGESTED_CORRECTIONS, suggest_corrections,
};
use redlnx_engine::predict_style::{StyleDecision, StyleVerdict};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::library::library_database_url;
use super::log_command_error;
use super::settings_paste::LibraryJournal;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportApplyPlan {
    pub plan: BatchPlan,
    pub total: usize,
    pub applied: usize,
    pub prior: usize,
    pub abstained: usize,
    pub work_anchors: u32,
}

impl From<BatchPlan> for ImportApplyPlan {
    fn from(plan: BatchPlan) -> Self {
        let numbers = bridge::numbers(&plan);
        Self {
            total: plan.entries.len(),
            applied: numbers.applied,
            prior: numbers.prior,
            abstained: numbers.abstained,
            work_anchors: numbers.work_anchors,
            plan,
        }
    }
}

/// Build the apply plan for the imported photos. Read-only until
/// `commit_import_apply`. The photo id is its library path (the journal keys
/// on it, no FK). RAW decodes for the prediction features run here, on the
/// blocking pool.
#[tauri::command]
pub async fn plan_import_apply(
    app: AppHandle,
    style_id: String,
    photos: Vec<String>,
    style_strength: Option<f32>,
    uniform: Option<bool>,
) -> Result<ImportApplyPlan, String> {
    build_plan(
        &app,
        style_id,
        photos,
        style_strength,
        HashMap::new(),
        uniform.unwrap_or(false),
        false,
    )
    .await
    .inspect_err(|error| log_command_error("plan_import_apply", error))
}

/// What the Auto's Smart option develops the photos with.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmartApplyPlan {
    #[serde(flatten)]
    pub plan: ImportApplyPlan,
    /// The trained style chosen for the job; `None` for the invisible style.
    pub style_name: Option<String>,
    /// The invisible style was planned: the Auto decides the light on top.
    pub personal: bool,
}

/// How many photos nearest in capture time tell the job's kind together with
/// the open one, and are read as the job of a plan of one photo.
const JOB_NEIGHBOURS: i64 = redlnx_engine::adaptive_model::JOB_NEIGHBOURS as i64;

/// The plan of the Auto's Smart option, at full strength: the trained style
/// that covers the photos' job, or the invisible style when none does. `None`
/// without a trained style or a stored invisible one: the Auto then develops
/// the photo without a style.
#[tauri::command]
pub async fn plan_smart_apply(
    app: AppHandle,
    photos: Vec<String>,
) -> Result<Option<SmartApplyPlan>, String> {
    // Tauri builds a command's future on the main thread (1 MB on Windows):
    // the plan's future lives on the heap.
    Box::pin(smart_plan(app, photos))
        .await
        .inspect_err(|error| log_command_error("plan_smart_apply", error))
}

async fn smart_plan(app: AppHandle, photos: Vec<String>) -> Result<Option<SmartApplyPlan>, String> {
    let Some(style) = smart_style(&app, &photos).await? else {
        return Ok(None);
    };
    let plan = plan_in_job(
        &app,
        style.id,
        photos,
        Some(style.neighbours),
        Some(style.features),
        Some(100.0),
        HashMap::new(),
        false,
        false,
    )
    .await?;
    Ok(Some(SmartApplyPlan {
        plan,
        personal: style.name.is_none(),
        style_name: style.name,
    }))
}

/// What the Smart option plans with.
struct SmartStyle {
    /// A trained style's id, or [`PERSONAL_PACK_ID`].
    id: String,
    /// The trained style's name; `None` for the invisible style.
    name: Option<String>,
    /// The neighbours of the first photo, as read for the job's kind.
    neighbours: Vec<String>,
    /// The decode long edge the job's features were read at, and the
    /// features by path.
    features: (u32, HashMap<String, ImageFeatures>),
}

/// The style the Smart option plans with. The job is the photos and the
/// neighbours of the first one ([`redlnx_catalog::Store::job_neighbours`]);
/// its kind chooses among the signatures of the packs trained on this machine
/// ([`choose_style`] over [`personal::Stored::own_packs`]: a style imported
/// from another photographer is never chosen for them), the invisible style
/// standing in when none covers it. The features it reads go to the plan; a
/// neighbour that cannot be read is left out of the job.
async fn smart_style(app: &AppHandle, photos: &[String]) -> Result<Option<SmartStyle>, String> {
    let state = app.state::<AppState>();
    let record = personal::stored(&state.style_library_path)?;
    let trained = own_trained_styles(&state, &record.own_packs)?;
    if trained.is_empty() {
        return Ok(None);
    }
    let Some(first) = photos.first() else {
        return Ok(None);
    };
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let usage = store
        .style_hand_uses()
        .await
        .map_err(|error| error.to_string())?;
    let own: Vec<String> = photos
        .iter()
        .map(|path| redlnx_catalog::canonical_path_text(path))
        .collect();
    let neighbours = store
        .job_neighbours(first, JOB_NEIGHBOURS)
        .await
        .map_err(|error| error.to_string())?;
    let mut job = photos.to_vec();
    let selected = job.len();
    job.extend(
        neighbours
            .iter()
            .filter(|path| !own.contains(path))
            .cloned(),
    );
    let runtime_settings = super::processing::config::current_runtime_settings(&state)?;
    let config = super::processing::config::build_processing_config(&runtime_settings);
    let (chosen, features) = tauri::async_runtime::spawn_blocking(move || {
        let pipeline = super::processing::processing_pipeline(config)?;
        let dimension = pipeline.feature_dimension_for_style(&trained[0]);
        let read = redlnx_engine::photo_threads::map(job.len(), |index| {
            pipeline.extract_features_for_style(Path::new(&job[index]), &trained[0])
        });
        let mut features = Vec::with_capacity(read.len());
        for (index, (path, outcome)) in job.into_iter().zip(read).enumerate() {
            match outcome {
                Ok(read) => features.push((path, read)),
                Err(error) if index < selected => return Err(error.to_string()),
                Err(error) => tracing::debug!(%path, %error, "job neighbour not read"),
            }
        }
        let kind = kind_scores(features.iter().map(|(_, read)| read.axis_scores.as_slice()));
        let chosen = choose_style(&trained, &usage, &kind)
            .map(|style| (style.id.to_string(), style.name.clone()));
        Ok((chosen, (dimension, features.into_iter().collect())))
    })
    .await
    .map_err(|error| format!("smart style task panicked: {error}"))??;
    let (id, name) = match chosen {
        Some((id, name)) => (id, Some(name)),
        None if record.profile.is_some() => (PERSONAL_PACK_ID.to_string(), None),
        None => return Ok(None),
    };
    Ok(Some(SmartStyle {
        id,
        name,
        neighbours,
        features,
    }))
}

/// The signatures with a model of the packs in `own_packs` (the packs trained
/// on this machine): the styles [`choose_style`] chooses among.
pub(crate) fn own_trained_styles(
    state: &AppState,
    own_packs: &[String],
) -> Result<Vec<redlnx_common::StyleProfile>, String> {
    let library = state.style_library.lock().map_err(|e| e.to_string())?;
    Ok(library
        .all_profiles()
        .into_iter()
        .filter(|style| style.is_pack_default && style.adaptive_model.is_some())
        .filter(|style| {
            style
                .pack_id
                .as_ref()
                .is_some_and(|pack_id| own_packs.contains(pack_id))
        })
        .cloned()
        .collect())
}

/// Stop the running plan between photos; it returns an error and writes nothing.
#[tauri::command]
pub fn cancel_import_apply() {
    PLAN_CANCEL.store(true, Ordering::Relaxed);
}

/// Raised by `cancel_import_apply`, lowered when a plan starts.
static PLAN_CANCEL: AtomicBool = AtomicBool::new(false);
const PLAN_PROGRESS_EVENT: &str = "import-apply-progress";
const PLAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Clone, Serialize)]
struct PlanProgress {
    /// `reading`, `white`, `predicting`, `balancing` (the plan's passes) or
    /// `writing` (the commit); `completed` counts the phase's photos.
    phase: &'static str,
    completed: usize,
    total: usize,
    current: String,
}

/// Reports the photos of an apply on `import-apply-progress`, at most every
/// [`PLAN_PROGRESS_INTERVAL`] and on a phase's last photo; the count starts
/// again with each phase.
struct ApplyProgress {
    app: AppHandle,
    state: Mutex<(&'static str, usize, Option<Instant>)>,
}

impl ApplyProgress {
    fn new(app: &AppHandle) -> Self {
        Self {
            app: app.clone(),
            state: Mutex::new(("", 0, None)),
        }
    }

    fn photo(&self, phase: &'static str, total: usize, path: &Path) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.0 != phase {
            *state = (phase, 0, None);
        }
        state.1 += 1;
        let recent = state
            .2
            .is_some_and(|last| last.elapsed() < PLAN_PROGRESS_INTERVAL);
        if recent && state.1 < total {
            return;
        }
        state.2 = Some(Instant::now());
        let payload = PlanProgress {
            phase,
            completed: state.1,
            total,
            current: path.to_string_lossy().into_owned(),
        };
        let _ = self.app.emit(PLAN_PROGRESS_EVENT, payload);
    }
}

/// The plan of `style_id` over `photos`; [`PERSONAL_PACK_ID`] plans the stored
/// invisible style, and an imported preset's id puts its settings on each photo
/// ([`plan_imported`]). A photo in `bases` is predicted from that develop; the
/// others from the develop they have ([`develop_of`]). A plan of one photo
/// reads its job ([`redlnx_catalog::Store::job_neighbours`], each neighbour
/// with the develop it has) as context: the photo follows the neighbours
/// edited by hand, and none of them is planned or written. Without a catalog
/// open a photo has no job, and no develop but its sidecar. `uniform_set`
/// levels each event group by set-match before the style. Each photo read is
/// reported on `import-apply-progress`, at most every 150 ms. A `preview` plan
/// is silent: the cancel flag and the progress belong to the plan the user is
/// watching. The scene scores of the photos the plan read are kept in the
/// catalog ([`redlnx_catalog::Store::save_axis_scores`]).
pub async fn build_plan(
    app: &AppHandle,
    style_id: String,
    photos: Vec<String>,
    style_strength: Option<f32>,
    bases: HashMap<String, DevelopSettings>,
    uniform_set: bool,
    preview: bool,
) -> Result<ImportApplyPlan, String> {
    // A command's future is built on the main thread's stack: the plan's own
    // lives on the heap.
    Box::pin(plan_in_job(
        app,
        style_id,
        photos,
        None,
        None,
        style_strength,
        bases,
        uniform_set,
        preview,
    ))
    .await
}

/// The develop a photo has, read as the Mood reads it
/// ([`super::mood_style::current_develop`]). `None` for a photo with neither a
/// develop in the catalog nor a sidecar: it has none, and the style predicts
/// it as a photo never developed, not from the editor's cold start. `None`
/// too when its sidecar cannot be read.
fn develop_of(
    raw_path: &Path,
    imported: Option<&redlnx_catalog::ImportedDevelop>,
) -> Option<DevelopSettings> {
    if imported.is_none() && !redlnx_core::files::get_xmp_path(raw_path).is_file() {
        return None;
    }
    super::mood_style::current_develop(raw_path, imported)
        .ok()
        .map(|(adjustments, _)| adjustments)
}

/// The `photos` that already have adjustments, in their order: the develop
/// each opens on, as a plan reads it ([`develop_of`]), that applying a style
/// would change ([`overwrites`]). The applies over many photos say it before
/// the click, since the style starts every photo over.
#[tauri::command]
pub async fn adjusted_photos(photos: Vec<String>) -> Result<Vec<String>, String> {
    adjusted(photos)
        .await
        .inspect_err(|error| log_command_error("adjusted_photos", error))
}

async fn adjusted(photos: Vec<String>) -> Result<Vec<String>, String> {
    let develops = match redlnx_app::catalog_dir::root() {
        Some(_) => {
            let paths: Vec<String> = photos
                .iter()
                .map(|path| redlnx_catalog::canonical_path_text(path))
                .collect();
            redlnx_catalog::Store::new(super::library::library_pool().await?)
                .imported_master_develop_for_paths(&paths)
                .await
                .map_err(|error| error.to_string())?
        }
        None => HashMap::new(),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let adjusted = redlnx_engine::photo_threads::map(photos.len(), |index| {
            let path = Path::new(&photos[index]);
            let imported = develops.get(&redlnx_catalog::canonical_path_text(&photos[index]));
            develop_of(path, imported).is_some_and(|develop| overwrites(path, &develop))
        });
        Ok(photos
            .into_iter()
            .zip(adjusted)
            .filter_map(|(path, adjusted)| adjusted.then_some(path))
            .collect())
    })
    .await
    .map_err(|error| format!("adjusted photos task panicked: {error}"))?
}

/// Whether applying a style would take something off `develop`: it sets
/// another look ([`redlnx_catalog::same_develop`], the record of machine
/// writes aside) than the develop started over on the photo's cold start in
/// the Develop ([`redlnx_engine::settings_paste::reset_develop`]), so a
/// develop holding only what is the photo's own, or nothing past that cold
/// start, has nothing to lose. A develop that cannot be started over is one
/// the plan leaves as it is.
pub fn overwrites(raw_path: &Path, develop: &DevelopSettings) -> bool {
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(raw_path);
    let cold_start = redlnx_app_commands_develop::tauri_commands::manual_edit::cold_start_develop(
        raw_path, &exif,
    );
    let Ok(reset) = redlnx_engine::settings_paste::reset_develop(develop, &cold_start) else {
        return false;
    };
    !redlnx_catalog::same_develop(&develop.render_view(), &reset.render_view())
}

/// The photos of the job `scope` declares that the photographer is asked to
/// correct by hand, `count` of them ([`SUGGESTED_CORRECTIONS`] when `None`),
/// each saying whether it is corrected already ([`suggest_corrections`]). A
/// photo is corrected when the develop it opens on, read as a plan reads it
/// ([`develop_of`]) but without the EXIF, which fills no lever, shows the hand
/// the job's anchors read ([`is_hand_edit`]): no photo file is opened, only
/// the sidecars of the photos not saved in RedLnx.
#[tauri::command]
pub async fn job_correction_suggestions(
    scope: redlnx_catalog::JobScope,
    count: Option<usize>,
) -> Result<CorrectionSuggestions, String> {
    correction_suggestions(scope, count.unwrap_or(SUGGESTED_CORRECTIONS))
        .await
        .inspect_err(|error| log_command_error("job_correction_suggestions", error))
}

async fn correction_suggestions(
    scope: redlnx_catalog::JobScope,
    count: usize,
) -> Result<CorrectionSuggestions, String> {
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let photos = store
        .job_photos(&scope)
        .await
        .map_err(|error| error.to_string())?;
    let paths: Vec<String> = photos.iter().map(|photo| photo.path.clone()).collect();
    let develops = store
        .imported_master_develop_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let corrected = redlnx_engine::photo_threads::map(photos.len(), |index| {
            let path = Path::new(&photos[index].path);
            let imported = develops.get(&photos[index].path);
            // As `develop_of`: a photo with neither a catalog develop nor a
            // sidecar has none, and an unreadable sidecar gives none.
            (imported.is_some() || redlnx_core::files::get_xmp_path(path).is_file())
                && super::settings_paste::photo_settings(path, imported.cloned())
                    .is_ok_and(|develop| is_hand_edit(&develop))
        });
        let job: Vec<JobPhoto<'_>> = photos
            .iter()
            .zip(corrected)
            .map(|(photo, corrected)| JobPhoto {
                path: &photo.path,
                folder: &photo.folder,
                capture: photo.capture_ts,
                corrected,
            })
            .collect();
        suggest_corrections(&job, count)
    })
    .await
    .map_err(|error| format!("correction suggestions task panicked: {error}"))
}

/// [`build_plan`] for a caller that read the neighbours of its one photo
/// already (`neighbours`); `None` reads them here. The `features` it read
/// of the job (the decode long edge, and the features by path) serve the plan
/// when its style reads them at that size.
#[allow(clippy::too_many_arguments)] // `build_plan`'s own, plus the job its other caller read
async fn plan_in_job(
    app: &AppHandle,
    style_id: String,
    photos: Vec<String>,
    neighbours: Option<Vec<String>>,
    features: Option<(u32, HashMap<String, ImageFeatures>)>,
    style_strength: Option<f32>,
    bases: HashMap<String, DevelopSettings>,
    uniform_set: bool,
    preview: bool,
) -> Result<ImportApplyPlan, String> {
    if photos.is_empty() {
        return Err("no imported photos to apply to".to_string());
    }
    let store = match redlnx_app::catalog_dir::root() {
        Some(_) => Some(redlnx_catalog::Store::new(
            super::library::library_pool().await?,
        )),
        None => None,
    };
    let neighbours = match (photos.as_slice(), neighbours, &store) {
        ([_], Some(read), _) => read,
        ([photo], None, Some(store)) => store
            .job_neighbours(photo, JOB_NEIGHBOURS)
            .await
            .map_err(|error| error.to_string())?,
        _ => Vec::new(),
    };
    let develops = match &store {
        Some(store) => {
            let paths: Vec<String> = photos
                .iter()
                .filter(|path| !bases.contains_key(*path))
                .chain(&neighbours)
                .map(|path| redlnx_catalog::canonical_path_text(path))
                .collect();
            store
                .imported_master_develop_for_paths(&paths)
                .await
                .map_err(|error| error.to_string())?
        }
        None => HashMap::new(),
    };
    let state = app.state::<AppState>();
    let (style, style_family) = if style_id == PERSONAL_PACK_ID {
        let style = personal::load(&state.style_library_path)?.ok_or("Style not found")?;
        (style.clone(), vec![style])
    } else {
        let style_uuid = uuid::Uuid::parse_str(&style_id).map_err(|_| "Invalid style ID")?;
        let found = {
            let library = state.style_library.lock().map_err(|e| e.to_string())?;
            library.get_profile(style_uuid).cloned().map(|style| {
                let family = if style.is_pack_default {
                    library
                        .profile_family(style_uuid)
                        .into_iter()
                        .cloned()
                        .collect()
                } else {
                    vec![style.clone()]
                };
                (style, family)
            })
        };
        match found {
            Some(found) => found,
            None => {
                let preset = imported_styles::fixed_preset(&state.style_library_path, style_uuid)?
                    .ok_or("Style not found")?;
                if uniform_set {
                    return Err(format!(
                        "Imported style '{}' cannot balance the photos first",
                        preset.0.name
                    ));
                }
                return plan_imported(
                    app,
                    preset,
                    photos,
                    style_strength,
                    bases,
                    develops,
                    preview,
                )
                .await;
            }
        }
    };
    let runtime_settings = super::processing::config::current_runtime_settings(&state)?;
    let mut config = super::processing::config::build_processing_config(&runtime_settings);
    super::processing::config::apply_style_strength(&mut config, style_strength);
    config.wb_policy = super::processing::config::style_wb_policy(&style_family);
    config.learned = redlnx_app::profiling_core::pack::learned::in_force(
        &state.style_library,
        &state.style_library_path,
        &style,
    )?;
    // The photo open in the Develop is decoded already: its frame, as decoded
    // without a DCP or a model plane, spares the plan a second RAW decode.
    let open_frame = state
        .manual_edit
        .0
        .lock()
        .map_err(|_| "manual-edit session lock poisoned")?
        .as_ref()
        .filter(|session| {
            session.active_dcp_path.is_none()
                && session.frame.bayer_model_source().is_none()
                && photos
                    .iter()
                    .any(|path| Path::new(path) == session.photo_path)
        })
        .map(|session| (session.photo_path.clone(), session.frame.clone()));
    let app = app.clone();
    if !preview {
        PLAN_CANCEL.store(false, Ordering::Relaxed);
    }

    // The style processing the user waits on: the Governor's foreground grant,
    // held for the whole plan. A preview plan of one photo runs beside.
    let quota = if preview {
        None
    } else {
        Some(
            redlnx_app::governor::governor()
                .acquire(redlnx_app::governor::JobKind::Processing)
                .await,
        )
    };
    let (plan, scores) = tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let mut pipeline = super::processing::processing_pipeline(config)?;
        if let Some((path, frame)) = open_frame {
            pipeline = pipeline.with_open_frame(path, frame);
        }
        let input = |path: &String| {
            let raw_path = PathBuf::from(path);
            let base = bases.get(path).cloned().or_else(|| {
                let imported = develops.get(&redlnx_catalog::canonical_path_text(path));
                develop_of(&raw_path, imported)
            });
            PlanPhotoInput {
                id: path.clone(),
                raw_path,
                folder: None,
                capture_ts: None,
                features: None,
                base,
            }
        };
        // A develop not saved here reads its sidecar and the file's EXIF:
        // one photo thread each, as for the features read next. Built-in
        // Auto-preset styles read no job context.
        let job: Vec<&String> = if style.uses_auto_preset() {
            photos.iter().collect()
        } else {
            photos.iter().chain(&neighbours).collect()
        };
        let mut inputs = redlnx_engine::photo_threads::map(job.len(), |index| input(job[index]));
        if let Some((dimension, mut read)) = features
            && dimension == pipeline.feature_dimension_for_style(&style)
        {
            for input in &mut inputs {
                input.features = read.remove(&input.id);
            }
        }
        let context = inputs.split_off(photos.len());
        let progress = ApplyProgress::new(&app);
        let on_photo = |phase: PlanPhase, total: usize, path: &Path| {
            let phase = match phase {
                PlanPhase::Reading => "reading",
                PlanPhase::White => "white",
                PlanPhase::Predicting => "predicting",
                PlanPhase::Balancing => "balancing",
            };
            progress.photo(phase, total, path);
        };
        // The set-match pre-stage decodes the RAWs: as many side by side as the
        // grant and the RAM render part hold, each holding its memory there.
        let caps = [Some(redlnx_engine::set_match::stats_tap::TAP_BASE_DIM)];
        let threads = quota.as_ref().map_or(1, |quota| {
            redlnx_app::export_budget::plan(&photos, &caps, quota.decode_workers).workers
        });
        let admit = |path: &Path| {
            redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                .acquire(
                    redlnx_app::export_budget::estimate_photo(path, &caps).unwrap_or(0),
                    || PLAN_CANCEL.load(Ordering::Relaxed),
                )
        };
        let watch = PlanWatch {
            cancel: &PLAN_CANCEL,
            on_photo: &on_photo,
            decode: redlnx_engine::photo_threads::DecodeAdmission {
                threads,
                admit: &admit,
            },
        };
        let watch = (!preview).then_some(&watch);
        let (plan, job_features) = bridge::plan_batch_with_uniform(
            &pipeline,
            &style,
            &inputs,
            &context,
            uniform_set,
            watch,
        )
        .ok_or_else(|| "cancelled".to_string())?;
        let scores: Vec<_> = job_features
            .into_iter()
            .filter(|(_, features)| !features.axis_scores.is_empty())
            .map(|(path, features)| (path, features.axis_scores))
            .collect();
        // The plan is where the style runs; its photos count once committed.
        if !preview {
            crate::user_profile::record_processed_batch_detached(
                0,
                crate::user_profile::seconds_from_millis(started.elapsed().as_millis()),
            );
        }
        Ok::<_, String>((ImportApplyPlan::from(plan), scores))
    })
    .await
    .map_err(|error| format!("plan task panicked: {error}"))??;
    if let Some(store) = &store
        && let Err(error) = store.save_axis_scores(&scores).await
    {
        tracing::warn!(%error, "scene scores of the planned job not kept in the catalog");
    }
    Ok(plan)
}

/// The plan of an imported preset: each photo's develop, as Manual opens it
/// ([`super::mood_style::current_develop`]) or from `bases`, with the preset put
/// on as the Develop puts it ([`imported_styles::preset_onto`]) at the same
/// strength. A photo whose develop cannot be read abstains.
async fn plan_imported(
    app: &AppHandle,
    (manifest, preset): (redlnx_catalog::StyleManifest, DevelopSettings),
    photos: Vec<String>,
    style_strength: Option<f32>,
    bases: HashMap<String, DevelopSettings>,
    develops: HashMap<String, redlnx_catalog::ImportedDevelop>,
    preview: bool,
) -> Result<ImportApplyPlan, String> {
    let progress = (!preview).then(|| ApplyProgress::new(app));
    let quota = if preview {
        None
    } else {
        PLAN_CANCEL.store(false, Ordering::Relaxed);
        Some(
            redlnx_app::governor::governor()
                .acquire(redlnx_app::governor::JobKind::Processing)
                .await,
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _quota = quota;
        let entry = |path: &String| {
            if !preview && PLAN_CANCEL.load(Ordering::Relaxed) {
                return Err("cancelled".to_string());
            }
            let raw_path = Path::new(path);
            // Before the develop is read: a sidecar written meanwhile is stale.
            let sidecar_fingerprint = sidecar_fingerprint_for_raw(raw_path);
            let current = match bases.get(path) {
                Some(base) => Ok(base.clone()),
                None => {
                    let imported = develops.get(&redlnx_catalog::canonical_path_text(path));
                    super::mood_style::current_develop(raw_path, imported)
                        .map(|(adjustments, _)| adjustments)
                }
            };
            let (adjustments, confidence, decision) = match current {
                Ok(current) => (
                    imported_styles::preset_onto(
                        &manifest,
                        preset.clone(),
                        Some(current),
                        style_strength,
                    )?,
                    1.0,
                    StyleDecision::Apply,
                ),
                Err(reason) => (
                    DevelopSettings::default(),
                    0.0,
                    StyleDecision::Abstain { reason },
                ),
            };
            if let Some(progress) = &progress {
                progress.photo("reading", photos.len(), raw_path);
            }
            Ok(PlanEntry {
                photo: path.clone(),
                raw_path: path.clone(),
                verdict: StyleVerdict {
                    adjustments,
                    confidence,
                    decision,
                    shift: Default::default(),
                    light: None,
                },
                sidecar_fingerprint,
                group: "preset".to_string(),
            })
        };
        let entries =
            redlnx_engine::photo_threads::map(photos.len(), |index| entry(&photos[index]))
                .into_iter()
                .collect::<Result<Vec<_>, String>>()?;
        let preset_bytes = serde_json::to_vec(&preset).map_err(|error| error.to_string())?;
        let mut plan = BatchPlan {
            schema_version: PLAN_SCHEMA_VERSION,
            source: PlanSource::FixedPreset,
            pack_id: manifest.id.to_string(),
            pack_hash: redlnx_core::content_identity::fingerprint_bytes_tagged(&preset_bytes),
            model_id: manifest.id.to_string(),
            seam_version: TRANSLATION_SEAM_VERSION.to_string(),
            entries,
            groups: Vec::new(),
            work_anchors: 0,
        };
        let (applied, prior, abstained) = plan.decision_counts();
        plan.groups.push(PlanGroup {
            id: "preset".to_string(),
            folders: Vec::new(),
            photos,
            applied,
            prior,
            abstained,
        });
        Ok(plan.into())
    })
    .await
    .map_err(|error| format!("imported style plan task panicked: {error}"))?
}

/// Record what the style predicted for the photo Develop just applied it to;
/// `smart` when the Auto's Smart option chose the style.
#[tauri::command]
pub async fn record_style_prediction(plan: BatchPlan, smart: bool) -> Result<(), String> {
    let developed = plan
        .entries
        .iter()
        .map(|entry| (entry.raw_path.clone(), entry.verdict.adjustments.clone()))
        .collect();
    record_predictions(&plan, &developed, smart)
        .await
        .inspect_err(|error| log_command_error("record_style_prediction", error))
}

/// Journal what a style predicted for photos no batch wrote (Develop, Smart).
/// Whose the levers are is on the develop's own record. `developed` is the develop saved per RAW path; a photo
/// without one, or abstained, is skipped. `smart` journals a style the Auto
/// chose apart from the ones the photographer chose. A fixed preset predicts
/// nothing: none is journaled.
pub(crate) async fn record_predictions(
    plan: &BatchPlan,
    developed: &HashMap<String, redlnx_common::DevelopSettings>,
    smart: bool,
) -> Result<(), String> {
    use redlnx_catalog::batch_journal::{BatchJournalRow, JournalStatus, prediction_batch_id};
    if plan.source == PlanSource::FixedPreset {
        return Ok(());
    }
    let store = redlnx_catalog::Store::new(super::library::library_pool().await?);
    let ts = chrono::Utc::now().to_rfc3339();
    for entry in &plan.entries {
        if matches!(
            entry.verdict.decision,
            redlnx_engine::predict_style::StyleDecision::Abstain { .. }
        ) {
            continue;
        }
        let Some(adjustments) = developed.get(&entry.raw_path) else {
            continue;
        };
        let provenance = plan.applied_by(entry, prediction_batch_id(smart), &ts);
        let row = BatchJournalRow {
            batch_id: provenance.batch_id,
            asset_id: entry.raw_path.clone(),
            xmp_path: redlnx_xmp::writable_sidecar_path(std::path::Path::new(&entry.raw_path))
                .to_string_lossy()
                .into_owned(),
            prior_xmp: None,
            prior_state: None,
            applied_state: serde_json::to_value(adjustments).map_err(|e| e.to_string())?,
            pack_id: provenance.pack_id,
            pack_hash: provenance.pack_hash,
            model_id: provenance.model_id,
            seam_version: provenance.seam_version,
            confidence: provenance.confidence,
            ts: provenance.ts,
            status: JournalStatus::Committed,
            rolled_back_at: None,
        };
        store
            .journal_record_prediction(&row, smart)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Commit the confirmed plan: journal, marker, sidecar writes.
#[tauri::command]
pub async fn commit_import_apply(app: AppHandle, plan: BatchPlan) -> Result<BatchReport, String> {
    commit(&app, plan)
        .await
        .inspect_err(|error| log_command_error("commit_import_apply", error))
}

async fn commit(app: &AppHandle, plan: BatchPlan) -> Result<BatchReport, String> {
    let url = library_database_url().await?;
    let progress = ApplyProgress::new(app);
    let (mut report, plan) = tauri::async_runtime::spawn_blocking(move || {
        let started = std::time::Instant::now();
        let mut journal = LibraryJournal::connect(&url)?;
        let total = plan.entries.len();
        let report = bridge::commit(&plan, &mut journal, &mut |path| {
            progress.photo("writing", total, path)
        });
        // A photo whose develop an earlier batch wrote is not counted again.
        let first_develops = report
            .photos
            .iter()
            .filter(|photo| {
                matches!(photo.outcome, CommitOutcome::Applied) && photo.overlapped_batch.is_none()
            })
            .count();
        crate::user_profile::record_processed_batch_detached(
            first_develops as u64,
            crate::user_profile::seconds_from_millis(started.elapsed().as_millis()),
        );
        Ok::<_, String>((report, plan))
    })
    .await
    .map_err(|error| format!("commit task panicked: {error}"))??;
    // The plan's photo id is its library path. The report holds one photo
    // per plan entry, in plan order.
    let stamp = CommitStamp {
        batch_id: report.batch_id.clone(),
        ts: report.ts.clone(),
    };
    let written: Vec<_> = report
        .photos
        .iter()
        .zip(&plan.entries)
        .filter(|(photo, _)| photo.outcome == CommitOutcome::Applied)
        .map(|(photo, entry)| {
            (
                photo.photo.clone(),
                PathBuf::from(&photo.xmp_path),
                Some(committed_adjustments(&plan, entry, &stamp)),
            )
        })
        .collect();
    if let Err(error) = sidecar_store()
        .await?
        .take_batch_develops(written, chrono::Utc::now())
        .await
    {
        tracing::warn!(%error, "batch apply written to the XMP, not to the catalog develop");
        report
            .warnings
            .push(format!("catalog develop not updated: {error}"));
    }
    Ok(report)
}

/// Converge the batches a crash left with `pending` rows, whose undo stays
/// closed until then. Started once by the warmup and never awaited; a batch
/// that fails is logged and skipped. Dedup and GPX batches are left out: their
/// writes carry no batch marker to compare.
pub(crate) fn resume_pending_batches() {
    tauri::async_runtime::spawn(async {
        if let Err(error) = resume_pending().await {
            tracing::warn!(%error, "pending batches not resumed");
        }
    });
}

async fn resume_pending() -> Result<(), String> {
    let except = [
        redlnx_engine::dedup_merge::DEDUP_PACK_ID.to_string(),
        redlnx_catalog::geotag::GEOTAG_PACK_ID.to_string(),
    ];
    let batches = redlnx_catalog::Store::new(super::library::library_pool().await?)
        .journal_pending_batch_ids(&except)
        .await
        .map_err(|error| error.to_string())?;
    if batches.is_empty() {
        return Ok(());
    }
    let url = library_database_url().await?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut journal = LibraryJournal::connect(&url)?;
        for batch_id in batches {
            match bridge::resume(&mut journal, &batch_id) {
                Ok(report) => tracing::info!(
                    batch_id,
                    finalized = report.finalized,
                    aborted = report.aborted,
                    "pending batch resumed"
                ),
                Err(error) => tracing::warn!(batch_id, %error, "pending batch not resumed"),
            }
        }
        Ok(())
    })
    .await
    .map_err(|error| format!("resume task panicked: {error}"))?
}

async fn sidecar_store() -> Result<redlnx_catalog::Store, String> {
    Ok(
        redlnx_catalog::Store::new(super::library::library_pool().await?)
            .with_collateral_placement(redlnx_app::collateral::saved_placement()),
    )
}

/// Undo an applied batch (bridge S6 door): restore every journaled prior
/// sidecar byte-identically. Whole batch — the post-import undo affordance.
#[tauri::command]
pub async fn undo_import_apply(batch_id: String) -> Result<RollbackReport, String> {
    undo(batch_id)
        .await
        .inspect_err(|error| log_command_error("undo_import_apply", error))
}

async fn undo(batch_id: String) -> Result<RollbackReport, String> {
    let url = library_database_url().await?;
    let (mut report, restored, turned) = tauri::async_runtime::spawn_blocking(move || {
        let mut journal = LibraryJournal::connect(&url)?;
        // The photos whose film a paste inverted: their thumbnails show it.
        let mut turned: Vec<uuid::Uuid> = Vec::new();
        let sidecars: HashMap<String, PathBuf> = journal
            .entries(&batch_id)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|entry| {
                if inversion(entry.prior_state.as_ref()) != inversion(Some(&entry.applied_state)) {
                    turned.extend(entry.asset_id.parse::<uuid::Uuid>());
                }
                (entry.asset_id, entry.xmp_path)
            })
            .collect();
        let report =
            bridge::rollback(&mut journal, &batch_id, None).map_err(|error| error.to_string())?;
        let restored: Vec<(String, PathBuf)> = report
            .photos
            .iter()
            .filter(|photo| photo.skip.is_none())
            .filter_map(|photo| Some((photo.photo.clone(), sidecars.get(&photo.photo)?.clone())))
            .collect();
        Ok::<_, String>((report, restored, turned))
    })
    .await
    .map_err(|error| format!("rollback task panicked: {error}"))??;
    let store = sidecar_store().await?;
    if let Err(error) = store
        .take_restored_sidecars(&restored, chrono::Utc::now())
        .await
    {
        tracing::warn!(%error, "undo restored the XMP, not the catalog develop");
        report
            .warnings
            .push(format!("catalog develop not restored: {error}"));
    }
    let mut stale = Vec::new();
    for asset in turned {
        if let Ok(Some(path)) = store.primary_path(asset).await {
            stale.push((path, None));
        }
    }
    develop_preview::refresh_rewritten(stale);
    Ok(report)
}

/// The film negative a journaled develop shows, `None` when it inverts nothing.
fn inversion(develop: Option<&serde_json::Value>) -> Option<&serde_json::Value> {
    let film = develop?.get("film_negative")?;
    (film["enabled"] == true).then_some(film)
}
