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

//! Volume classification for the library sidebar: the machine's own disk, or
//! an external drive / card / NAS.
//!
//! The facts come from `redlnx_catalog::media_watcher` (the shared `sysinfo`
//! enumeration); this module interprets them and adds two things it lacks:
//!
//! - **Windows bus type.** A USB SSD reports `DRIVE_FIXED`, which `sysinfo`
//!   maps to `removable == false`. `IOCTL_STORAGE_QUERY_PROPERTY` on the volume
//!   handle says USB / 1394 / SD / MMC instead. The handle is opened with zero
//!   desired access: no elevation, no data access.
//! - **Volumes the enumeration omits.** On Windows `sysinfo` lists only fixed
//!   and removable drives, so a mapped NAS is absent; [`classify_unlisted`]
//!   answers from the drive type.
//!
//! Every failure degrades to [`VolumeKind::Internal`]: a wrong "external" badge
//! on a system disk is worse than a missing one.

use std::path::Path;

/// Filesystems that mean "this data lives on another machine". Matched
/// case-insensitively against whatever name the OS reports.
const NETWORK_FS: [&str; 10] = [
    "nfs",
    "nfs4",
    "cifs",
    "smb",
    "smb2",
    "smb3",
    "smbfs",
    "afs",
    "fuse.sshfs",
    "webdav",
];

/// Mount points where an OS parks media that is not the system disk.
const EXTERNAL_ROOTS: [&str; 4] = ["/Volumes", "/media", "/run/media", "/mnt"];

/// What a mount point *is*, from the user's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VolumeKind {
    Internal,
    External,
    Removable,
    Network,
}

/// Classify a volume the OS enumeration knows about.
pub fn classify(mount: &Path, removable: bool, file_system: &str) -> VolumeKind {
    if is_network_fs(file_system) {
        return VolumeKind::Network;
    }
    if removable {
        return VolumeKind::Removable;
    }
    if let Some(kind) = bus_refinement(mount) {
        return kind;
    }
    if is_external_mount_path(mount) {
        return VolumeKind::External;
    }
    VolumeKind::Internal
}

/// Classify a volume the OS enumeration left out — on Windows that is every
/// network drive, elsewhere any mount `sysinfo` filtered away.
pub fn classify_unlisted(mount: &Path) -> VolumeKind {
    if let Some(kind) = drive_type_kind(mount) {
        return kind;
    }
    if is_unc_path(mount) {
        return VolumeKind::Network;
    }
    if is_external_mount_path(mount) {
        return VolumeKind::External;
    }
    VolumeKind::Internal
}

/// `path` is on another machine's disk (a share, a NAS mapped to a letter):
/// the volume that holds it, or the drive type when the enumeration omits it.
pub fn is_network_path(path: &Path) -> bool {
    let mounts = redlnx_catalog::media_watcher::mounted_volume_info();
    let kind = match mounts
        .iter()
        .find(|volume| path.starts_with(&volume.mount_path))
    {
        Some(volume) => classify(&volume.mount_path, volume.removable, &volume.file_system),
        None => classify_unlisted(&redlnx_catalog::availability::volume_root(
            &redlnx_catalog::dedup::volume_key(path),
        )),
    };
    kind == VolumeKind::Network
}

fn is_network_fs(file_system: &str) -> bool {
    let value = file_system.trim().to_ascii_lowercase();
    NETWORK_FS.contains(&value.as_str())
}

fn is_unc_path(mount: &Path) -> bool {
    let text = mount.to_string_lossy();
    text.starts_with("\\\\") || text.starts_with("//")
}

fn is_external_mount_path(mount: &Path) -> bool {
    EXTERNAL_ROOTS
        .iter()
        .any(|root| mount.starts_with(root) && mount != Path::new(root))
}

#[cfg(not(windows))]
fn bus_refinement(_mount: &Path) -> Option<VolumeKind> {
    None
}

#[cfg(not(windows))]
fn drive_type_kind(_mount: &Path) -> Option<VolumeKind> {
    None
}

#[cfg(windows)]
fn bus_refinement(mount: &Path) -> Option<VolumeKind> {
    bus_kind(mount)
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `GetDriveTypeW` verdict for a mount the enumeration skipped. The trailing
/// separator is required: without it the call answers for the current
/// directory of that drive instead of the drive.
#[cfg(windows)]
fn drive_type_kind(mount: &Path) -> Option<VolumeKind> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows_sys::Win32::System::WindowsProgramming::{
        DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE,
    };

    let text = mount.to_string_lossy().into_owned();
    let root = wide(&if text.ends_with('\\') || text.ends_with('/') {
        text
    } else {
        format!("{text}\\")
    });
    // SAFETY: `root` is a NUL-terminated UTF-16 buffer that outlives the call.
    match unsafe { GetDriveTypeW(root.as_ptr()) } {
        DRIVE_REMOTE => Some(VolumeKind::Network),
        DRIVE_REMOVABLE | DRIVE_CDROM => Some(VolumeKind::Removable),
        DRIVE_FIXED => bus_kind(mount).or(Some(VolumeKind::Internal)),
        _ => None,
    }
}

/// Bus type behind a drive letter, or `None` when it cannot be read (not a
/// letter, no handle, IOCTL refused) — the caller then keeps its own verdict.
#[cfg(windows)]
fn bus_kind(mount: &Path) -> Option<VolumeKind> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        BusType1394, BusTypeMmc, BusTypeSd, BusTypeUsb, CreateFileW, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
        STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
    };

    let letter = mount.to_string_lossy();
    let letter = letter.trim_end_matches(['\\', '/']);
    if letter.len() != 2 || !letter.ends_with(':') {
        return None;
    }
    let device = wide(&format!(r"\\.\{letter}"));
    // SAFETY: NUL-terminated device path; zero desired access means the call
    // only identifies the volume and never reads or writes its data.
    let handle = unsafe {
        CreateFileW(
            device.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return None;
    }
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut descriptor = STORAGE_DEVICE_DESCRIPTOR::default();
    let mut written = 0u32;
    // SAFETY: both buffers are owned stack values whose byte sizes are passed
    // verbatim, and the handle is the one just opened.
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast::<c_void>(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            (&raw mut descriptor).cast::<c_void>(),
            std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            &raw mut written,
            std::ptr::null_mut(),
        )
    };
    // SAFETY: `handle` is a live handle from CreateFileW, closed exactly once.
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return None;
    }
    // Compared, not matched: the windows-sys bus constants are camelCase, and a
    // camelCase constant in a pattern trips `non_upper_case_globals`.
    let bus = descriptor.BusType;
    if bus == BusTypeUsb || bus == BusType1394 {
        Some(VolumeKind::External)
    } else if bus == BusTypeSd || bus == BusTypeMmc {
        Some(VolumeKind::Removable)
    } else {
        None
    }
}
