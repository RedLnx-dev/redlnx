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

//! The catalog this process works on: one `<Name>.redlnxcatalog` folder the
//! user creates, moves and backs up. Inside it is everything the user makes or
//! that refers to the photos of that catalog: the store, collections and
//! workspaces, the style library with the alter ego, style and look
//! packs, imported camera profiles, watermarks, covers, previews, import and
//! file-operation journals, app-only sidecars, backups. App data keeps only
//! what belongs to the app or the machine, and the pointer to the last catalog
//! opened.
//!
//! The catalog is resolved once per process. Opening, creating or moving one
//! writes the pointer and restarts the app: the store opens once per process
//! (`command_support::library`), and every path below is read as it is needed.
//! A first run has no pointer: the onboarding wizard creates or opens a
//! catalog, and the store's first open is the launcher warmup's `catalog`
//! step after the restart.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub const CATALOG_EXT: &str = redlnx_catalog::collateral_path::CATALOG_DIR_EXT;

/// What "New catalog" brings over from the catalog open: the user's looks and
/// export setup, never the photos or the index.
const USER_ASSETS: &[&str] = &[
    "style-library.json",
    "evidence-v1.zst",
    "styles",
    "packs",
    "camera-profiles",
    "watermarks",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pointer {
    path: Option<String>,
    /// The folder a move copied the catalog from: removed once the copy has
    /// opened, never before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left_behind: Option<String>,
}

fn pointer_path() -> PathBuf {
    crate::app_paths::default_app_data_dir().join("catalog.json")
}

fn read_pointer() -> Pointer {
    read_pointer_at(&pointer_path())
}

fn read_pointer_at(at: &Path) -> Pointer {
    std::fs::read_to_string(at)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_pointer(pointer: &Pointer) -> Result<(), String> {
    write_pointer_at(&pointer_path(), pointer)
}

fn write_pointer_at(at: &Path, pointer: &Pointer) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(pointer).map_err(|error| error.to_string())?;
    if let Some(parent) = at.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    redlnx_common::canonical_io::atomic_write_canonical(at, &json)
        .map_err(|error| format!("{}: {error}", at.display()))
}

/// This process's catalog folder; `None` when the pointer names none, or a
/// folder that is not there (a disk unplugged, a folder moved by hand).
pub fn root() -> Option<PathBuf> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        read_pointer()
            .path
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
    })
    .clone()
}

/// Where the pointer says the catalog is, found or not.
pub fn pointed() -> Option<PathBuf> {
    read_pointer().path.map(PathBuf::from)
}

/// The catalog folder. With none open nothing should be written for it; what
/// still is lands in a scratch folder under the system temp, never in app data
/// or in a catalog the user did not open.
pub fn dir() -> PathBuf {
    root().unwrap_or_else(|| std::env::temp_dir().join("redlnx-no-catalog"))
}

pub fn library_dir() -> PathBuf {
    dir().join("library")
}

pub fn collections_dir() -> PathBuf {
    dir().join("collections")
}

pub fn previews_dir() -> PathBuf {
    dir().join("previews")
}

/// The alter ego, its evidence and the imported styles (`styles/`) sit beside it.
pub fn style_library_path() -> PathBuf {
    dir().join("style-library.json")
}

pub fn styles_dir() -> PathBuf {
    dir().join("styles")
}

pub fn packs_dir() -> PathBuf {
    dir().join("packs")
}

pub fn camera_profiles_dir() -> PathBuf {
    dir().join("camera-profiles")
}

pub fn watermarks_dir() -> PathBuf {
    dir().join("watermarks")
}

pub fn covers_dir() -> PathBuf {
    dir().join("covers")
}

pub fn import_jobs_dir() -> PathBuf {
    dir().join("import-jobs")
}

pub fn file_ops_dir() -> PathBuf {
    dir().join("file-ops")
}

/// Where this catalog's backups go: the folder chosen for it, else its own
/// `backups/`. The choice is kept in the catalog folder, so it moves with it.
pub fn backups_dir() -> PathBuf {
    std::fs::read(dir().join(BACKUP_FOLDER_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BackupFolder>(&bytes).ok())
        .and_then(|folder| folder.path)
        .map(PathBuf::from)
        .unwrap_or_else(|| dir().join("backups"))
}

const BACKUP_FOLDER_FILE: &str = "backup-folder.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct BackupFolder {
    path: Option<String>,
}

