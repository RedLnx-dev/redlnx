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

//! Photo discovery walk, shared by the two ingress doors.
//!
//! The programmatic ingest wants every photo under its inputs and has nobody
//! waiting on it. The import UI walks for someone who is: that scan stops when
//! asked, reports how far it has got, and skips hidden directories — those hold
//! caches, configuration and version control, which is most of a home
//! directory and none of a photo library.

use std::collections::HashSet;
use std::fs::Metadata;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::ingress::{IngressReport, is_ingress_photo};

/// What a caller may bound. The observation callback fires once per visited
/// entry with the running `(found, skipped)` tally; rate limiting belongs to
/// whoever turns it into an event.
pub struct WalkOptions<'a> {
    pub skip_hidden_dirs: bool,
    pub cancelled: &'a dyn Fn() -> bool,
    pub on_entry: &'a mut dyn FnMut(usize, usize),
}

pub struct PhotoWalk<T = PathBuf> {
    pub candidates: Vec<T>,
    pub report: IngressReport,
    /// The token stopped the walk: `candidates` is a prefix of the tree, never
    /// the tree, and no count taken from it is a total.
    pub cancelled: bool,
}

/// The unbounded walk: every input, hidden directories included, no way out.
pub fn walk_all(inputs: &[PathBuf]) -> PhotoWalk {
    walk_photo_paths(
        inputs,
        WalkOptions {
            skip_hidden_dirs: false,
            cancelled: &|| false,
            on_entry: &mut |_, _| {},
        },
    )
}

/// Every entry on the volume mounted at `root`, handed to `visit` as it is
/// reached: without crossing into other mounts (a nested disk is walked from
/// its own mount, never twice; pseudo filesystems such as `/proc` are never
/// entered), without hidden directories, and without the operating system's
/// own folders at a system volume's root. `visit` gets each path and whether it
/// is a directory, and ends the walk by returning `Break`. For searches across
/// all mounted volumes.
pub fn walk_volume(root: &Path, visit: &mut dyn FnMut(&Path, bool) -> ControlFlow<()>) {
    let system_root = is_system_root(root);
    // Windows: a volume mounted in a folder is a reparse point, which an
    // unfollowed walk never enters, while the check would open a handle on
    // every folder of the disk. Elsewhere it is one stat and keeps `/proc` out.
    let entries = WalkDir::new(root)
        .same_file_system(!cfg!(windows))
        .into_iter()
        .filter_entry(|entry| {
            !is_hidden_dir(entry) && !(system_root && entry.depth() == 1 && is_system_dir(entry))
        })
        .filter_map(Result::ok);
    for entry in entries {
        if visit(entry.path(), entry.file_type().is_dir()).is_break() {
            return;
        }
    }
}

pub fn walk_photo_paths(inputs: &[PathBuf], options: WalkOptions<'_>) -> PhotoWalk {
    walk_photos(inputs, options, |path, _| path.to_path_buf())
}

/// [`walk_photo_paths`] with each photo's metadata, or why it could not be
/// read. On Windows the folder listing carries it, so a network folder pays no
/// request per file; elsewhere it is one stat.
pub fn walk_photo_files(
    inputs: &[PathBuf],
    options: WalkOptions<'_>,
) -> PhotoWalk<(PathBuf, io::Result<Metadata>)> {
    walk_photos(inputs, options, |path, entry| {
        let metadata = match entry {
            Some(entry) => entry.metadata().map_err(io::Error::from),
            None => std::fs::metadata(path),
        };
        (path.to_path_buf(), metadata)
    })
}

/// `candidate` makes one photo's item; a photo given as an input has no entry.
fn walk_photos<T>(
    inputs: &[PathBuf],
    options: WalkOptions<'_>,
    candidate: impl Fn(&Path, Option<&walkdir::DirEntry>) -> T,
) -> PhotoWalk<T> {
    let WalkOptions {
        skip_hidden_dirs,
        cancelled,
        on_entry,
    } = options;
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    let mut report = IngressReport::default();
    for input in inputs {
        if cancelled() {
            return PhotoWalk {
                candidates,
                report,
                cancelled: true,
            };
        }
        if input.is_file() {
            if is_new_photo(input, &mut seen, &mut report) {
                candidates.push(candidate(input, None));
            }
            continue;
        }
        if !input.is_dir() {
            report.failed += 1;
            continue;
        }
        let entries = WalkDir::new(input)
            .into_iter()
            .filter_entry(|entry| !skip_hidden_dirs || !is_hidden_dir(entry));
        for entry in entries {
            if cancelled() {
                return PhotoWalk {
                    candidates,
                    report,
                    cancelled: true,
                };
            }
            match entry {
                Ok(entry) if entry.file_type().is_file() => {
                    if is_new_photo(entry.path(), &mut seen, &mut report) {
                        candidates.push(candidate(entry.path(), Some(&entry)));
                    }
                }
                Ok(_) => {}
                Err(_) => report.failed += 1,
            }
            on_entry(candidates.len(), report.skipped_kind);
        }
    }
    PhotoWalk {
        candidates,
        report,
        cancelled: false,
    }
}

fn is_new_photo(path: &Path, seen: &mut HashSet<PathBuf>, report: &mut IngressReport) -> bool {
    if !is_ingress_photo(path) {
        report.skipped_kind += 1;
        return false;
    }
    seen.insert(path.to_path_buf())
}

/// Operating-system folders at the top of a system volume: thousands of
/// files, never a photo library. Only skipped when walking that volume's root.
#[cfg(windows)]
const SYSTEM_DIRS: &[&str] = &[
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "$Recycle.Bin",
    "System Volume Information",
];
#[cfg(target_os = "macos")]
const SYSTEM_DIRS: &[&str] = &[
    "System",
    "Library",
    "Applications",
    "private",
    "usr",
    "bin",
    "sbin",
];
#[cfg(not(any(windows, target_os = "macos")))]
const SYSTEM_DIRS: &[&str] = &[
    "proc", "sys", "dev", "run", "usr", "bin", "sbin", "lib", "lib32", "lib64", "etc", "boot",
    "var", "snap", "tmp", "opt",
];

/// A drive root on Windows, `/` elsewhere.
fn is_system_root(root: &Path) -> bool {
    if cfg!(windows) {
        root.parent().is_none()
    } else {
        root == Path::new("/")
    }
}

fn is_system_dir(entry: &walkdir::DirEntry) -> bool {
    entry.file_type().is_dir()
        && SYSTEM_DIRS
            .iter()
            .any(|name| entry.file_name().eq_ignore_ascii_case(name))
}

/// Depth 0 is the input itself: a scan pointed at a hidden folder walks it.
fn is_hidden_dir(entry: &walkdir::DirEntry) -> bool {
    entry.depth() > 0
        && entry.file_type().is_dir()
        && entry.file_name().to_string_lossy().starts_with('.')
}
