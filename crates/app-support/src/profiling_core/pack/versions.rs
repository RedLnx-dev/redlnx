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

//! The versions of a pack, kept beside the style library: at most [`KEPT`]
//! per pack, the oldest dropped but the pack's first training, which is never
//! dropped. A version holds the pack's styles with their
//! ids and what the pack had learned from the photographer's corrections
//! ([`learned`]), so restoring it gives the pack back exactly as it was.
//! A training keeps the pack it leaves, a lock the pack before the lock, a
//! restore the pack it replaces. The refit from
//! the archive, the learning of the scheduler's turn and every other command
//! keep none.

use std::path::{Path, PathBuf};

use redlnx_common::{StyleLibrary, StyleProfile};
use serde::{Deserialize, Serialize};

use super::learned::{self, PackLearning};

const VERSIONS_DIR: &str = "style-versions";

/// Versions kept per pack.
pub const KEPT: usize = 8;

/// What kept a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Label {
    /// The pack as a training left it.
    Training,
    /// The pack just before it was locked.
    Lock,
    /// The pack just before a restore.
    Restore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Version {
    /// Opaque: it names the version to [`restore`].
    pub id: String,
    pub label: Label,
    /// RFC 3339, in UTC.
    pub created_at: String,
    /// The pack's styles, with their ids.
    pub profiles: Vec<StyleProfile>,
    /// What the pack had learned; `None` when the learned file held nothing
    /// of it.
    pub learning: Option<PackLearning>,
}

fn versions_path(style_library_path: &Path, pack_id: &str) -> PathBuf {
    let dir = style_library_path.parent().unwrap_or(Path::new("."));
    // A pack id names a file only through its hash: it may hold any text.
    let name = blake3::hash(pack_id.as_bytes()).to_hex();
    dir.join(VERSIONS_DIR)
        .join(format!("{}.versions.json", &name[..32]))
}

fn pack_profiles(library: &StyleLibrary, pack_id: &str) -> Vec<StyleProfile> {
    library
        .all_profiles()
        .into_iter()
        .filter(|profile| profile.pack_id.as_deref() == Some(pack_id))
        .cloned()
        .collect()
}

/// The pack's versions, oldest first; none when it has none.
pub fn load(style_library_path: &Path, pack_id: &str) -> Result<Vec<Version>, String> {
    let path = versions_path(style_library_path, pack_id);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Store `versions` with `version` as the newest, the oldest dropped past
/// [`KEPT`] but the first [`Label::Training`]: a pack can always go back to
/// the style its photos trained.
fn push(
    style_library_path: &Path,
    pack_id: &str,
    mut versions: Vec<Version>,
    version: Version,
) -> Result<(), String> {
    versions.push(version);
    while versions.len() > KEPT {
        let first_training = versions
            .iter()
            .position(|version| version.label == Label::Training);
        versions.remove(usize::from(first_training == Some(0)));
    }
    let path = versions_path(style_library_path, pack_id);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let bytes = serde_json::to_vec(&versions).map_err(|e| e.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(&path, &bytes)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The pack as `library` and the learned file hold it now. "Style not
/// found" when the library holds no style of the pack.
fn current(
    style_library_path: &Path,
    library: &StyleLibrary,
    pack_id: &str,
    label: Label,
) -> Result<Version, String> {
    let profiles = pack_profiles(library, pack_id);
    if profiles.is_empty() {
        return Err("Style not found".to_string());
    }
    Ok(Version {
        id: uuid::Uuid::new_v4().to_string(),
        label,
        created_at: chrono::Utc::now().to_rfc3339(),
        profiles,
        learning: learned::load(style_library_path)?.remove(pack_id),
    })
}

/// Keep the pack as it is now as its newest version.
pub fn keep(
    style_library_path: &Path,
    library: &StyleLibrary,
    pack_id: &str,
    label: Label,
) -> Result<(), String> {
    let version = current(style_library_path, library, pack_id, label)?;
    push(
        style_library_path,
        pack_id,
        load(style_library_path, pack_id)?,
        version,
    )
}

/// Put the pack back as its version `version_id` holds it, after keeping the
/// pack as it is now as a [`Label::Restore`] version. The version's styles
/// take the place of the pack's, with the same ids, so the active style and
/// the journal still name them. Returns what the pack had learned then: the
/// caller saves the library, then stores it in the learned file.
pub fn restore(
    style_library_path: &Path,
    library: &mut StyleLibrary,
    pack_id: &str,
    version_id: &str,
) -> Result<Option<PackLearning>, String> {
    let now = current(style_library_path, library, pack_id, Label::Restore)?;
    let versions = load(style_library_path, pack_id)?;
    let restored = versions
        .iter()
        .find(|version| version.id == version_id)
        .cloned()
        .ok_or("Version not found")?;
    let replaced: Vec<uuid::Uuid> = now.profiles.iter().map(|profile| profile.id).collect();
    push(style_library_path, pack_id, versions, now)?;
    for id in replaced {
        library.remove_profile(id);
    }
    for profile in restored.profiles {
        library.add_profile(profile);
    }
    Ok(restored.learning)
}

/// Drop the pack's versions, once the pack itself is gone. None kept is fine.
pub fn forget(style_library_path: &Path, pack_id: &str) -> std::io::Result<()> {
    match std::fs::remove_file(versions_path(style_library_path, pack_id)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// When the signature among `profiles` was fitted.
pub fn signature_fitted_at<'a>(
    profiles: impl IntoIterator<Item = &'a StyleProfile>,
) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    let signature = profiles
        .into_iter()
        .find(|profile| profile.is_pack_default)?;
    chrono::DateTime::parse_from_rfc3339(&signature.training_info.training_date).ok()
}

/// Whether the pack is back on an older version: one of its versions holds a
/// signature fitted after `fitted_at`, the library's
/// ([`signature_fitted_at`]). `false` without versions. It reads the
/// versions, so the caller leaves the library lock first: every style command
/// waits on it.
pub fn is_restored(
    style_library_path: &Path,
    pack_id: &str,
    fitted_at: Option<chrono::DateTime<chrono::FixedOffset>>,
) -> Result<bool, String> {
    Ok(load(style_library_path, pack_id)?
        .iter()
        .any(|version| signature_fitted_at(&version.profiles) > fitted_at))
}
