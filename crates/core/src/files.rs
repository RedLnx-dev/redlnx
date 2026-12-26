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
//! Two photos of one name and rank (`IMG.jpg` and `IMG.heic`, the `IMG_1.CR2`
//! and `IMG_1.CR3` of two bodies) are told apart by what the sidecar says:
//! `crs:RawFileName` names its photo, and every sidecar RedLnx writes states it.
//! An `IMG.xmp` that names one of the two is not read by the other; one that
//! names neither is read by both. Neither writes it: each edit goes in the
//! photo's own `IMG.jpg.xmp` ([`claim_sidecar`]), which is read from then on. A
//! photo that lands beside a namesake brings its sidecar under that name
//! ([`landing_sidecar`]).
//!
//! `IMG.CR2.xmp` is also what other applications call their own file beside a
//! camera RAW: it is that RAW's sidecar only when it names it.
//!
//! Extension case is not decidable from the photo path (writers use `.xmp` or
//! `.XMP`), so an existing sidecar is found by probing, and a photo without
//! one takes the lowercase name.

use redlnx_common::Result;
use redlnx_common::canonical_io::{
    CanonicalWriteGuard, atomic_write_canonical, lock_canonical_path,
};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};
use walkdir::WalkDir;

pub use redlnx_common::media::RAW_EXTENSIONS;
use redlnx_common::media::RENDERED_EXTENSIONS;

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

/// Where [`claim_sidecar`] sends the edits of `photo_path`, without a file
/// written: the sidecar no other photo writes.
pub fn writable_sidecar_path(photo_path: &Path) -> PathBuf {
    match own_sidecar_path(photo_path) {
        // Looked for on the disk: a plain name is written only by a photo that
        // has no namesake now, not when the folder was last listed.
        Some(own) if has_twin_now(photo_path) => {
            on_disk(own.clone(), &Folder::of(photo_path)).unwrap_or(own)
        }
        _ => resolve_sidecar_path(photo_path),
    }
}

/// The sidecar to write an edit of `photo_path` to. A plain sidecar a photo of
/// the same name may read too stays as it is: this one goes on in a copy of its
/// own, dated as the original, which is still the same sidecar to whoever
/// compares. Called once the edit is settled, right before it is written.
pub fn claim_sidecar(photo_path: &Path) -> std::io::Result<PathBuf> {
    let own = writable_sidecar_path(photo_path);
    if existing_sidecar_path(photo_path).as_ref() != Some(&own) {
        claim_locked(photo_path, &lock_canonical_path(&own)?)?;
    }
    Ok(own)
}

/// [`claim_sidecar`] for a caller that holds the lock of
/// [`writable_sidecar_path`].
pub fn claim_locked(photo_path: &Path, guard: &CanonicalWriteGuard) -> std::io::Result<()> {
    let own = guard.path();
    let read = existing_sidecar_path(photo_path);
    if read.as_deref() == Some(own) {
        return Ok(());
    }
    let shared = read.map(|read| {
        Ok::<_, std::io::Error>((std::fs::metadata(&read)?.modified()?, std::fs::read(&read)?))
    });
    let shared = shared.transpose()?;
    match std::fs::read(own) {
        // Left by a write that failed after the copy.
        Ok(held) if shared.as_ref().is_some_and(|(_, bytes)| *bytes == held) => return Ok(()),
        Ok(_) => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{} is another application's", own.display()),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let Some((modified, bytes)) = shared else {
        return Ok(());
    };
    atomic_write_canonical(own, &bytes)?;
    std::fs::File::options()
        .write(true)
        .open(own)?
        .set_modified(modified)
}

/// The name the sidecar of a photo takes where the photo lands at `photo_path`,
/// `named` being the one it comes with: its own when a photo already there would
/// read a plain one too, or in its place. `held` is the sidecar where it is now: a
/// RAW reads its own only when it names the photo, and otherwise keeps the plain one.
pub fn landing_sidecar(photo_path: &Path, named: PathBuf, held: &Path) -> PathBuf {
    let lower = |path: &Path| {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().to_lowercase())
    };
    let is_plain = lower(&named) == lower(photo_path);
    let folder = Folder::of(photo_path);
    let met = is_plain
        && (outranked(photo_path, rank_of(photo_path), &folder) || has_twin_now(photo_path));
    match own_sidecar_path(photo_path) {
        Some(own)
            if met
                && (rank_of(photo_path) != SidecarRank::CameraRaw
                    || states_photo(held, photo_path)) =>
        {
            own
        }
        _ => named,
    }
}

