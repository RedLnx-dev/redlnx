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

//! A style that learns from the photographer's corrections. The scheduler's
//! turn, not idle-gated and at most once a minute, reads the develops each
//! style trained on this machine wrote and the photographer saved since, and
//! learns its correction (`redlnx_engine::learned_correction`), kept beside
//! the style (`profiling_core::pack::learned`). It reads no photo and takes
//! no device. The Personal Base (`personal`) learns the same way, from the
//! develops it wrote and from the tone the Auto decided on the photos of an
//! Auto click. The commands show the learned correction, reset it whole or
//! lever by lever, lock it, and take a pack in or out of Auto smart.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use redlnx_app::governor::{JobKind, governor};
use redlnx_app::profiling_core::pack::learned::{self, Learning};
use redlnx_app::profiling_core::pack::personal::{self, PERSONAL_PACK_ID};
use redlnx_app::profiling_core::pack::versions;
use redlnx_catalog::{NativeDevelopEnvelope, Store};
use redlnx_common::{LearnedCorrection, StyleProfile};
use redlnx_engine::learned_correction::{WrittenPhoto, learn, reads};
use serde::Serialize;
use tauri::{Emitter, Manager, State};

use super::log_command_error;
use crate::logging::log_error;
use crate::state::AppState;

/// The shortest time between two readings of the develops.
const LEARN_INTERVAL: Duration = Duration::from_secs(60);

/// When the develops were last read.
static LAST_RUN: Mutex<Option<Instant>> = Mutex::new(None);

/// Emitted when the scheduler's turn changed what a pack learned, or from how
/// many photos and jobs; the commands emit nothing.
pub const STYLE_LEARNING_CHANGED_EVENT: &str = "style-learning-changed";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LearningChanged {
    pack_id: String,
}

/// A pack that learns now, as its signature stands.
struct LearningPack {
    pack_id: String,
    /// `training_info.training_date` of the signature.
    fitted_at: String,
    fit: DateTime<Utc>,
    /// The ids of its styles: signature, collections, black-and-white look.
    styles: Vec<String>,
}

/// The packs trained on this machine that learn now
/// ([`learned::learning_signatures`]), and the Personal Base when one is
/// stored: kept beside the library, it is its own signature.
fn learning_packs(state: &AppState) -> Result<Vec<LearningPack>, String> {
    let stored = personal::stored(&state.style_library_path)?;
    let library = state.style_library.lock().map_err(|e| e.to_string())?;
    let profiles: Vec<&StyleProfile> = library
        .all_profiles()
        .into_iter()
        .chain(stored.profile.as_ref())
        .collect();
    Ok(learned::learning_signatures(&library, &stored.own_packs)
        .into_iter()
        .chain(stored.profile.as_ref())
        .filter_map(|signature| {
            let pack_id = signature.pack_id.clone()?;
            let Some(fit) = versions::signature_fitted_at([signature]) else {
                log_error(format!("pack {pack_id}: its signature has no fit date"));
                return None;
            };
            Some(LearningPack {
                styles: profiles
                    .iter()
                    .filter(|profile| profile.pack_id.as_deref() == Some(pack_id.as_str()))
                    .map(|profile| profile.id.to_string())
                    .collect(),
                fitted_at: signature.training_info.training_date.clone(),
                fit: fit.with_timezone(&Utc),
                pack_id,
            })
        })
        .collect())
}

/// The scheduler's turn: each pack that learns, when a develop of its photos
/// was saved since the last reading, learns again from every develop saved
/// over its fit, and [`STYLE_LEARNING_CHANGED_EVENT`] tells when that changed
/// what it learned. A pack that fails is logged and the next one learns.
/// Skipped while a training or the refit holds the run
/// exclusivity: the styles change under it.
pub(crate) async fn learning_tick(app: &tauri::AppHandle) -> Result<(), String> {
    let due = LAST_RUN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_none_or(|at| at.elapsed() >= LEARN_INTERVAL);
    let state = app.state::<AppState>();
    if !due || state.profiling_in_progress.load(Ordering::Relaxed) {
        return Ok(());
    }
    let Some(pool) = super::library::library_pool_if_open() else {
        return Ok(());
    };
    *LAST_RUN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    // A CPU pass on the background share: no device token.
    let _quota = governor().acquire(JobKind::StyleRefit).await;
    let store = Store::new(pool);
    for pack in learning_packs(&state)? {
        let pack_id = pack.pack_id.clone();
        match learn_pack(&state, &store, pack).await {
            Ok(false) => {}
            Ok(true) => {
                if let Err(error) =
                    app.emit(STYLE_LEARNING_CHANGED_EVENT, LearningChanged { pack_id })
                {
                    log_error(format!(
                        "{STYLE_LEARNING_CHANGED_EVENT} not emitted: {error}"
                    ));
                }
            }
            Err(error) => log_error(format!("pack {pack_id}: not learned: {error}")),
        }
    }
    Ok(())
}

