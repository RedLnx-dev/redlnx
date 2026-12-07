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

//! The content-identity hash: BLAKE3-256 over the full file content,
//! streaming. Collection membership and provenance survive rename/move through
//! it. `file.content_fingerprint` stores the raw digest; canonical files carry
//! the tagged text `blake3:<hex64>` (codec in `redlnx_common::fingerprint`,
//! re-exported here).
//!
//! Not the `u64` head+tail sampling key of `cache_identity.rs`: that is a cache
//! key whose collisions cost a thumbnail; membership and provenance tolerate
//! none. The two never mix.
//!
//! It reads the whole file: at ingest, and in the resumable backfill queue
//! for older rows (`redlnx_catalog::fingerprint`).

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub use redlnx_common::fingerprint::{FINGERPRINT_ALGO_BLAKE3, parse_fingerprint, tag_fingerprint};

/// Bytes [`ends_signature`] reads at each end of a file.
const ENDS_SAMPLE: u64 = 64 * 1024;

/// BLAKE3-256 over a file's length and its first and last 64 KiB, stored in
/// `file.ends_signature`: the catalog finds the photo an incoming file repeats
/// without the incoming file being read whole. A photo's head carries its
/// capture metadata and the start of its image data, its tail the end of it.
/// It decides only that an import may skip a photo the catalog already holds;
/// membership, provenance and relinking stay on [`fingerprint_file`].
pub fn ends_signature(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&len.to_le_bytes());
    let head = std::io::copy(&mut (&mut file).take(ENDS_SAMPLE), &mut hasher)?;
    file.seek(SeekFrom::Start(len.saturating_sub(ENDS_SAMPLE).max(head)))?;
    std::io::copy(&mut file.take(ENDS_SAMPLE), &mut hasher)?;
    Ok(hasher.finalize().as_bytes().to_vec())
}

/// Streaming BLAKE3-256 of the full file content — the raw digest bytes as
/// stored in `file.content_fingerprint`. 1 MiB buffered reads, single-threaded
/// so the UI keeps priority; scheduling belongs to the caller.
pub fn fingerprint_file(path: &Path) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut reader = std::io::BufReader::with_capacity(1 << 20, file);
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut reader, &mut hasher)?;
    Ok(hasher.finalize().as_bytes().to_vec())
}

/// [`fingerprint_file`] for a pass over many photos (import, duplicate check,
/// identity backfill). On Linux it reads past the page cache, which is the
/// ceiling of a cached pass and evicts what the app keeps cached: measured on
/// an NVMe over 150 RAFs, 4.6 GB/s on 7 threads against 1.6 GB/s cached.
/// Windows and macOS keep the cached read until measured there: their
/// uncached reads lose the cache manager's read-ahead, the reason the
/// read-back verification of copies is the slow setting on Windows.
pub fn fingerprint_photo(path: &Path) -> std::io::Result<Vec<u8>> {
    if cfg!(target_os = "linux")
        && let Ok(Some(digest)) = fingerprint_file_uncached(path)
    {
        return Ok(digest);
    }
    fingerprint_file(path)
}

/// [`fingerprint_file`] in the tagged on-file form (`blake3:<hex64>`).
pub fn fingerprint_file_tagged(path: &Path) -> std::io::Result<String> {
    Ok(tag_fingerprint(&fingerprint_file(path)?))
}

/// The same BLAKE3-256 identity over an in-memory byte slice, tagged form,
/// for content already in hand (e.g. a canonical serialization).
pub fn fingerprint_bytes_tagged(bytes: &[u8]) -> String {
    tag_fingerprint(blake3::hash(bytes).as_bytes())
}

/// Copy `source` to `target` and prove the bytes arrived, returning their length
/// and identity. The temporary sits beside the target, so the publishing
/// rename never crosses a volume. A target already holding the same identity
/// is accepted, which makes an interrupted transfer resumable. `expected` is
/// the identity recorded before the transfer; a mismatch means the source
/// changed.
pub fn copy_verified(
    source: &Path,
    target: &Path,
    expected: Option<&[u8]>,
) -> Result<(u64, Vec<u8>), String> {
    copy_with_durability(source, target, expected, CopyDurability::Immediate)
}