/// Whether the sidecar at `path` says it is the one of `photo_path`: by the
/// extension, which is all that tells two photos of a name apart and what a
/// rename leaves as it was.
pub fn states_photo(path: &Path, photo_path: &Path) -> bool {
    stated_extension(path).is_some_and(|stated| Some(stated) == extension_of(photo_path))
}

/// The file name of the photo the sidecar at `path` is of, from the photos
/// beside it. `None` for a plain name several photos of a rank answer to.
pub fn photo_of_sidecar(path: &Path) -> Option<String> {
    let whole = path.with_file_name(path.file_stem()?);
    if is_photo(&whole) && whole.is_file() {
        return Some(whole.file_name()?.to_string_lossy().into_owned());
    }
    let names = listed_photos(path.parent()?, |_| true)?;
    let found = names.get(&path.file_stem()?.to_string_lossy().to_lowercase())?;
    let top = found.iter().map(|name| rank_of(Path::new(name))).max()?;
    let mut owners = found.iter().filter(|name| rank_of(Path::new(name)) == top);
    let owner = owners.next()?;
    owners.next().is_none().then(|| owner.clone())
}

/// Whether another photo beside `photo_path` reads the sidecar it reads: the
/// plain one, with no sidecar of its own.
pub fn reads_shared_sidecar(photo_path: &Path) -> bool {
    let writable = writable_sidecar_path(photo_path);
    existing_sidecar_path(photo_path).is_some_and(|read| read != writable)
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
    let own = own_sidecar_path(photo_path).and_then(|own| match rank {
        SidecarRank::CameraRaw => states_photo(&own, photo_path).then_some(own),
        _ => on_disk(own, folder),
    });
    if own.is_some() {
        return own;
    }
    let plain = on_disk(photo_path.with_extension("xmp"), folder)?;
    let of_another = || {
        outranked(photo_path, rank, folder)
            || twins(photo_path)
                .iter()
                .any(|twin| states_photo(&plain, Path::new(twin)))
    };
    (!of_another()).then_some(plain)
}

fn default_in(photo_path: &Path, rank: SidecarRank, folder: &Folder) -> PathBuf {
    own_sidecar_path(photo_path)
        .filter(|_| outranked(photo_path, rank, folder) || has_twin(photo_path))
        .unwrap_or_else(|| photo_path.with_extension("xmp"))
}

/// The lowercase extension of the photo a sidecar names (`crs:RawFileName`, as an
/// attribute or an element).
fn stated_extension(path: &Path) -> Option<String> {
    const KEY: &[u8] = b"crs:RawFileName";
    let content = std::fs::read(path).ok()?;
    let at = content
        .windows(KEY.len())
        .position(|window| window == KEY)?;
    let after = &content[at + KEY.len()..];
    let value = after.iter().position(|byte| {
        !matches!(
            byte,
            b' ' | b'\t' | b'\r' | b'\n' | b'=' | b'"' | b'\'' | b'>'
        )
    })?;
    let value = &after[value..];
    let end = value
        .iter()
        .position(|byte| matches!(byte, b'"' | b'\'' | b'<'))?;
    extension_of(Path::new(&*String::from_utf8_lossy(&value[..end])))
}