/// Learn the pack's correction again from the develops saved over its fit
/// and since the photographer last reset it, unless none was saved since the
/// last reading over this fit; whether the correction, or how many photos and
/// jobs it was learned from, changed. A reset, a restore
/// (`style_versions::restore_style_version`) or a lock while the develops are
/// read wins.
/// The Personal Base reads the develops of the Auto's clicks too.
async fn learn_pack(state: &AppState, store: &Store, pack: LearningPack) -> Result<bool, String> {
    let stored = learned::load(&state.style_library_path)?
        .remove(&pack.pack_id)
        .unwrap_or_default();
    let auto = pack.pack_id == PERSONAL_PACK_ID;
    // Its edit of now: the Auto's writes alone are read with it (`learn`).
    let personal_edit = if auto {
        personal::load(&state.style_library_path)?.and_then(|style| style.photographer_edit)
    } else {
        None
    };
    let saved = store
        .style_develops_saved(&pack.pack_id, auto)
        .await
        .map_err(|error| error.to_string())?;
    if stored.fitted_at.as_deref() == Some(pack.fitted_at.as_str()) && stored.saved == saved {
        return Ok(false);
    }
    let since = stored
        .cleared_at
        .map_or(pack.fit, |cleared| cleared.max(pack.fit));
    let rows = store
        .style_develops_since(&pack.pack_id, auto, since)
        .await
        .map_err(|error| error.to_string())?;
    let read = rows.len();
    let develops: Vec<_> = rows
        .into_iter()
        .filter_map(|row| Some((NativeDevelopEnvelope::from_value(row.adjustments)?, row.job)))
        .collect();
    if develops.len() < read {
        log_error(format!(
            "pack {}: {} develops saved in RedLnx not read",
            pack.pack_id,
            read - develops.len()
        ));
    }
    let photos: Vec<WrittenPhoto<'_>> = develops
        .iter()
        .map(|(envelope, job)| WrittenPhoto {
            develop: &envelope.adjustments,
            job,
            saved: envelope.saved_at,
        })
        .collect();
    let styles: BTreeMap<String, LearnedCorrection> = pack
        .styles
        .iter()
        .map(|id| {
            let correction = learn(
                &pack.pack_id,
                id,
                auto,
                personal_edit.as_ref(),
                &photos,
                &stored.lever_resets,
            );
            (id.clone(), correction)
        })
        .filter(|(_, correction)| *correction != LearnedCorrection::default())
        .collect();
    let learned_from: Vec<&WrittenPhoto<'_>> = photos
        .iter()
        .filter(|photo| {
            pack.styles
                .iter()
                .any(|id| reads(photo, &pack.pack_id, id, auto))
        })
        .collect();
    let counts = (
        learned_from.len() as u32,
        learned_from
            .iter()
            .map(|photo| photo.job)
            .collect::<HashSet<_>>()
            .len() as u32,
    );
    // A restore writes the library, then the learned file; a lock writes the
    // library alone. Under the library lock, held to the write, a pack whose
    // fit changed since it was read, one locked since, or one whose entry
    // changed is left as it is now.
    let library = state.style_library.lock().map_err(|e| e.to_string())?;
    if learned::signature(&library, &pack.pack_id).is_some_and(|signature| {
        signature.training_info.training_date != pack.fitted_at || signature.learning_locked
    }) {
        return Ok(false);
    }
    let mut changed = false;
    learned::update(&state.style_library_path, |packs| {
        let entry = packs.entry(pack.pack_id).or_default();
        if *entry != stored {
            return;
        }
        entry.fitted_at = Some(pack.fitted_at);
        entry.saved = saved;
        if (entry.photos, entry.jobs) != counts {
            (entry.photos, entry.jobs) = counts;
            changed = true;
        }
        if entry.styles != styles {
            entry.styles = styles;
            entry.updated_at = Some(Utc::now());
            changed = true;
        }
    })?;
    Ok(changed)
}

/// What a pack's styles learned from the photographer's corrections.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleLearning {
    pub pack_id: String,
    /// How the pack learns.
    pub learning: Learning,
    /// When the learned correction last changed over the pack's fit.
    pub updated_at: Option<String>,
    /// When the photographer last cleared it.
    pub cleared_at: Option<String>,
    /// The styles with a correction learned over the pack's fit.
    pub styles: Vec<LearnedStyle>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnedStyle {
    pub style_id: String,
    pub name: String,
    /// Lever by lever, applied and waiting, colour and black-and-white apart.
    pub correction: LearnedCorrection,
}

/// A pack that learns, as its signature stands.
struct PackFit {
    learning: Learning,
    /// `training_info.training_date` of the signature.
    fitted_at: String,
    /// Its styles by the id the learned file keeps, with the id and the name
    /// the commands show.
    styles: BTreeMap<String, (String, String)>,
}