/// When a copy is durable, relative to [`copy_verified`] returning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyDurability {
    /// Synced and re-read from the temporary before publication: the copy is
    /// published, durable and intact on return. Required while the source is
    /// about to be removed.
    Immediate,
    /// [`Immediate`](Self::Immediate) without the re-read: hashed as it
    /// streams and synced before publication, never read back.
    Synced,
    /// [`Immediate`](Self::Immediate) whose re-read bypasses the OS cache, so
    /// it proves what the destination medium returns. Where the platform or
    /// filesystem refuses the bypass it degrades to the cached re-read, which
    /// [`copy_read_back`] reports.
    ReadBack,
    /// Written and hashed through the OS cache, then left at [`part_path`]: no
    /// sync, no re-read. The caller owes a [`publish_deferred`] per batch
    /// before relying on the target, so a target path only ever holds a
    /// complete, durable file; while the source survives, a lost part file
    /// is a repeatable transfer.
    Deferred,
}

/// The temporary a copy to `target` is staged in, beside it.
pub fn part_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "photo".to_string());
    target.with_file_name(format!(".{file_name}.redlnx-part"))
}

/// [`copy_verified`] with an explicit durability policy. A target already
/// holding the same identity is accepted under either policy and needs no
/// publication.
pub fn copy_with_durability(
    source: &Path,
    target: &Path,
    expected: Option<&[u8]>,
    durability: CopyDurability,
) -> Result<(u64, Vec<u8>), String> {
    copy_inner(source, target, expected, durability).map(|(bytes, identity, _)| (bytes, identity))
}

/// [`CopyDurability::ReadBack`], also saying whether the re-read really came
/// from the medium (`true`) or went through the OS cache (`false`). A target
/// already in place is reported `false`.
pub fn copy_read_back(
    source: &Path,
    target: &Path,
    expected: Option<&[u8]>,
) -> Result<(u64, Vec<u8>, bool), String> {
    copy_inner(source, target, expected, CopyDurability::ReadBack)
}

fn copy_inner(
    source: &Path,
    target: &Path,
    expected: Option<&[u8]>,
    durability: CopyDurability,
) -> Result<(u64, Vec<u8>, bool), String> {
    let synced = durability != CopyDurability::Deferred;
    if target.exists() {
        let source_fingerprint =
            fingerprint_file(source).map_err(|error| format!("verify existing source: {error}"))?;
        if expected.is_some_and(|expected| expected != source_fingerprint) {
            return Err("source changed after duplicate scan".to_string());
        }
        let target_fingerprint = fingerprint_file(target)
            .map_err(|error| format!("verify existing destination: {error}"))?;
        if target_fingerprint == source_fingerprint {
            let bytes = std::fs::metadata(target)
                .map(|meta| meta.len())
                .map_err(|error| error.to_string())?;
            return Ok((bytes, source_fingerprint, false));
        }
        return Err(format!("destination already exists: {}", target.display()));
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = part_path(target);
    // A leftover from a killed transfer holds an unknown length: it is restarted, never continued.
    if temporary.exists() {
        let _ = std::fs::remove_file(&temporary);
    }
    let copied = (|| {
        let source_file = std::fs::File::open(source).map_err(|error| error.to_string())?;
        let temporary_file =
            std::fs::File::create(&temporary).map_err(|error| error.to_string())?;
        let mut reader = std::io::BufReader::with_capacity(1 << 20, source_file);
        let mut writer = std::io::BufWriter::with_capacity(1 << 20, temporary_file);
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0_u8; 1 << 20];
        let mut bytes = 0_u64;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|error| error.to_string())?;
            hasher.update(&buffer[..read]);
            bytes += read as u64;
        }
        writer.flush().map_err(|error| error.to_string())?;
        if synced {
            writer
                .get_ref()
                .sync_all()
                .map_err(|error| error.to_string())?;
        }
        drop(writer);
        Ok::<_, String>((bytes, hasher.finalize().as_bytes().to_vec()))
    })();
    let (bytes, source_fingerprint) = match copied {
        Ok(copied) => copied,
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
    };
    if expected.is_some_and(|expected| expected != source_fingerprint) {
        let _ = std::fs::remove_file(&temporary);
        return Err("source changed after duplicate scan".to_string());
    }
    if durability == CopyDurability::Deferred {
        return Ok((bytes, source_fingerprint, false));
    }
    let mut uncached = false;
    if durability != CopyDurability::Synced {
        let uncached_read = if durability == CopyDurability::ReadBack {
            fingerprint_file_uncached(&temporary)
        } else {
            Ok(None)
        };
        let read_back = uncached_read.and_then(|fingerprint| match fingerprint {
            Some(fingerprint) => {
                uncached = true;
                Ok(fingerprint)
            }
            None => fingerprint_file(&temporary),
        });
        let target_fingerprint = match read_back {
            Ok(fingerprint) => fingerprint,
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(error.to_string());
            }
        };
        if target_fingerprint != source_fingerprint {
            let _ = std::fs::remove_file(&temporary);
            return Err("copied file failed content verification".to_string());
        }
    }
    std::fs::rename(&temporary, target).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    if let Some(parent) = target.parent() {
        sync_directory(parent)
            .map_err(|error| format!("destination published, directory sync failed: {error}"))?;
    }
    Ok((bytes, source_fingerprint, uncached))
}

