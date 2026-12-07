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

//! What each style learned from the photographer's corrections
//! (`redlnx_engine::learned_correction`), in one file beside the style
//! library: the trained style is never changed by it. A pack's correction is
//! kept with the fit of its signature it was learned over and applies only
//! while the pack keeps that fit: a training, which fits the pack again,
//! leaves it behind; the refit from the archive, which keeps the fit's
//! date, leaves it alone. A locked pack keeps applying it and no longer
//! updates it. The Personal Base learns under its own pack id, over its own
//! fit, which each refresh makes anew (`personal::refresh`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use redlnx_common::{LearnedCorrection, StyleLibrary, StyleProfile};
use serde::{Deserialize, Serialize};

use super::personal::PERSONAL_PACK_ID;

const LEARNED_FILE_NAME: &str = "learned-corrections.json";

fn learned_path(style_library_path: &Path) -> PathBuf {
    style_library_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(LEARNED_FILE_NAME)
}

/// What a pack's styles learned.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackLearning {
    /// The fit of the pack's signature it was learned over
    /// (`training_info.training_date`).
    pub fitted_at: Option<String>,
    /// When the photographer cleared it: no develop saved before is read
    /// again.
    pub cleared_at: Option<DateTime<Utc>>,
    /// The newest develop save among the photos the pack developed, when the
    /// develops were last read.
    pub saved: Option<DateTime<Utc>>,
    /// When the correction last changed.
    pub updated_at: Option<DateTime<Utc>>,
    /// The photos the last reading learned from, each developed by a style of
    /// the pack and corrected after (`learned_correction::reads`), and the
    /// jobs they belong to.
    pub photos: u32,
    pub jobs: u32,
    /// When the photographer reset a lever alone, by its key: that lever
    /// learns only from the develops saved after.
    pub lever_resets: BTreeMap<String, DateTime<Utc>>,
    /// By style id: the pack's signature, collections and black-and-white
    /// look.
    pub styles: BTreeMap<String, LearnedCorrection>,
}

impl PackLearning {
    /// The photographer's reset at `now`. With `levers` `None` every lever:
    /// the pack learns again from the develops saved from now on. Otherwise
    /// each of `levers` something was learned on over `fitted_at`, the fit of
    /// the pack's signature, in any style of the pack, colour or
    /// black-and-white: it learns again from the develops saved from now on,
    /// and the other levers keep what they learned.
    pub fn reset(&mut self, levers: Option<&[String]>, fitted_at: &str, now: DateTime<Utc>) {
        let Some(levers) = levers else {
            self.cleared_at = Some(now);
            self.updated_at = Some(now);
            self.saved = None;
            self.photos = 0;
            self.jobs = 0;
            self.styles.clear();
            self.lever_resets.clear();
            return;
        };
        if self.fitted_at.as_deref() != Some(fitted_at) {
            return;
        }
        for key in levers {
            let mut learned = false;
            for correction in self.styles.values_mut() {
                for layer in [&mut correction.colour, &mut correction.black_white] {
                    for list in [&mut layer.levers, &mut layer.waiting] {
                        let before = list.len();
                        list.retain(|lever| lever.key != *key);
                        learned |= list.len() < before;
                    }
                }
            }
            if learned {
                self.lever_resets.insert(key.clone(), now);
                self.updated_at = Some(now);
            }
        }
        self.styles
            .retain(|_, correction| *correction != LearnedCorrection::default());
    }
}

/// How a pack trained on this machine learns from the photographer's
/// corrections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Learning {
    /// It learns from the corrections and applies what it learned.
    On,
    /// It applies what it learned and learns no more
    /// (`StyleProfile::learning_locked`).
    Locked,
}

