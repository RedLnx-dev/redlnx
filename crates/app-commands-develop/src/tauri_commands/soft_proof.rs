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
// Soft proof commands: the printer profiles the user imported, the ones the
// system holds, and what the native preview proofs the photo with. An imported
// profile is a file of the app data folder, named by its file name; one the
// system holds is named by its path; an output space of the export by its
// token, and has no file.

use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use redlnx_render::color::OutputProfile;
use redlnx_render::icc::icc_bytes;
use redlnx_render::soft_proof::{ProofOptions, SoftProof, profile_name};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::raster_export_multi::resolve_unique_output;
use crate::state::AppState;

/// Bytes of an ICC header, and with the tag count behind it.
const ICC_HEADER: usize = 128;
const ICC_TAG_TABLE: usize = ICC_HEADER + 4;

/// More tags, or a longer name, than any profile has: a damaged file.
const MAX_TAGS: u32 = 256;
const MAX_NAME_BYTES: u32 = 1 << 20;

/// Printer drivers nest their profiles by maker, model and bundle.
const SYSTEM_PROFILE_DEPTH: usize = 7;

#[derive(Serialize)]
pub struct ProofProfile {
    id: String,
    /// The profile's own name, else its file's.
    name: String,
    /// Held by the system: nothing of it is in the app's folder.
    installed: bool,
    /// Whether files can be written in it: a sheet goes out in RGB.
    rgb: bool,
}

#[derive(Deserialize)]
pub struct SoftProofSettings {
    /// An `OutputProfile` token or a [`ProofProfile`] id.
    profile: String,
    #[serde(flatten)]
    options: ProofOptions,
}

fn profiles_dir() -> PathBuf {
    crate::state::default_app_data_dir().join("proof-profiles")
}

/// The folders the system and the printer drivers keep their profiles in.
fn system_profile_dirs() -> Vec<PathBuf> {
    let home = std::env::home_dir().unwrap_or_default();
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        return vec![PathBuf::from(root).join("System32/spool/drivers/color")];
    }
    if cfg!(target_os = "macos") {
        return vec![
            home.join("Library/ColorSync/Profiles"),
            PathBuf::from("/Library/ColorSync/Profiles"),
            PathBuf::from("/System/Library/ColorSync/Profiles"),
            PathBuf::from("/Library/Printers"),
        ];
    }
    let user_data =
        std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
    let shared_data =
        std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(user_data)
        .chain(std::env::split_paths(&shared_data))
        .map(|data| data.join("color/icc"))
        .chain([
            home.join(".local/share/icc"),
            home.join(".color/icc"),
            "/var/lib/colord/icc".into(),
        ])
        .collect()
}

/// Every `.icc` and `.icm` file under `dirs`, once each.
fn profile_files(dirs: Vec<PathBuf>, depth: usize) -> Vec<PathBuf> {
    let mut found = HashSet::new();
    let mut pending: Vec<_> = dirs.into_iter().map(|dir| (dir, 0)).collect();
    while let Some((dir, level)) = pending.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            // The type of a plain entry comes with the listing; only a link is
            // asked for.
            let is_dir = entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() || (kind.is_symlink() && path.is_dir()));
            if is_dir {
                if level < depth {
                    pending.push((path, level + 1));
                }
            } else if path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("icc") || extension.eq_ignore_ascii_case("icm")
            }) {
                found.insert(path);
            }
        }
    }
    found.into_iter().collect()
}

fn imported_files() -> Vec<PathBuf> {
    profile_files(vec![profiles_dir()], 0)
}

/// The header and the name tag of a profile file, as a profile of their own: a
/// printer's tables are megabytes, and a driver installs dozens of them.
fn identity(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut profile = vec![0; ICC_TAG_TABLE];
    file.read_exact(&mut profile)?;
    let word = |bytes: &[u8]| {
        bytes
            .iter()
            .fold(0_u32, |word, byte| (word << 8) | u32::from(*byte))
    };
    let count = word(&profile[ICC_HEADER..]).min(MAX_TAGS);
    let mut tags = vec![0; 12 * count as usize];
    file.read_exact(&mut tags)?;
    let name = tags
        .as_chunks::<12>()
        .0
        .iter()
        .find(|tag| tag.starts_with(b"desc"));
    profile.truncate(ICC_HEADER);
    profile.extend(u32::from(name.is_some()).to_be_bytes());
    if let Some(tag) = name {
        let size = word(&tag[8..]).min(MAX_NAME_BYTES);
        profile.extend(b"desc");
        profile.extend((ICC_TAG_TABLE as u32 + 12).to_be_bytes());
        profile.extend(size.to_be_bytes());
        file.seek(SeekFrom::Start(word(&tag[4..8]).into()))?;
        file.take(size.into()).read_to_end(&mut profile)?;
    }
    Ok(profile)
}

