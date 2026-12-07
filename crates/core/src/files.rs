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

//! File utilities for finding and managing RAW and XMP files.
//!
//! Which file on disk is a photo's XMP sidecar is decided here and nowhere
//! else: the sidecar has no catalog row and is located by name alone.
//!
//! A camera RAW's sidecar is `IMG.xmp`. Every other photo (DNG, JPEG, TIFF…)
//! shares that plain name only while no photo of a higher rank has its name: a
//! camera RAW outranks a DNG, which outranks the rest. Outranked, it takes its
//! whole file name, `IMG.dng.xmp`, so its edits never land in the RAW's
//! sidecar (a DNG, JPEG or TIFF carries its own XMP inside the file, and the
//! editors that write it there write those formats no sidecar). An
//! `IMG.dng.xmp` on disk is the DNG's whatever lies beside it; an `IMG.xmp`
//! a RAW beside it owns stays the RAW's.
//!
//! Extension case is not decidable from the photo path (writers use `.xmp` or
//! `.XMP`), so an existing sidecar is found by probing, and a photo without
//! one takes the lowercase name.

use redlnx_common::Result;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};
use walkdir::WalkDir;

pub use redlnx_common::media::RAW_EXTENSIONS;

/// Find all RAW files in a directory recursively.
pub fn find_raw_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let files: Vec<PathBuf> = WalkDir::new(folder)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| {
                    let ext_lower = ext.to_lowercase();
                    RAW_EXTENSIONS.contains(&ext_lower.as_str())
                })
                .unwrap_or(false)
        })
        .map(|e| e.path().to_path_buf())
        .collect();

    Ok(files)
}

/// Pair RAW files with their corresponding XMP files.
/// Returns pairs where the XMP file exists.
pub fn pair_raw_with_xmp(raw_files: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    raw_files
        .iter()
        .filter_map(|raw| existing_sidecar_path(raw).map(|xmp| (raw.clone(), xmp)))
        .collect()
}

/// The XMP sidecar path of a photo: [`resolve_sidecar_path`].
pub fn get_xmp_path(raw_path: &Path) -> PathBuf {
    resolve_sidecar_path(raw_path)
}

/// The sidecar name a photo takes when it has none yet.
pub fn default_sidecar_path(photo_path: &Path) -> PathBuf {
    let folder = Folder::of(photo_path);
    default_in(photo_path, rank_of(photo_path), &folder)
}

/// The sidecar already on disk for `photo_path`, if any.
pub fn existing_sidecar_path(photo_path: &Path) -> Option<PathBuf> {
    let folder = Folder::of(photo_path);
    existing_in(photo_path, rank_of(photo_path), &folder)
}

/// The sidecar to read from and write to: the existing one, or the name it
/// would take.
pub fn resolve_sidecar_path(photo_path: &Path) -> PathBuf {
    let folder = Folder::of(photo_path);
    let rank = rank_of(photo_path);
    existing_in(photo_path, rank, &folder).unwrap_or_else(|| default_in(photo_path, rank, &folder))
}

/// Check if a file extension is a RAW format.
pub fn is_raw_extension(ext: &str) -> bool {
    let ext_lower = ext.to_lowercase();
    RAW_EXTENSIONS.contains(&ext_lower.as_str())
}

/// Which photo of a name owns the plain sidecar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SidecarRank {
    Other,
    Dng,
    CameraRaw,
}

fn sidecar_rank(extension: &str) -> SidecarRank {
    let extension = extension.to_ascii_lowercase();
    if extension == "dng" {
        SidecarRank::Dng
    } else if RAW_EXTENSIONS.contains(&extension.as_str()) {
        SidecarRank::CameraRaw
    } else {
        SidecarRank::Other
    }
}

fn rank_of(path: &Path) -> SidecarRank {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map_or(SidecarRank::Other, sidecar_rank)
}

fn existing_in(photo_path: &Path, rank: SidecarRank, folder: &Folder) -> Option<PathBuf> {
    if rank != SidecarRank::CameraRaw
        && let Some(own) = own_sidecar_path(photo_path).and_then(|own| on_disk(own, folder))
    {
        return Some(own);
    }
    let plain = on_disk(photo_path.with_extension("xmp"), folder)?;
    (!outranked(photo_path, rank, folder)).then_some(plain)
}

fn default_in(photo_path: &Path, rank: SidecarRank, folder: &Folder) -> PathBuf {
    own_sidecar_path(photo_path)
        .filter(|_| outranked(photo_path, rank, folder))
        .unwrap_or_else(|| photo_path.with_extension("xmp"))
}

/// The sidecar named after the photo's whole file name (`IMG.dng.xmp`).
fn own_sidecar_path(photo_path: &Path) -> Option<PathBuf> {
    let mut name = photo_path.file_name()?.to_os_string();
    name.push(".xmp");
    Some(photo_path.with_file_name(name))
}

