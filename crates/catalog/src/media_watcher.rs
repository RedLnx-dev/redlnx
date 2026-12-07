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

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use sysinfo::Disks;
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInserted {
    pub device_id: String,
    pub mount_path: PathBuf,
    pub label: String,
    pub capacity: u64,
}

#[derive(Debug, Error)]
pub enum MediaWatcherError {
    #[error("media watcher receiver is no longer available")]
    ReceiverClosed,
}

pub trait MediaWatcher: Send {
    fn poll(&mut self) -> Result<Vec<MediaInserted>, MediaWatcherError>;
}

pub fn forward_media_events(
    watcher: &mut dyn MediaWatcher,
    sender: &Sender<MediaInserted>,
) -> Result<usize, MediaWatcherError> {
    let events = watcher.poll()?;
    let count = events.len();
    for event in events {
        sender
            .send(event)
            .map_err(|_| MediaWatcherError::ReceiverClosed)?;
    }
    Ok(count)
}

struct PollingMediaWatcher {
    known: BTreeMap<PathBuf, MediaInserted>,
}

impl PollingMediaWatcher {
    fn new() -> Self {
        Self {
            known: mounted_media(),
        }
    }

    fn poll(&mut self) -> Vec<MediaInserted> {
        let current = mounted_media();
        let inserted = current
            .iter()
            .filter(|(mount_path, _)| !self.known.contains_key(*mount_path))
            .map(|(_, media)| media.clone())
            .collect();
        self.known = current;
        inserted
    }
}

/// Mounted volumes in mount-point order, the same enumeration the watcher polls
/// for insertions. Shared so the import browser lists exactly the volumes an
/// insertion event can arrive from.
pub fn mounted_volumes() -> Vec<MediaInserted> {
    mounted_media().into_values().collect()
}

/// One mounted volume as the OS describes it: where it is, what it is called,
/// how full it is, and the two flags a caller needs to tell a card or a share
/// from the machine's own disk.
///
/// The same `sysinfo` enumeration [`mounted_volumes`] polls. A snapshot:
/// capacity moves, so callers re-read instead of caching. On Windows `sysinfo`
/// lists only fixed and removable drives: a mapped network drive is absent, so
/// the list is not exhaustive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VolumeInfo {
    pub mount_path: PathBuf,
    pub label: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub removable: bool,
    pub file_system: String,
}

/// Mounted volumes with capacity and media flags, deepest mount first so a
/// caller resolving "which volume holds this path" can take the first prefix
/// match instead of sorting (a nested mount must win over its parent).
pub fn mounted_volume_info() -> Vec<VolumeInfo> {
    // The list only fails on a platform sysinfo does not support: no volumes.
    let mut volumes: Vec<VolumeInfo> = Disks::new_with_refreshed_list()
        .iter()
        .flatten()
        .filter(|disk| !disk.mount_point().as_os_str().is_empty())
        .map(|disk| VolumeInfo {
            mount_path: disk.mount_point().to_path_buf(),
            label: volume_label(disk.mount_point(), disk.name()),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
            removable: disk.is_removable(),
            file_system: disk.file_system().to_string_lossy().to_string(),
        })
        .collect();
    volumes.sort_by_key(|volume| std::cmp::Reverse(volume.mount_path.components().count()));
    volumes
}

fn volume_label(mount: &std::path::Path, name: &std::ffi::OsStr) -> String {
    let label = name.to_string_lossy();
    if label.trim().is_empty() || label.starts_with("/dev/") {
        return mount
            .file_name()
            .unwrap_or(mount.as_os_str())
            .to_string_lossy()
            .into_owned();
    }
    label.trim().to_string()
}

fn mounted_media() -> BTreeMap<PathBuf, MediaInserted> {
    Disks::new_with_refreshed_list()
        .iter()
        .flatten()
        .filter(|disk| !disk.mount_point().as_os_str().is_empty())
        .map(|disk| {
            let mount_path = disk.mount_point().to_path_buf();
            let label = volume_label(disk.mount_point(), disk.name());
            let capacity = disk.total_space();
            let identity_label = if label.is_empty() {
                "unlabeled".to_string()
            } else {
                label.to_lowercase()
            };
            let media = MediaInserted {
                device_id: format!("{identity_label}:{capacity}"),
                mount_path: mount_path.clone(),
                label,
                capacity,
            };
            (mount_path, media)
        })
        .collect()
}

#[cfg(target_os = "windows")]
struct WindowsMediaWatcher(PollingMediaWatcher);

#[cfg(target_os = "windows")]
impl MediaWatcher for WindowsMediaWatcher {
    fn poll(&mut self) -> Result<Vec<MediaInserted>, MediaWatcherError> {
        Ok(self.0.poll())
    }
}

#[cfg(target_os = "linux")]
struct LinuxMediaWatcher(PollingMediaWatcher);

#[cfg(target_os = "linux")]
impl MediaWatcher for LinuxMediaWatcher {
    fn poll(&mut self) -> Result<Vec<MediaInserted>, MediaWatcherError> {
        Ok(self.0.poll())
    }
}

#[cfg(target_os = "macos")]
struct MacOsMediaWatcher(PollingMediaWatcher);

#[cfg(target_os = "macos")]
impl MediaWatcher for MacOsMediaWatcher {
    fn poll(&mut self) -> Result<Vec<MediaInserted>, MediaWatcherError> {
        Ok(self.0.poll())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
struct UnsupportedMediaWatcher;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
impl MediaWatcher for UnsupportedMediaWatcher {
    fn poll(&mut self) -> Result<Vec<MediaInserted>, MediaWatcherError> {
        Ok(Vec::new())
    }
}

pub fn system_media_watcher() -> Box<dyn MediaWatcher> {
    #[cfg(target_os = "windows")]
    return Box::new(WindowsMediaWatcher(PollingMediaWatcher::new()));

    #[cfg(target_os = "linux")]
    return Box::new(LinuxMediaWatcher(PollingMediaWatcher::new()));

    #[cfg(target_os = "macos")]
    return Box::new(MacOsMediaWatcher(PollingMediaWatcher::new()));

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    Box::new(UnsupportedMediaWatcher)
}