/// Whether a profile the system holds describes a print this app can proof: the
/// folder also keeps the ones of screens, cameras and scanners.
fn is_print(identity: &[u8]) -> bool {
    let space = &identity[16..20];
    identity[12..16] == *b"prtr" && (space == b"RGB " || space == b"CMYK")
}

fn describe(path: &Path, installed: bool) -> Result<Option<ProofProfile>, String> {
    let identity = identity(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if installed && !is_print(&identity) {
        return Ok(None);
    }
    let text = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    Ok(Some(ProofProfile {
        id: text(if installed {
            Some(path.as_os_str())
        } else {
            path.file_name()
        }),
        name: profile_name(&identity)?.unwrap_or_else(|| text(path.file_stem())),
        installed,
        rgb: identity[16..20] == *b"RGB ",
    }))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

/// The file of an imported profile: a bare name inside the folder, never a path.
fn imported_path(id: &str) -> Result<PathBuf, String> {
    if Path::new(id).file_name() != Some(OsStr::new(id)) {
        return Err(format!("{id:?} does not name a proof profile"));
    }
    Ok(profiles_dir().join(id))
}

fn profile_bytes(profile: &str) -> Result<Cow<'static, [u8]>, String> {
    if let Some(space) = OutputProfile::from_token(profile) {
        return Ok(icc_bytes(space));
    }
    let path = if Path::new(profile).is_absolute() {
        PathBuf::from(profile)
    } else {
        imported_path(profile)?
    };
    read(&path).map(Cow::Owned)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("soft proof interrupted: {error}"))?
}

/// The imported profiles, then the printer profiles the system holds, by name.
#[tauri::command]
pub async fn soft_proof_profiles() -> Result<Vec<ProofProfile>, String> {
    blocking(|| {
        let installed = profile_files(system_profile_dirs(), SYSTEM_PROFILE_DEPTH);
        let mut profiles: Vec<_> = imported_files()
            .into_iter()
            .map(|path| (path, false))
            .chain(installed.into_iter().map(|path| (path, true)))
            .filter_map(|(path, installed)| {
                describe(&path, installed)
                    .inspect_err(|error| tracing::debug!("proof profile skipped: {error}"))
                    .ok()?
            })
            .collect();
        profiles.sort_by_cached_key(|profile| (profile.installed, profile.name.to_lowercase()));
        Ok(profiles)
    })
    .await
}

/// Copy a chosen profile into the folder. It is proofed first, so one that
/// cannot be never becomes a choice; one already there is not copied again.
fn import(source: &Path) -> Result<ProofProfile, String> {
    let bytes = read(source)?;
    SoftProof::build(&bytes, ProofOptions::default())?;
    let held = imported_files()
        .into_iter()
        .find(|path| std::fs::read(path).is_ok_and(|held| held == bytes));
    let target = match held {
        Some(path) => path,
        None => {
            let dir = profiles_dir();
            std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
            let stem = source.file_stem().and_then(|stem| stem.to_str());
            let target =
                resolve_unique_output(&dir, stem.unwrap_or("profile"), "icc", &mut HashSet::new());
            std::fs::write(&target, &bytes)
                .map_err(|error| format!("{}: {error}", target.display()))?;
            target
        }
    };
    describe(&target, false)?.ok_or_else(|| "the profile was not kept".into())
}

/// Import each of `source_paths`; one that cannot be proofed does not stop the
/// others.
#[tauri::command]
pub async fn soft_proof_import(
    source_paths: Vec<String>,
) -> Result<Vec<Result<ProofProfile, String>>, String> {
    blocking(move || {
        Ok(source_paths
            .iter()
            .map(|source| {
                let source = Path::new(source);
                let name = source.file_name().unwrap_or_default().to_string_lossy();
                import(source).map_err(|error| format!("{name}: {error}"))
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn soft_proof_remove(id: String) -> Result<(), String> {
    blocking(move || {
        let path = imported_path(&id)?;
        std::fs::remove_file(&path).map_err(|error| format!("{}: {error}", path.display()))
    })
    .await
}

/// Proof the native preview with `proof`; `None`, or a profile that cannot be
/// proofed, shows the photo as it is.
#[tauri::command]
pub async fn set_soft_proof(
    app: AppHandle,
    proof: Option<SoftProofSettings>,
) -> Result<(), String> {
    blocking(move || {
        let built = proof
            .map(|proof| {
                profile_bytes(&proof.profile).and_then(|icc| SoftProof::build(&icc, proof.options))
            })
            .transpose();
        let (proof, outcome) = match built {
            Ok(proof) => (proof, Ok(())),
            Err(error) => (None, Err(error)),
        };
        app.state::<AppState>().native_preview.set_soft_proof(proof);
        outcome
    })
    .await
}

/// The share of the photo on screen the gamut warning marks, from 0 to 1.
#[tauri::command]
pub async fn soft_proof_out_of_gamut(app: AppHandle) -> Result<Option<f32>, String> {
    blocking(move || app.state::<AppState>().native_preview.out_of_gamut()).await
}