/// Make `folder` this catalog's backups folder, for the scheduled backups too.
pub fn set_backups_dir(folder: &Path) -> Result<(), String> {
    let path = (folder != dir().join("backups")).then(|| folder.to_string_lossy().into_owned());
    let json =
        serde_json::to_vec_pretty(&BackupFolder { path }).map_err(|error| error.to_string())?;
    let file = dir().join(BACKUP_FOLDER_FILE);
    redlnx_common::canonical_io::atomic_write_canonical(&file, &json)
        .map_err(|error| format!("{}: {error}", file.display()))
}

/// The backups folder is on the catalog's disk: a failure of that disk takes
/// both.
pub fn backups_beside_catalog() -> bool {
    root().is_some_and(|root| {
        let volume = |path: &Path| redlnx_catalog::dedup::volume_key(&existing_ancestor(path));
        volume(&root) == volume(&backups_dir())
    })
}

/// What a catalog folder keeps for itself, by the names above: an Import of a
/// catalog folder takes the photos beside these and skips them (previews and
/// covers are JPEGs too). A folder added to the catalog joins this list.
pub const CATALOG_INSIDE: &[&str] = &[
    "library",
    "collections",
    // No longer written; an older catalog may still hold it.
    "recipes",
    "previews",
    "styles",
    "packs",
    "camera-profiles",
    "watermarks",
    "covers",
    "import-jobs",
    "file-ops",
    "collateral",
    "backups",
];

/// A workspace a catalog was made from, exported into it and imported at its
/// first open; gone once imported.
pub const PENDING_WORKSPACE_FILE: &str = "from-workspace.redlnxworkspace";

pub fn pending_workspace_path() -> PathBuf {
    dir().join(PENDING_WORKSPACE_FILE)
}

/// The catalog's name: its folder name without the extension.
pub fn name_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Where "New catalog" proposes to put one: a `RedLnx` folder in the user's
/// home. It is visible, outside the folders ransomware protection guards and
/// sync services take (Documents, Pictures, Desktop), and outside the app's
/// own folders, which an uninstall removes. Catalogs already elsewhere stay
/// where they are.
pub fn default_parent() -> PathBuf {
    // A run with isolated stores keeps its catalog beside them.
    if let Some(root) = redlnx_ml::isolated_storage_root() {
        return root.join("RedLnx");
    }
    std::env::home_dir()
        .map(|home| home.join("RedLnx"))
        .unwrap_or_else(crate::app_paths::default_app_data_dir)
}

/// The store's database and its lock need a disk of this machine: a catalog
/// on a network share is refused, whichever way it would get there.
fn refuse_network(path: &Path) -> Result<(), String> {
    refuse_if(path, &|path| on_network(&existing_ancestor(path)))
}

fn refuse_if(path: &Path, is_network: &dyn Fn(&Path) -> bool) -> Result<(), String> {
    if is_network(path) {
        return Err(format!(
            "a catalog cannot live on a network share: {}",
            path.display()
        ));
    }
    Ok(())
}

/// What makes a folder a poor home for a catalog, told before it is used.
/// Only a network share is refused; the rest is the user's call.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub network: bool,
    /// The service that syncs the folder: its client uploads and holds the
    /// database's files while the server writes them, and can bring back an
    /// older copy of one.
    pub cloud: Option<String>,
    /// A Windows folder Controlled Folder Access guards: when it is on,
    /// `postgres.exe` needs allowing too, since it writes the store.
    pub protected: bool,
    /// The disk's format, when PostgreSQL cannot keep its files on it: exFAT,
    /// FAT and NTFS on macOS and Linux give every file the same open
    /// permissions, and the server refuses such a data directory.
    pub file_system: Option<String>,
}

/// [`Placement`] of `path`, or of its nearest existing parent.
pub fn placement(path: &Path) -> Placement {
    let path = existing_ancestor(path);
    Placement {
        network: on_network(&path),
        cloud: cloud_service(&path),
        protected: protected_folder(&path),
        file_system: (!cfg!(windows))
            .then(|| mount_of(&path))
            .flatten()
            .map(|(_, file_system)| file_system)
            .filter(|file_system| unfit_file_system(file_system)),
    }
}