/// Every pack's, by pack id; none when nothing was learned yet.
pub fn load(style_library_path: &Path) -> Result<BTreeMap<String, PackLearning>, String> {
    let path = learned_path(style_library_path);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// One change at a time, from reading the file to writing it.
static UPDATE: Mutex<()> = Mutex::new(());

/// Change what is stored, then store it.
pub fn update(
    style_library_path: &Path,
    change: impl FnOnce(&mut BTreeMap<String, PackLearning>),
) -> Result<(), String> {
    let _one = UPDATE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut packs = load(style_library_path)?;
    change(&mut packs);
    let path = learned_path(style_library_path);
    redlnx_common::canonical_io::atomic_write_json(&path, &packs)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The signature of the pack `pack_id`.
pub fn signature<'a>(library: &'a StyleLibrary, pack_id: &str) -> Option<&'a StyleProfile> {
    library
        .all_profiles()
        .into_iter()
        .find(|profile| profile.is_pack_default && profile.pack_id.as_deref() == Some(pack_id))
}

/// The signature of the pack `pack_id`, with how the pack learns; `None`
/// for a pack that does not learn, one not trained on this machine: not in
/// `own_packs` (`personal::Stored::own_packs`).
pub fn pack_learning<'a>(
    library: &'a StyleLibrary,
    own_packs: &[String],
    pack_id: &str,
) -> Option<(&'a StyleProfile, Learning)> {
    if !own_packs.iter().any(|own| own == pack_id) {
        return None;
    }
    let signature = signature(library, pack_id)?;
    let learning = if signature.learning_locked {
        Learning::Locked
    } else {
        Learning::On
    };
    Some((signature, learning))
}

/// The signatures of the packs that learn now: trained on this machine
/// (`own_packs`) and not locked.
pub fn learning_signatures<'a>(
    library: &'a StyleLibrary,
    own_packs: &[String],
) -> Vec<&'a StyleProfile> {
    own_packs
        .iter()
        .filter_map(|pack_id| pack_learning(library, own_packs, pack_id))
        .filter(|(_, learning)| *learning == Learning::On)
        .map(|(signature, _)| signature)
        .collect()
}

/// Take the pack `pack_id`, one that learns ([`pack_learning`]), in or out of
/// Auto smart and set how it learns, on its signature; `None` leaves either
/// as it is.
pub fn set_flags(
    library: &mut StyleLibrary,
    own_packs: &[String],
    pack_id: &str,
    in_smart_auto: Option<bool>,
    learning: Option<Learning>,
) -> Result<(), String> {
    let not_found = || "Style not found".to_string();
    let id = pack_learning(library, own_packs, pack_id)
        .ok_or_else(not_found)?
        .0
        .id;
    let signature = library.get_profile_mut(id).ok_or_else(not_found)?;
    if let Some(in_smart_auto) = in_smart_auto {
        signature.smart_auto_off = !in_smart_auto;
    }
    if let Some(learning) = learning {
        signature.learning_locked = learning == Learning::Locked;
    }
    Ok(())
}

/// The correction `style` applies: what it learned over the fit its pack's
/// signature has now, learning on or locked. None for a style no pack holds.
/// The Personal Base, kept beside the library, is its own signature.
pub fn in_force(
    library: &Mutex<StyleLibrary>,
    style_library_path: &Path,
    style: &StyleProfile,
) -> Result<LearnedCorrection, String> {
    let Some(pack_id) = style.pack_id.as_deref() else {
        return Ok(LearnedCorrection::default());
    };
    let fit = if pack_id == PERSONAL_PACK_ID {
        Some(style.training_info.training_date.clone())
    } else {
        signature(&*library.lock().map_err(|e| e.to_string())?, pack_id)
            .map(|signature| signature.training_info.training_date.clone())
    };
    let Some(fit) = fit else {
        return Ok(LearnedCorrection::default());
    };
    Ok(load(style_library_path)?
        .remove(pack_id)
        .filter(|pack| pack.fitted_at.as_deref() == Some(fit.as_str()))
        .and_then(|mut pack| pack.styles.remove(&style.id.to_string()))
        .unwrap_or_default())
}