fn extension_of(path: &Path) -> Option<String> {
    Some(path.extension()?.to_string_lossy().to_lowercase())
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

fn is_photo(path: &Path) -> bool {
    extension_of(path).is_some_and(|extension| {
        RAW_EXTENSIONS.contains(&extension.as_str())
            || RENDERED_EXTENSIONS.contains(&extension.as_str())
    })
}

/// The file names of the photos of a folder, by lowercase stem.
type PhotoNames = HashMap<String, Vec<String>>;

struct ListedPhotos {
    modified: Option<SystemTime>,
    /// Good until then even in a folder that changes: writing a sidecar changes
    /// it too, and a batch would list it again at every photo.
    until: Instant,
    names: Arc<PhotoNames>,
}

/// The photos of `folder`, from a listing up to a few seconds old that `serves`
/// the question, else from one made now.
fn listed_photos(folder: &Path, serves: impl Fn(&PhotoNames) -> bool) -> Option<Arc<PhotoNames>> {
    static LISTED: LazyLock<Mutex<HashMap<PathBuf, ListedPhotos>>> = LazyLock::new(Mutex::default);
    let modified = std::fs::metadata(folder)
        .and_then(|meta| meta.modified())
        .ok();
    let kept = LISTED.lock().ok().and_then(|listed| {
        let kept = listed.get(folder)?;
        let current =
            Instant::now() < kept.until || (modified.is_some() && kept.modified == modified);
        (current && serves(&kept.names)).then(|| Arc::clone(&kept.names))
    });
    if kept.is_some() {
        return kept;
    }
    let started = Instant::now();
    let names = Arc::new(photo_names(folder)?);
    let until = Instant::now() + SETTLED.max(started.elapsed() * 20);
    if let Ok(mut listed) = LISTED.lock() {
        if listed.len() >= FOLDER_NAMES_MAX {
            listed.clear();
        }
        listed.insert(
            folder.to_path_buf(),
            ListedPhotos {
                modified,
                until,
                names: Arc::clone(&names),
            },
        );
    }
    Some(names)
}

fn photo_names(folder: &Path) -> Option<PhotoNames> {
    let mut names = PhotoNames::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        let path = Path::new(&name);
        if let Some(stem) = path.file_stem().filter(|_| is_photo(path)) {
            names
                .entry(stem.to_string_lossy().to_lowercase())
                .or_default()
                .push(name.to_string_lossy().into_owned());
        }
    }
    Some(names)
}

/// The other photos with the name and rank of `photo_path` in `names`.
fn twins_in(photo_path: &Path, names: &PhotoNames) -> Vec<String> {
    let stem = photo_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase());
    let found = stem.and_then(|stem| names.get(&stem));
    found
        .into_iter()
        .flatten()
        .filter(|name| {
            let other = Path::new(name);
            extension_of(other) != extension_of(photo_path) && rank_of(other) == rank_of(photo_path)
        })
        .cloned()
        .collect()
}

/// The photos beside `photo_path` with its name and rank. One added in the last
/// couple of seconds can be missed, never `photo_path` itself.
fn twins(photo_path: &Path) -> Vec<String> {
    let listed = photo_path.parent().and_then(|folder| {
        listed_photos(folder, |names| {
            let stem = photo_path
                .file_stem()
                .map(|stem| stem.to_string_lossy().to_lowercase());
            let beside = stem.and_then(|stem| names.get(&stem));
            let holds = beside.is_some_and(|names| {
                names
                    .iter()
                    .any(|name| extension_of(Path::new(name)) == extension_of(photo_path))
            });
            holds || !photo_path.is_file()
        })
    });
    listed.map_or_else(Vec::new, |names| twins_in(photo_path, &names))
}

fn has_twin(photo_path: &Path) -> bool {
    !twins(photo_path).is_empty()
}

/// [`has_twin`] as the disk stands. A name is probed in any case at once where
/// the file system matches it so, which costs a folder of thousands nothing;
/// elsewhere the folder is listed.
fn has_twin_now(photo_path: &Path) -> bool {
    if cfg!(target_os = "linux") {
        return photo_path
            .parent()
            .and_then(photo_names)
            .is_some_and(|names| !twins_in(photo_path, &names).is_empty());
    }
    let own = extension_of(photo_path);
    RAW_EXTENSIONS
        .iter()
        .chain(RENDERED_EXTENSIONS)
        .filter(|extension| sidecar_rank(extension) == rank_of(photo_path))
        .filter(|extension| own.as_deref() != Some(**extension))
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