/// `path` as far as it exists, with links resolved where they are links.
fn existing_ancestor(path: &Path) -> PathBuf {
    let existing = path
        .ancestors()
        .find(|ancestor| ancestor.exists())
        .unwrap_or(path);
    if cfg!(windows) {
        return existing.to_path_buf();
    }
    existing
        .canonicalize()
        .unwrap_or_else(|_| existing.to_path_buf())
}

/// A network share, also where the volume enumeration leaves it out (Linux).
fn on_network(path: &Path) -> bool {
    crate::volume_kind::is_network_path(path)
        || (cfg!(target_os = "linux")
            && mount_of(path).is_some_and(|(mount, file_system)| {
                crate::volume_kind::classify(&mount, false, &file_system)
                    == crate::volume_kind::VolumeKind::Network
            }))
}

/// The mount that holds `path` and its file system. Linux reads the mount
/// table, which lists the network mounts the volume enumeration leaves out.
#[cfg(target_os = "linux")]
fn mount_of(path: &Path) -> Option<(PathBuf, String)> {
    use std::os::unix::ffi::OsStringExt;
    // Mount points escape space, tab, newline and backslash as \ooo octal.
    fn unescape(field: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(field.len());
        let mut rest = field;
        while let [first, tail @ ..] = rest {
            if *first == b'\\'
                && let [a, b, c, after @ ..] = tail
                && let Some(byte) = std::str::from_utf8(&[*a, *b, *c])
                    .ok()
                    .and_then(|octal| u8::from_str_radix(octal, 8).ok())
            {
                bytes.push(byte);
                rest = after;
                continue;
            }
            bytes.push(*first);
            rest = tail;
        }
        bytes
    }
    std::fs::read("/proc/self/mounts")
        .ok()?
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut fields = line.split(|byte| *byte == b' ').skip(1);
            let mount = PathBuf::from(std::ffi::OsString::from_vec(unescape(fields.next()?)));
            Some((mount, String::from_utf8_lossy(fields.next()?).into_owned()))
        })
        .filter(|(mount, _)| path.starts_with(mount))
        .max_by_key(|(mount, _)| mount.components().count())
}

#[cfg(not(target_os = "linux"))]
fn mount_of(path: &Path) -> Option<(PathBuf, String)> {
    redlnx_catalog::media_watcher::mounted_volume_info()
        .into_iter()
        .find(|volume| path.starts_with(&volume.mount_path))
        .map(|volume| (volume.mount_path, volume.file_system))
}

fn unfit_file_system(file_system: &str) -> bool {
    const NO_UNIX_PERMISSIONS: [&str; 12] = [
        "exfat",
        "msdos",
        "vfat",
        "fat",
        "fat16",
        "fat32",
        "ntfs",
        "ntfs3",
        "fuseblk",
        "ufsd_ntfs",
        "tuxera_ntfs",
        "fuse.exfat",
    ];
    NO_UNIX_PERMISSIONS.contains(&file_system.to_ascii_lowercase().as_str())
}

/// `path` is `root` or inside it; Windows paths compare without case.
fn is_within(path: &Path, root: &Path) -> bool {
    if !cfg!(windows) {
        return path.starts_with(root);
    }
    let path = path.to_string_lossy().to_lowercase().replace('/', "\\");
    let root = root.to_string_lossy().to_lowercase().replace('/', "\\");
    let root = root.trim_end_matches('\\');
    path == root || path.starts_with(&format!("{root}\\"))
}

