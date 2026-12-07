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

//! The one move of the search models' cache out of the Windows roaming
//! profile (`%APPDATA%\redlnx\models\clip`), where earlier builds kept it, to
//! the local one: a roaming profile is copied to the network at every sign-in
//! and sign-out, gigabytes of weights included.
//!
//! On one volume the folder is renamed. Across volumes (a roaming profile
//! redirected to a server) each file is copied beside its target, the copy's
//! SHA-256 compared with the bytes read from the source, the copy renamed into
//! place and only then the source removed: an interrupted move resumes file by
//! file at the next start and never drops a file it has not placed. A file
//! already in place was verified when it got there (by this move, or by the
//! pinned download), so its source is only removed.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Once, OnceLock};

static STARTED: Once = Once::new();
/// Set once nothing is left to move in this process.
static SETTLED: OnceLock<()> = OnceLock::new();

/// Where earlier builds kept the cache, while it still exists; never where it
/// is the current place (macOS, Linux) or for isolated stores.
fn roaming_root(current: &Path) -> Option<PathBuf> {
    if cfg!(test) || crate::managed_runtime::isolated_storage_root().is_some() {
        return None;
    }
    let roaming = dirs::data_dir()?.join("redlnx").join("models").join("clip");
    (roaming != current && roaming.is_dir()).then_some(roaming)
}

/// Starts the move at the first use of the cache: a rename on one volume
/// completes here, a copy goes on on its own thread.
pub(super) fn start(current: &Path) {
    STARTED.call_once(|| {
        let Some(roaming) = roaming_root(current) else {
            let _ = SETTLED.set(());
            return;
        };
        if !current.exists()
            && current
                .parent()
                .is_some_and(|parent| fs::create_dir_all(parent).is_ok())
            && fs::rename(&roaming, current).is_ok()
        {
            tracing::info!(to = %current.display(), "search model cache moved out of the roaming profile");
            let _ = SETTLED.set(());
            return;
        }
        let current = current.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("search-model-cache-move".into())
            .spawn(move || {
                SETTLED.get_or_init(|| move_tree(&roaming, &current));
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "search model cache move deferred to its first use");
        }
    });
}

/// Returns once the move is over, running it on this thread when no other
/// has started it: nothing reads or fetches the weights half moved.
pub(super) fn wait(current: &Path) {
    start(current);
    SETTLED.get_or_init(|| {
        if let Some(roaming) = roaming_root(current) {
            move_tree(&roaming, current);
        }
    });
}

fn move_tree(from: &Path, to: &Path) {
    let mut files = Vec::new();
    list_files(from, Path::new(""), &mut files);
    let mut moved = 0_usize;
    for (source, relative, len) in &files {
        match move_file(source, &to.join(relative), *len) {
            Ok(()) => moved += 1,
            Err(error) => {
                tracing::warn!(
                    source = %source.display(),
                    %error,
                    "search model file left in the roaming profile"
                );
                if error.kind() == std::io::ErrorKind::StorageFull {
                    break;
                }
            }
        }
    }
    remove_empty_dirs(from);
    if let Some(models) = from.parent() {
        let _ = fs::remove_dir(models);
    }
    tracing::info!(moved, of = files.len(), to = %to.display(), "search model cache moved out of the roaming profile");
}

/// Files under `dir`, as (path, path relative to the root, length).
fn list_files(dir: &Path, relative: &Path, files: &mut Vec<(PathBuf, PathBuf, u64)>) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    for entry in listing.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let relative = relative.join(entry.file_name());
        if kind.is_dir() {
            list_files(&entry.path(), &relative, files);
        } else if kind.is_file() {
            let len = entry.metadata().map_or(0, |metadata| metadata.len());
            files.push((entry.path(), relative, len));
        }
    }
}

fn move_file(source: &Path, target: &Path, len: u64) -> std::io::Result<()> {
    if target.exists() {
        return fs::remove_file(source);
    }
    let parent = target.parent().unwrap_or(target);
    fs::create_dir_all(parent)?;
    if fs::rename(source, target).is_ok() {
        return Ok(());
    }
    // A copy that cannot fit is not started: it would fill the volume first.
    if fs4::available_space(parent).is_ok_and(|free| free < len) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::StorageFull,
            format!("{len} bytes do not fit in {}", parent.display()),
        ));
    }
    copy_verified(source, target)?;
    fs::remove_file(source)
}

fn copy_verified(source: &Path, target: &Path) -> std::io::Result<()> {
    let mut staging = target.as_os_str().to_owned();
    staging.push(".moving");
    let staging = PathBuf::from(staging);
    let copied = (|| {
        let mut reader = fs::File::open(source)?;
        let mut writer = fs::File::create(&staging)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; 1024 * 1024];
        loop {
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            writer.write_all(&buffer[..read])?;
        }
        writer.sync_all()?;
        drop(writer);
        if crate::runtime::file_sha256(&staging, None)? != hex::encode(hasher.finalize()) {
            return Err(std::io::Error::other("the copy differs from its source"));
        }
        fs::rename(&staging, target)
    })();
    if copied.is_err() {
        let _ = fs::remove_file(&staging);
    }
    copied
}

/// Removes `dir` and the folders under it that hold nothing.
fn remove_empty_dirs(dir: &Path) {
    if let Ok(listing) = fs::read_dir(dir) {
        for entry in listing.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                remove_empty_dirs(&entry.path());
            }
        }
    }
    let _ = fs::remove_dir(dir);
}