/// The pack `pack_id` if it learns: one trained on this machine
/// ([`learned::pack_learning`]), or the Personal Base (`personal`) when one
/// is stored, its own signature, which always learns and shows under that id.
fn pack_fit(state: &AppState, pack_id: &str) -> Result<PackFit, String> {
    let stored = personal::stored(&state.style_library_path)?;
    if pack_id == PERSONAL_PACK_ID {
        let style = stored.profile.ok_or("Style not found")?;
        let shown = (PERSONAL_PACK_ID.to_string(), style.name);
        return Ok(PackFit {
            learning: Learning::On,
            fitted_at: style.training_info.training_date,
            styles: BTreeMap::from([(style.id.to_string(), shown)]),
        });
    }
    let library = state.style_library.lock().map_err(|e| e.to_string())?;
    let (signature, learning) =
        learned::pack_learning(&library, &stored.own_packs, pack_id).ok_or("Style not found")?;
    Ok(PackFit {
        learning,
        fitted_at: signature.training_info.training_date.clone(),
        styles: library
            .all_profiles()
            .into_iter()
            .filter(|profile| profile.pack_id.as_deref() == Some(pack_id))
            .map(|profile| {
                let id = profile.id.to_string();
                (id.clone(), (id, profile.name.clone()))
            })
            .collect(),
    })
}

/// What the pack `pack_id` learned from the photographer's corrections.
#[tauri::command]
pub async fn get_style_learning(
    state: State<'_, AppState>,
    pack_id: String,
) -> Result<StyleLearning, String> {
    learning(&state, pack_id).inspect_err(|error| log_command_error("get_style_learning", error))
}

fn learning(state: &AppState, pack_id: String) -> Result<StyleLearning, String> {
    let pack = pack_fit(state, &pack_id)?;
    let stored = learned::load(&state.style_library_path)?
        .remove(&pack_id)
        .unwrap_or_default();
    let current = stored.fitted_at.as_deref() == Some(pack.fitted_at.as_str());
    let styles = stored
        .styles
        .into_iter()
        .filter(|_| current)
        .filter_map(|(id, correction)| {
            let (style_id, name) = pack.styles.get(&id)?.clone();
            Some(LearnedStyle {
                style_id,
                name,
                correction,
            })
        })
        .collect();
    Ok(StyleLearning {
        learning: pack.learning,
        updated_at: stored
            .updated_at
            .filter(|_| current)
            .map(|at| at.to_rfc3339()),
        cleared_at: stored.cleared_at.map(|at| at.to_rfc3339()),
        styles,
        pack_id,
    })
}

/// Reset what the pack `pack_id` learned: every lever, or only `levers`, in
/// every style of the pack ([`learned::PackLearning::reset`]). A reset lever
/// learns again from the develops saved from now on.
#[tauri::command]
pub async fn reset_style_learning(
    state: State<'_, AppState>,
    pack_id: String,
    levers: Option<Vec<String>>,
) -> Result<(), String> {
    reset(&state, pack_id, levers.as_deref())
        .inspect_err(|error| log_command_error("reset_style_learning", error))
}

fn reset(state: &AppState, pack_id: String, levers: Option<&[String]>) -> Result<(), String> {
    let fitted_at = pack_fit(state, &pack_id)?.fitted_at;
    learned::update(&state.style_library_path, |packs| {
        packs
            .entry(pack_id)
            .or_default()
            .reset(levers, &fitted_at, Utc::now());
    })
}

/// Take the pack `pack_id` in or out of Auto smart, and lock what it learned
/// or let it learn again; a flag not passed stays as it is.
#[tauri::command]
pub async fn set_style_auto_flags(
    state: State<'_, AppState>,
    pack_id: String,
    in_smart_auto: Option<bool>,
    learning: Option<Learning>,
) -> Result<(), String> {
    set_flags(&state, &pack_id, in_smart_auto, learning)
        .inspect_err(|error| log_command_error("set_style_auto_flags", error))
}

/// Keep the pack `pack_id` as it is: the pack is kept as a version, then
/// what it learned stays applied and is no longer updated. A pack locked
/// already is kept again.
#[tauri::command]
pub async fn lock_style(state: State<'_, AppState>, pack_id: String) -> Result<(), String> {
    lock(&state, &pack_id).inspect_err(|error| log_command_error("lock_style", error))
}

fn lock(state: &AppState, pack_id: &str) -> Result<(), String> {
    let own = personal::stored(&state.style_library_path)?.own_packs;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    learned::pack_learning(&library, &own, pack_id).ok_or("Style not found")?;
    versions::keep(
        &state.style_library_path,
        &library,
        pack_id,
        versions::Label::Lock,
    )?;
    learned::set_flags(&mut library, &own, pack_id, None, Some(Learning::Locked))?;
    library
        .save(&state.style_library_path)
        .map_err(|error| format!("Failed to save style library: {error}"))
}

fn set_flags(
    state: &AppState,
    pack_id: &str,
    in_smart_auto: Option<bool>,
    learning: Option<Learning>,
) -> Result<(), String> {
    let own = personal::stored(&state.style_library_path)?.own_packs;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    learned::set_flags(&mut library, &own, pack_id, in_smart_auto, learning)?;
    library
        .save(&state.style_library_path)
        .map_err(|error| format!("Failed to save style library: {error}"))
}