/// The sync service whose folder holds `path`: OneDrive by its own roots on
/// Windows, the File Provider and iCloud Drive folders on macOS, and the
/// plain folders sync clients name after themselves.
fn cloud_service(path: &Path) -> Option<String> {
    #[cfg(windows)]
    for variable in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        if let Some(root) = std::env::var_os(variable).filter(|root| !root.is_empty())
            && is_within(path, Path::new(&root))
        {
            return Some("OneDrive".to_string());
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::home_dir() {
        let library = home.join("Library");
        if let Ok(rest) = path.strip_prefix(library.join("CloudStorage")) {
            // Folders are named `<Provider>-<account>`, as `OneDrive-Personal`.
            let folder = rest.components().next()?.as_os_str().to_string_lossy();
            let provider = folder.split('-').next().unwrap_or(&folder);
            return Some(match provider {
                "GoogleDrive" => "Google Drive".to_string(),
                provider => provider.to_string(),
            });
        }
        let icloud = library.join("Mobile Documents");
        if path.starts_with(&icloud)
            || ["Desktop", "Documents"].iter().any(|folder| {
                path.starts_with(home.join(folder))
                    && icloud.join("com~apple~CloudDocs").join(folder).is_dir()
            })
        {
            return Some("iCloud Drive".to_string());
        }
    }
    path.components().find_map(|component| {
        let name = component.as_os_str().to_string_lossy().to_lowercase();
        // Business accounts add the team: `OneDrive - Name`, `Dropbox (Name)`.
        let name = name
            .split_once([' ', '-', '('])
            .filter(|(service, _)| matches!(*service, "onedrive" | "dropbox"))
            .map_or(name.as_str(), |(service, _)| service);
        let service = match name {
            "onedrive" => "OneDrive",
            "dropbox" => "Dropbox",
            "google drive" | "my drive" => "Google Drive",
            "icloud drive" | "iclouddrive" => "iCloud Drive",
            "pclouddrive" => "pCloud",
            "nextcloud" => "Nextcloud",
            _ => return None,
        };
        Some(service.to_string())
    })
}

/// A folder Controlled Folder Access guards: the user's Documents, Pictures,
/// Videos, Music, Desktop and Favorites, and the ones OneDrive took over.
fn protected_folder(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    const GUARDED: [&str; 6] = [
        "Documents",
        "Pictures",
        "Videos",
        "Music",
        "Desktop",
        "Favorites",
    ];
    let roots = std::env::home_dir().into_iter().chain(
        std::env::var_os("OneDrive")
            .filter(|root| !root.is_empty())
            .map(PathBuf::from),
    );
    roots
        .flat_map(|root| GUARDED.map(|folder| root.join(folder)))
        .any(|guarded| is_within(path, &guarded))
}

fn is_catalog(path: &Path) -> bool {
    path.is_dir()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(CATALOG_EXT))
}

/// Make `path` the catalog of the next start.
pub fn open(path: &Path) -> Result<(), String> {
    if !is_catalog(path) {
        return Err(format!(
            "{} is not a RedLnx catalog (a .{CATALOG_EXT} folder)",
            path.display()
        ));
    }
    refuse_network(path)?;
    write_pointer(&Pointer {
        path: Some(path.to_string_lossy().into_owned()),
        left_behind: None,
    })
}

/// A new catalog `<parent>/<name>.redlnxcatalog`, made the catalog of the next
/// start. It takes the user's looks and export setup from the catalog open, if
/// any ([`USER_ASSETS`]).
pub fn create(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(format!("{name:?} cannot name a folder"));
    }
    refuse_network(parent)?;
    let path = parent.join(format!("{name}.{CATALOG_EXT}"));
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    std::fs::create_dir_all(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if let Some(from) = root() {
        for entry in USER_ASSETS {
            let source = from.join(entry);
            if source.exists() {
                copy_tree(&source, &path.join(entry), &mut |_| {})?;
            }
        }
    }
    open(&path)?;
    Ok(path)
}

/// Copy progress, in bytes.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveProgress {
    pub done: u64,
    pub total: u64,
}

/// Move the open catalog into `parent`, with its store already stopped: a
/// rename when the folder stays on its volume, else a copy checked file by file
/// whose original is removed only after the copy has opened. The moved catalog
/// is the catalog of the next start.
pub fn move_into(parent: &Path, progress: &mut dyn FnMut(MoveProgress)) -> Result<PathBuf, String> {
    let from = root().ok_or("no catalog is open")?;
    move_catalog(
        &pointer_path(),
        &from,
        parent,
        &|from, to| std::fs::rename(from, to),
        &|path| on_network(&existing_ancestor(path)),
        progress,
    )
}

