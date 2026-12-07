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

//! Operations a security product or an OS policy refused, and sidecar writes
//! that did not land. The OS error is classified once here; each entry keeps
//! the files it hit until the user retries or dismisses it, and the UI lists
//! it with the steps that allow RedLnx.
//! The sidecar entries are what RedLnx still owes the photo folders: they are
//! kept in the catalog folder and listed again after a restart.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use tauri::Emitter;

/// The event carrying the whole list after every change.
pub const EVENT: &str = "security-blocks";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlockKind {
    /// Write, open or execute refused: Controlled Folder Access, macOS privacy
    /// consent, an ACL, a noexec mount, fapolicyd, SELinux.
    Denied,
    /// The antivirus reported the file infected or removed it.
    Quarantined,
    /// An application-control policy (AppLocker, App Control) refused it.
    Policy,
    /// Another process held the file, typically a scanner reading it.
    InUse,
    /// A read-only disk, mount, write-protected card or file: nothing to
    /// allow, the place itself takes no writes.
    ReadOnly,
    /// A sidecar write that failed for any other reason.
    Failed,
    /// A user file that did not read as its format.
    Unreadable,
    /// A file RedLnx installed and checked is gone: removed by an antivirus
    /// or by hand.
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Feature {
    /// Develop sidecars (XMP and `.redlnx` history), listed by photo: the
    /// catalog holds the develop and a retry writes them from it.
    Sidecar,
    /// Rating, label, pick, keywords, capture time, listed by sidecar: the
    /// change was not applied.
    Metadata,
    /// An AI runtime install; the scope is the engine id to install again.
    Runtime,
    /// The AI denoise helper process.
    Worker,
    /// The catalog server.
    Catalog,
    /// A settings or styles file that did not read: kept under a new name
    /// (the scope), or left in place with saves over it refused.
    UserFile,
    /// A model, camera look or search model download; the scope is the
    /// archive.
    Models,
    /// A plugin install or run; the scope is the plugin, when known.
    Plugin,
}

impl Feature {
    /// Sidecar writes are listed whatever stopped them; elsewhere only a
    /// classified block is, the rest reaches the caller's own error path.
    fn lists_every_failure(self) -> bool {
        matches!(self, Self::Sidecar | Self::Metadata)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BlockedFile {
    pub path: PathBuf,
    pub error: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Block {
    pub feature: Feature,
    pub kind: BlockKind,
    pub scope: Option<String>,
    pub files: Vec<BlockedFile>,
}

struct Registry {
    blocks: Vec<Block>,
    /// The saved sidecar entries were read: only then may the list replace
    /// the file.
    loaded: bool,
}

static BLOCKS: Mutex<Registry> = Mutex::new(Registry {
    blocks: Vec::new(),
    loaded: false,
});

/// The list, with the saved sidecar entries read in once the app runs (a
/// test process never reads or writes the catalog folder).
fn blocks_mut() -> std::sync::MutexGuard<'static, Registry> {
    let mut registry = BLOCKS.lock().unwrap_or_else(PoisonError::into_inner);
    if !registry.loaded && super::library_failure::app().is_some() {
        registry.loaded = true;
        // Entries listed before the app ran stay; the saved ones join them.
        for Block {
            feature,
            kind,
            scope,
            files,
        } in load_saved()
        {
            for file in files {
                let known = registry.blocks.iter().any(|listed| {
                    listed.feature == feature
                        && listed.files.iter().any(|listed| listed.path == file.path)
                });
                if known {
                    continue;
                }
                match registry.blocks.iter_mut().find(|listed| {
                    listed.feature == feature && listed.kind == kind && listed.scope == scope
                }) {
                    Some(listed) => listed.files.push(file),
                    None => registry.blocks.push(Block {
                        feature,
                        kind,
                        scope: scope.clone(),
                        files: vec![file],
                    }),
                }
            }
        }
    }
    registry
}

/// What refused an I/O operation, read from the error kind and OS code alone.
pub fn classify(error: &std::io::Error) -> Option<BlockKind> {
    // EROFS, and ERROR_WRITE_PROTECT on Windows, which std maps to this kind.
    if error.kind() == std::io::ErrorKind::ReadOnlyFilesystem {
        return Some(BlockKind::ReadOnly);
    }
    let code = error.raw_os_error()?;
    #[cfg(windows)]
    {
        // winerror.h
        const ACCESS_DENIED: i32 = 5;
        const WRITE_PROTECT: i32 = 19;
        const SHARING_VIOLATION: i32 = 32;
        const LOCK_VIOLATION: i32 = 33;
        const VIRUS_INFECTED: i32 = 225;
        const VIRUS_DELETED: i32 = 226;
        const ACCESS_DISABLED_BY_POLICY: i32 = 1260;
        const SYSTEM_INTEGRITY_POLICY: i32 = 4551;
        match code {
            ACCESS_DENIED => Some(BlockKind::Denied),
            WRITE_PROTECT => Some(BlockKind::ReadOnly),
            SHARING_VIOLATION | LOCK_VIOLATION => Some(BlockKind::InUse),
            VIRUS_INFECTED | VIRUS_DELETED => Some(BlockKind::Quarantined),
            ACCESS_DISABLED_BY_POLICY | SYSTEM_INTEGRITY_POLICY => Some(BlockKind::Policy),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        // EACCES and EPERM: privacy consent, permissions, mount flags, fapolicyd.
        let _ = code;
        (error.kind() == std::io::ErrorKind::PermissionDenied).then_some(BlockKind::Denied)
    }
}

/// The first I/O error in `error`'s source chain, `error` included.
fn io_source<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a std::io::Error> {
    std::iter::successors(Some(error), |&error| error.source())
        .find_map(|error| error.downcast_ref::<std::io::Error>())
}

/// Lists `path` under `feature` when `error` is a block, or for sidecar
/// features whatever the error. Returns whether it was listed.
pub fn record(
    feature: Feature,
    scope: Option<&str>,
    path: &Path,
    error: &(dyn Error + 'static),
) -> bool {
    let Some(kind) = kind_of(feature, error) else {
        return false;
    };
    list(feature, kind, scope, path, error);
    true
}

/// [`record`] for a write of `target` made for `path`: a target carrying the
/// read-only attribute is listed as read-only, the refusal the atomic writer
/// makes itself, with no OS code, before asking the OS.
pub fn record_write(feature: Feature, path: &Path, target: &Path, error: &(dyn Error + 'static)) {
    if let Some(kind) = write_kind(feature, target, error) {
        list(feature, kind, None, path, error);
    }
}

/// [`record_write`] for a batch, `(path, target, error)` each: the list is
/// saved and sent once, not once per file.
pub fn record_writes(feature: Feature, writes: &[(&Path, &Path, &(dyn Error + 'static))]) {
    let mut changed = false;
    for &(path, target, error) in writes {
        if let Some(kind) = write_kind(feature, target, error) {
            changed |= insert(feature, kind, None, path, error);
        }
    }
    if changed {
        publish();
    }
}

fn kind_of(feature: Feature, error: &(dyn Error + 'static)) -> Option<BlockKind> {
    match io_source(error).and_then(classify) {
        Some(kind) => Some(kind),
        None if feature.lists_every_failure() => Some(BlockKind::Failed),
        None => None,
    }
}

fn write_kind(feature: Feature, target: &Path, error: &(dyn Error + 'static)) -> Option<BlockKind> {
    match io_source(error).and_then(classify) {
        None if std::fs::metadata(target).is_ok_and(|meta| meta.permissions().readonly()) => {
            Some(BlockKind::ReadOnly)
        }
        _ => kind_of(feature, error),
    }
}

fn list(
    feature: Feature,
    kind: BlockKind,
    scope: Option<&str>,
    path: &Path,
    error: &(dyn Error + 'static),
) {
    if insert(feature, kind, scope, path, error) {
        publish();
    }
}

/// Lists `path`; false when it was listed so already.
fn insert(
    feature: Feature,
    kind: BlockKind,
    scope: Option<&str>,
    path: &Path,
    error: &(dyn Error + 'static),
) -> bool {
    // A read-only place is one entry per folder: the folder is what changes.
    let folder = match (scope, kind) {
        (None, BlockKind::ReadOnly) if feature.lists_every_failure() => path
            .parent()
            .map(|folder| folder.to_string_lossy().into_owned()),
        _ => None,
    };
    let scope = scope.or(folder.as_deref());
    let file = BlockedFile {
        path: path.to_owned(),
        error: error.to_string(),
    };
    let mut registry = blocks_mut();
    let blocks = &mut registry.blocks;
    // The same refusal again (an autosave on a read-only folder) changes
    // nothing: no event, no write, no log line.
    if blocks.iter().any(|block| {
        block.feature == feature
            && block.kind == kind
            && block.scope.as_deref() == scope
            && block.files.contains(&file)
    }) {
        return false;
    }
    tracing::warn!(?feature, ?kind, path = %path.display(), %error, "operation refused");
    for block in blocks.iter_mut().filter(|block| block.feature == feature) {
        block.files.retain(|file| file.path != path);
    }
    blocks.retain(|block| !block.files.is_empty());
    match blocks.iter_mut().find(|block| {
        block.feature == feature && block.kind == kind && block.scope.as_deref() == scope
    }) {
        Some(block) => block.files.push(file),
        None => blocks.push(Block {
            feature,
            kind,
            scope: scope.map(str::to_owned),
            files: vec![file],
        }),
    }
    true
}

/// Lists a file RedLnx installed that is no longer there, under `feature`.
pub fn record_missing(
    feature: Feature,
    scope: Option<&str>,
    path: &Path,
    error: &(dyn Error + 'static),
) {
    list(feature, BlockKind::Missing, scope, path, error);
}

/// Lists a user file that did not read: `aside` is the name it was kept
/// under, `None` when it stayed in place. Listed for this session; the file
/// itself stays where it is.
pub fn record_unreadable(path: &Path, aside: Option<&Path>, error: &str) {
    let scope = aside.map(|aside| aside.to_string_lossy().into_owned());
    list(
        Feature::UserFile,
        BlockKind::Unreadable,
        scope.as_deref(),
        path,
        &std::io::Error::other(error.to_string()),
    );
}

/// `path` was written after all: drop it from `feature`'s list.
pub fn resolve(feature: Feature, path: &Path) {
    resolve_all(feature, &[path]);
}

/// [`resolve`] for a batch: the list is saved and sent once.
pub fn resolve_all(feature: Feature, paths: &[&Path]) {
    let paths: std::collections::HashSet<&Path> = paths.iter().copied().collect();
    let changed = {
        let mut registry = blocks_mut();
        let blocks = &mut registry.blocks;
        let before: usize = blocks.iter().map(|block| block.files.len()).sum();
        for block in blocks.iter_mut().filter(|block| block.feature == feature) {
            block
                .files
                .retain(|file| !paths.contains(file.path.as_path()));
        }
        blocks.retain(|block| !block.files.is_empty());
        before != blocks.iter().map(|block| block.files.len()).sum::<usize>()
    };
    if changed {
        publish();
    }
}

/// Lists `path` when `result` failed, drops it when it succeeded.
pub fn track<T, E: Error + 'static>(feature: Feature, path: &Path, result: &Result<T, E>) {
    match result {
        Ok(_) => resolve(feature, path),
        Err(error) => {
            record(feature, None, path, error);
        }
    }
}

/// The files `feature` lists: what a retry of that feature writes again.
pub fn listed(feature: Feature) -> Vec<PathBuf> {
    blocks_mut()
        .blocks
        .iter()
        .filter(|block| block.feature == feature)
        .flat_map(|block| block.files.iter().map(|file| file.path.clone()))
        .collect()
}

/// Drops the one entry of `feature` with this `kind` and `scope`.
pub fn dismiss(feature: Feature, kind: BlockKind, scope: Option<&str>) {
    let changed = {
        let mut registry = blocks_mut();
        let blocks = &mut registry.blocks;
        let before = blocks.len();
        blocks.retain(|block| {
            !(block.feature == feature && block.kind == kind && block.scope.as_deref() == scope)
        });
        before != blocks.len()
    };
    if changed {
        publish();
    }
}

/// Removes and returns `feature`'s entries: a new attempt or a dismissal.
pub fn take(feature: Feature, scope: Option<&str>) -> Vec<Block> {
    let taken = {
        let mut registry = blocks_mut();
        let blocks = &mut registry.blocks;
        let (taken, kept) = blocks.drain(..).partition(|block: &Block| {
            block.feature == feature && (scope.is_none() || block.scope.as_deref() == scope)
        });
        *blocks = kept;
        taken
    };
    if !taken.is_empty() {
        publish();
    }
    taken
}

pub fn blocks() -> Vec<Block> {
    blocks_mut().blocks.clone()
}

fn publish() {
    save();
    if let Some(app) = super::library_failure::app() {
        let _ = app.emit(EVENT, blocks());
    }
}

/// The sidecar entries, in the catalog folder of this process.
const SAVED_FILE: &str = "unwritten-sidecars.json";
const SAVED_SCHEMA: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    schema_version: u32,
    blocks: Vec<Block>,
}

fn saved_path() -> Option<PathBuf> {
    crate::catalog_dir::root().map(|dir| dir.join(SAVED_FILE))
}

fn load_saved() -> Vec<Block> {
    let Some(path) = saved_path() else {
        return Vec::new();
    };
    let saved = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Saved>(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => Err(error.to_string()),
    };
    match saved {
        Ok(saved) if saved.schema_version == SAVED_SCHEMA => saved
            .blocks
            .into_iter()
            .filter(|block| block.feature.lists_every_failure())
            .collect(),
        Ok(saved) => {
            tracing::warn!(path = %path.display(), schema = saved.schema_version, "unwritten sidecar list from another RedLnx version not read");
            Vec::new()
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "unwritten sidecar list not read");
            Vec::new()
        }
    }
}

/// Writes the sidecar entries as they are now; one writer at a time, so the
/// last file written holds the last list.
fn save() {
    static SAVING: Mutex<()> = Mutex::new(());
    let Some(path) = saved_path() else {
        return;
    };
    let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);
    let blocks: Vec<Block> = {
        let registry = blocks_mut();
        if !registry.loaded {
            return;
        }
        registry
            .blocks
            .iter()
            .filter(|block| block.feature.lists_every_failure())
            .cloned()
            .collect()
    };
    let written = if blocks.is_empty() {
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    } else {
        redlnx_common::canonical_io::atomic_write_json(
            &path,
            &Saved {
                schema_version: SAVED_SCHEMA,
                blocks,
            },
        )
    };
    if let Err(error) = written {
        tracing::warn!(path = %path.display(), %error, "unwritten sidecar list not saved");
    }
}