/// `candidate` (`….xmp`) as it is spelled on disk: the two usual spellings,
/// then on Linux any case through the folder listing. Windows and macOS
/// already match any case on the first probe.
fn on_disk(candidate: PathBuf, folder: &Folder) -> Option<PathBuf> {
    if candidate.is_file() {
        return Some(candidate);
    }
    let uppercase = candidate.with_extension("XMP");
    if uppercase.is_file() {
        return Some(uppercase);
    }
    if !cfg!(target_os = "linux") {
        return None;
    }
    let key = candidate.file_stem()?.to_string_lossy().to_lowercase();
    folder.names()?.sidecars.get(&key).cloned()
}

/// Whether a photo of a higher rank than `photo_path` has its name, read
/// from the folder listing; without one (Windows and macOS do not list a
/// folder still changing), from a probe per RAW extension, which matches any
/// case there.
fn outranked(photo_path: &Path, rank: SidecarRank, folder: &Folder) -> bool {
    if rank == SidecarRank::CameraRaw {
        return false;
    }
    if let Some(names) = folder.names() {
        let Some(stem) = photo_path.file_stem() else {
            return false;
        };
        let stem = stem.to_string_lossy().to_lowercase();
        return names.ranks.get(&stem).is_some_and(|top| *top > rank);
    }
    RAW_EXTENSIONS
        .iter()
        .filter(|extension| sidecar_rank(extension) > rank)
        .any(|extension| photo_path.with_extension(extension).is_file())
}

/// A photo's folder, listed at most once per lookup.
struct Folder<'a> {
    path: Option<&'a Path>,
    names: OnceCell<Option<Arc<FolderNames>>>,
}

impl<'a> Folder<'a> {
    fn of(photo_path: &'a Path) -> Self {
        Self {
            path: photo_path.parent(),
            names: OnceCell::new(),
        }
    }

    /// Linux needs the listing to match any case, so it lists a folder still
    /// changing too; elsewhere only a settled listing is worth its cost.
    fn names(&self) -> Option<&FolderNames> {
        self.names
            .get_or_init(|| folder_names(self.path?, cfg!(target_os = "linux")))
            .as_deref()
    }
}

/// One listing of a folder: its `.xmp` files (any case) by lowercase name
/// without the extension (`img` for `IMG.XMP`, `img.dng` for
/// `IMG.DNG.xmp`), and the highest rank above [`SidecarRank::Other`] among
/// the photos of each lowercase stem.
#[derive(Default)]
struct FolderNames {
    sidecars: HashMap<String, PathBuf>,
    ranks: HashMap<String, SidecarRank>,
}

/// Folder listings already made, each valid while the folder's modification
/// time stands: creating, removing or renaming an entry moves it. Without this
/// every photo of a shoot lists the whole folder again, and an import of a
/// 2500-photo folder spends seconds before it starts.
type FolderListings = HashMap<PathBuf, (SystemTime, Arc<FolderNames>)>;
static FOLDER_NAMES: LazyLock<Mutex<FolderListings>> = LazyLock::new(Mutex::default);
const FOLDER_NAMES_MAX: usize = 256;
/// A folder modified this recently may still change within the same timestamp
/// tick (2 s on FAT), so its listing is not kept.
const SETTLED: Duration = Duration::from_secs(2);

/// The listing of `folder`, made once per change of it. A folder that is not
/// [`SETTLED`] is listed on every call when `unsettled` holds, else not at
/// all.
fn folder_names(folder: &Path, unsettled: bool) -> Option<Arc<FolderNames>> {
    let modified = std::fs::metadata(folder)
        .and_then(|meta| meta.modified())
        .ok();
    let cached = modified.and_then(|modified| {
        let cache = FOLDER_NAMES.lock().ok()?;
        let (seen, names) = cache.get(folder)?;
        (*seen == modified).then(|| names.clone())
    });
    if cached.is_some() {
        return cached;
    }
    let settled = modified.filter(|modified| modified.elapsed().is_ok_and(|age| age >= SETTLED));
    if settled.is_none() && !unsettled {
        return None;
    }
    let mut names = FolderNames::default();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((stem, extension)) = name.rsplit_once('.') else {
            continue;
        };
        let is_xmp = extension.eq_ignore_ascii_case("xmp");
        let rank = sidecar_rank(extension);
        if !is_xmp && rank == SidecarRank::Other {
            continue;
        }
        let path = entry.path();
        let is_file = entry
            .file_type()
            .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && path.is_file()));
        if !is_file {
            continue;
        }
        let stem = stem.to_lowercase();
        if is_xmp {
            names.sidecars.entry(stem).or_insert(path);
        } else {
            let top = names.ranks.entry(stem).or_insert(rank);
            *top = (*top).max(rank);
        }
    }
    let names = Arc::new(names);
    if let (Some(modified), Ok(mut cache)) = (settled, FOLDER_NAMES.lock()) {
        if cache.len() >= FOLDER_NAMES_MAX {
            cache.clear();
        }
        cache.insert(folder.to_path_buf(), (modified, names.clone()));
    }
    Some(names)
}