/// Hash a file with reads that bypass the OS cache, so the bytes come from the
/// medium rather than from pages a write left behind. `Ok(None)` when this
/// platform or filesystem cannot bypass the cache.
///
/// Windows (`FILE_FLAG_NO_BUFFERING`) and Linux (`O_DIRECT`) need the buffer
/// address and every request aligned to the device sector; macOS turns the
/// cache off per descriptor (`F_NOCACHE`).
pub fn fingerprint_file_uncached(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    // 4 KiB covers 512-byte and 4Kn sectors; a larger sector fails the first
    // read with the unaligned-I/O error and reports no bypass.
    const ALIGN: usize = 4096;
    const CHUNK: usize = 1 << 20;
    struct Aligned(*mut u8, std::alloc::Layout);
    impl Drop for Aligned {
        fn drop(&mut self) {
            // SAFETY: allocated below with exactly this layout.
            unsafe { std::alloc::dealloc(self.0, self.1) }
        }
    }
    let Some(mut file) = open_uncached(path)? else {
        return Ok(None);
    };
    let layout = std::alloc::Layout::from_size_align(CHUNK, ALIGN)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    // SAFETY: the layout has a non-zero size.
    let pointer = unsafe { std::alloc::alloc(layout) };
    if pointer.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    let buffer = Aligned(pointer, layout);
    // SAFETY: `buffer` owns CHUNK bytes for this whole scope; zeroed below.
    let chunk = unsafe {
        std::ptr::write_bytes(buffer.0, 0, CHUNK);
        std::slice::from_raw_parts_mut(buffer.0, CHUNK)
    };
    let mut hasher = blake3::Hasher::new();
    loop {
        // Every request is one whole aligned chunk; only the last returns short.
        let read = match file.read(chunk) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if error.raw_os_error() == Some(UNALIGNED_IO_ERROR) => return Ok(None),
            Err(error) => return Err(error),
        };
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(Some(hasher.finalize().as_bytes().to_vec()))
}

#[cfg(windows)]
const UNALIGNED_IO_ERROR: i32 = 87; // ERROR_INVALID_PARAMETER
#[cfg(unix)]
const UNALIGNED_IO_ERROR: i32 = libc::EINVAL;
#[cfg(not(any(windows, unix)))]
const UNALIGNED_IO_ERROR: i32 = -1;

#[cfg(windows)]
fn open_uncached(path: &Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING)
        .open(path)
        .map(Some)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn open_uncached(path: &Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::unix::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECT)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        // tmpfs and some FUSE filesystems refuse direct I/O at open.
        Err(error) if error.raw_os_error() == Some(libc::EINVAL) => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "macos")]
fn open_uncached(path: &Path) -> std::io::Result<Option<std::fs::File>> {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open(path)?;
    // SAFETY: fcntl on a descriptor `file` owns for the duration of the call.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) } == -1 {
        return Ok(None);
    }
    Ok(Some(file))
}

#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_os = "macos"
)))]
fn open_uncached(_path: &Path) -> std::io::Result<Option<std::fs::File>> {
    Ok(None)
}

/// Make the [`CopyDurability::Deferred`] copies of `targets` durable and
/// publish them: flush each part file, then rename it onto its target. Targets
/// without a part file (an identical file was already there) are left alone.
/// One call per batch replaces a flush per file.
pub fn publish_deferred(targets: &[PathBuf]) -> Result<(), String> {
    let mut published = Vec::new();
    for target in targets {
        let part = part_path(target);
        if !part.exists() {
            continue;
        }
        // A write handle is what FlushFileBuffers requires on Windows.
        std::fs::OpenOptions::new()
            .write(true)
            .open(&part)
            .and_then(|file| file.sync_all())
            .map_err(|error| format!("flush {}: {error}", part.display()))?;
        std::fs::rename(&part, target).map_err(|error| error.to_string())?;
        published.push(target);
    }
    #[cfg(unix)]
    {
        let parents: std::collections::BTreeSet<&Path> = published
            .iter()
            .filter_map(|target| target.parent())
            .collect();
        for parent in parents {
            sync_directory(parent).map_err(|error| {
                format!("destination published, directory sync failed: {error}")
            })?;
        }
    }
    #[cfg(not(unix))]
    let _ = published;
    Ok(())
}

#[cfg(unix)]
fn sync_directory(directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(directory).and_then(|directory| directory.sync_all())
}

#[cfg(test)]
#[path = "content_identity_tests.rs"]
mod tests;