/// [`move_into`] of the catalog `from`, with the pointer file, the rename and the
/// network check given.
fn move_catalog(
    pointer: &Path,
    from: &Path,
    parent: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
    is_network: &dyn Fn(&Path) -> bool,
    progress: &mut dyn FnMut(MoveProgress),
) -> Result<PathBuf, String> {
    let name = from.file_name().ok_or("the catalog folder has no name")?;
    let to = parent.join(name);
    if to.exists() {
        return Err(format!("{} already exists", to.display()));
    }
    if parent.starts_with(from) {
        return Err("a catalog cannot move inside itself".to_string());
    }
    refuse_if(parent, is_network)?;
    // The store's server may outlive its grace period, and a copy of a live
    // database is unusable: refuse. The next start reclaims the server, and
    // the move can be retried.
    if from
        .join("library")
        .join("data")
        .join("postmaster.pid")
        .exists()
    {
        return Err(
            "the catalog's database is still running: restart RedLnx, then move it".to_string(),
        );
    }
    if rename(from, &to).is_ok() {
        write_pointer_at(
            pointer,
            &Pointer {
                path: Some(to.to_string_lossy().into_owned()),
                left_behind: None,
            },
        )?;
        return Ok(to);
    }
    let total = tree_size(from)?;
    let mut done = 0;
    let copied = copy_tree(from, &to, &mut |bytes| {
        done += bytes;
        progress(MoveProgress { done, total });
    })
    .and_then(|()| same_tree(from, &to));
    if let Err(error) = copied {
        let _ = std::fs::remove_dir_all(&to);
        return Err(error);
    }
    write_pointer_at(
        pointer,
        &Pointer {
            path: Some(to.to_string_lossy().into_owned()),
            left_behind: Some(from.to_string_lossy().into_owned()),
        },
    )?;
    Ok(to)
}

/// After the catalog opened: the folder a move copied it from goes. Only a
/// catalog folder is ever removed, and never the one open.
pub fn remove_left_behind() {
    remove_left_behind_at(&pointer_path(), root().as_deref());
}

/// [`remove_left_behind`] with the pointer file and the catalog open given.
fn remove_left_behind_at(pointer_file: &Path, open: Option<&Path>) {
    let mut pointer = read_pointer_at(pointer_file);
    let Some(old) = pointer.left_behind.take().map(PathBuf::from) else {
        return;
    };
    if is_catalog(&old) && open.is_some_and(|open| open != old) {
        match std::fs::remove_dir_all(&old) {
            Ok(()) => tracing::info!("moved catalog: removed {}", old.display()),
            Err(error) => {
                tracing::warn!("moved catalog: {} stays: {error}", old.display());
                return;
            }
        }
    }
    if let Err(error) = write_pointer_at(pointer_file, &pointer) {
        tracing::warn!("catalog pointer: {error}");
    }
}

fn tree_size(dir: &Path) -> Result<u64, String> {
    let mut total = 0;
    for entry in std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))? {
        let entry = entry.map_err(|error| error.to_string())?;
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            total += tree_size(&entry.path())?;
        } else {
            total += entry.metadata().map_err(|error| error.to_string())?.len();
        }
    }
    Ok(total)
}

/// Copy a file or a folder tree; `copied` hears the bytes of each file. Each
/// file is synced and read back against the source's digest before it counts
/// (`content_identity::copy_verified`): a move removes the original.
fn copy_tree(from: &Path, to: &Path, copied: &mut dyn FnMut(u64)) -> Result<(), String> {
    if from.is_file() {
        let (bytes, _) = redlnx_core::content_identity::copy_verified(from, to, None)
            .map_err(|error| format!("{} → {}: {error}", from.display(), to.display()))?;
        copied(bytes);
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|error| format!("{}: {error}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|error| format!("{}: {error}", from.display()))? {
        let entry = entry.map_err(|error| error.to_string())?;
        copy_tree(&entry.path(), &to.join(entry.file_name()), copied)?;
    }
    Ok(())
}

/// Every file of `from` is in `to` with the same size.
fn same_tree(from: &Path, to: &Path) -> Result<(), String> {
    for entry in std::fs::read_dir(from).map_err(|error| format!("{}: {error}", from.display()))? {
        let entry = entry.map_err(|error| error.to_string())?;
        let source = entry.path();
        let copy = to.join(entry.file_name());
        if source.is_dir() {
            same_tree(&source, &copy)?;
            continue;
        }
        let expected = entry.metadata().map_err(|error| error.to_string())?.len();
        let found = std::fs::metadata(&copy).map(|meta| meta.len()).ok();
        if found != Some(expected) {
            return Err(format!("{} did not copy whole", source.display()));
        }
    }
    Ok(())
}
