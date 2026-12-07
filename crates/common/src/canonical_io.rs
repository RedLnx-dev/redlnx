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

//! The write discipline for canonical files: every
//! user-authored canonical file (XMP sidecar, `.redlnxcollection`, style-pack
//! artifacts) reaches disk through [`atomic_write_canonical`]:
//! `tmp sibling → write → fsync(file) → rename → fsync(dir)`.
//!
//! Publication uses an exclusively owned sibling and atomic replacement.
//! File data is synced before publication; directory metadata is synced on
//! Unix. These are OS/filesystem guarantees, not a power-loss certification.
//! A directory-sync error means the new file was published with uncertain
//! durability; callers must not blindly retry a mutation or roll it back.
//!
//! Windows: std cannot fsync a directory (`File::open` on one needs
//! `FILE_FLAG_BACKUP_SEMANTICS`), so the dir sync is a no-op there; NTFS
//! journals the rename. The file-content `sync_all`, which closes the
//! empty-file window, runs everywhere.
//!
//! Contract D2b: canonical writers never call `fs::write` / `File::create`
//! directly.

use std::io::Write;
use std::path::{Path, PathBuf};

/// A post-publication error carried inside `io::Error` without changing the
/// existing writer signature. The target already contains a complete commit.
#[derive(Debug, thiserror::Error)]
#[error("canonical file published; directory durability uncertain: {0}")]
pub struct PublishedWriteError(#[source] std::io::Error);

pub fn was_published(error: &std::io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|source| source.is::<PublishedWriteError>())
}

/// Identity for local locking and duplicate-destination preflight. Resolve
/// existing ancestors, including directory aliases, even for a new output dir.
pub fn canonical_path_key(path: &Path) -> std::io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    // Rename replaces the directory entry, including a final symlink. Resolve
    // its parent rather than following the leaf, so the lock key survives it.
    let mut ancestor = absolute
        .parent()
        .ok_or_else(|| std::io::Error::other("path has no parent"))?;
    let mut suffix = vec![
        absolute
            .file_name()
            .ok_or_else(|| std::io::Error::other("path has no filename"))?,
    ];
    let mut key = loop {
        match ancestor.canonicalize() {
            Ok(path) => break path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                suffix.push(ancestor.file_name().ok_or(error)?);
                ancestor = ancestor
                    .parent()
                    .ok_or_else(|| std::io::Error::other("path has no parent"))?;
            }
            Err(error) => return Err(error),
        }
    };
    for name in suffix.into_iter().rev() {
        key.push(name);
    }
    #[cfg(windows)]
    {
        key = PathBuf::from(key.to_string_lossy().to_lowercase());
    }
    Ok(key)
}

/// Process-local transaction guard, held from the first read through publish
/// and journal finalization. Does not exclude external editors. Callers must
/// not recursively acquire the same path.
pub struct CanonicalWriteGuard {
    path: PathBuf,
    key: PathBuf,
}

static WRITE_LOCKS: std::sync::LazyLock<(
    std::sync::Mutex<std::collections::HashSet<PathBuf>>,
    std::sync::Condvar,
)> = std::sync::LazyLock::new(|| {
    (
        std::sync::Mutex::new(std::collections::HashSet::new()),
        std::sync::Condvar::new(),
    )
});

impl Drop for CanonicalWriteGuard {
    fn drop(&mut self) {
        let (locks, wake) = &*WRITE_LOCKS;
        locks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.key);
        wake.notify_all();
    }
}

impl CanonicalWriteGuard {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub fn lock_canonical_path(path: &Path) -> std::io::Result<CanonicalWriteGuard> {
    let key = canonical_path_key(path)?;
    let (locks, wake) = &*WRITE_LOCKS;
    let mut active = locks
        .lock()
        .map_err(|_| std::io::Error::other("canonical write lock poisoned"))?;
    while active.contains(&key) {
        active = wake
            .wait(active)
            .map_err(|_| std::io::Error::other("canonical write lock poisoned"))?;
    }
    active.insert(key.clone());
    Ok(CanonicalWriteGuard {
        path: path.to_owned(),
        key,
    })
}

/// Crash-injection points for the D2a oracle: stop the protocol right after
/// the named step, leaving the disk exactly as a kill there would. Only test
/// code constructs a value; production always passes `None`.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AbortAfter {
    /// tmp written, not fsync'd, not renamed.
    TmpWrite,
    /// tmp written + fsync'd, not renamed.
    TmpSync,
    /// renamed, dir not sync'd.
    Rename,
}

/// Temporary sibling of `path`: same directory (rename must not cross a
/// filesystem), `.tmp` suffix so canonical-extension scanners skip it.
fn tmp_sibling(path: &Path) -> PathBuf {
    path.with_file_name(format!(".redlnx-{}.tmp", uuid::Uuid::new_v4()))
}

/// Atomically and durably replace `path` with `bytes`. The parent directory
/// must exist. Pre-publication errors leave the target untouched by this
/// writer; [`was_published`] identifies directory-sync failures after rename.
/// Concurrent full replacements are last-publish-wins. Read-modify-write
/// callers must hold [`lock_canonical_path`] for their entire transaction.
pub fn atomic_write_canonical(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_protocol(path, bytes, None)
}

/// [`atomic_write_canonical`] of `value` as pretty-printed JSON.
pub fn atomic_write_json<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> std::io::Result<()> {
    atomic_write_canonical(path, &serde_json::to_vec_pretty(value)?)
}

// The failpoint parameter lets the D2a crash-injection tests run this code
// path itself.
fn write_protocol(path: &Path, bytes: &[u8], abort: Option<AbortAfter>) -> std::io::Result<()> {
    write_protocol_observed(path, bytes, abort, |_, _| Ok(()))
}

fn write_protocol_observed(
    path: &Path,
    bytes: &[u8],
    abort: Option<AbortAfter>,
    mut observe: impl FnMut(AbortAfter, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let (tmp, mut file) = loop {
        let tmp = tmp_sibling(path);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => break (tmp, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    // Created exclusively: cleanup can never remove another writer's sibling.
    struct OwnedTemp(Option<PathBuf>);
    impl Drop for OwnedTemp {
        fn drop(&mut self) {
            if let Some(path) = &self.0 {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    let mut owned = OwnedTemp(Some(tmp.clone()));
    {
        match std::fs::metadata(path) {
            Ok(metadata) => {
                if metadata.permissions().readonly() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "canonical target is read-only",
                    ));
                }
                file.set_permissions(metadata.permissions())?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        file.write_all(bytes)?;
        observe(AbortAfter::TmpWrite, &tmp)?;
        if abort == Some(AbortAfter::TmpWrite) {
            owned.0.take();
            return Ok(());
        }
        file.sync_all()?;
        observe(AbortAfter::TmpSync, &tmp)?;
    }
    drop(file);
    if abort == Some(AbortAfter::TmpSync) {
        owned.0.take();
        return Ok(());
    }
    std::fs::rename(&tmp, path)?;
    owned.0.take();
    observe(AbortAfter::Rename, &tmp)
        .map_err(|error| std::io::Error::other(PublishedWriteError(error)))?;
    if abort == Some(AbortAfter::Rename) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        sync_dir(if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        })
        .map_err(|error| std::io::Error::other(PublishedWriteError(error)))?;
    }
    Ok(())
}

/// fsync the directory so the rename itself survives a power-loss.
#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

/// No-op off Unix: std cannot open a directory for fsync (see module docs).
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[path = "canonical_io_tests.rs"]
mod tests;
