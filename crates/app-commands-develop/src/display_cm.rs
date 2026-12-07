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

// SPDX-License-Identifier: AGPL-3.0-only
//
// Display colour management (opt-in, preview only). Reads the ICC profile of
// the preview window's monitor (Windows: GetICMProfile on the window's DC;
// Linux: colord or the X11 `_ICC_PROFILE` atom) and parses its matrix
// colorants. The display tail closes on the smallest standard profile that
// contains the monitor primaries (`DisplayCmResolution::preview_profile`); a
// matrix then takes the frame to the monitor primaries, in the display shader
// before the sRGB OETF or on the host before JPEG encode. Monitor TRC is
// assumed sRGB.
//
// A colour-managed desktop (macOS, a Wayland compositor with the colour
// management protocol) already converts the sRGB preview, so it resolves to
// `SystemManaged` to avoid converting twice.
//
// Disabled, or with an unreadable, LUT-based, malformed or ~sRGB profile, the
// preview stays sRGB and unchanged. The resolution is re-read every render and
// draw (the window can change monitor) and returned as a `DisplayCmResolution`
// so UI and logs report fallbacks as such. Matrix-shaper profiles only.

#[cfg(windows)]
use std::sync::atomic::{AtomicIsize, Ordering};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::track_window;

use redlnx_render::color::{
    BRADFORD_D50_TO_D65, IDENTITY3, OutputProfile, XYZ_D65_TO_SRGB, inv3, mat3_mul_mat3,
    mat3_mul_vec3,
};
use redlnx_render::icc::IccInputError;
use redlnx_render::operators::colour::cam_odt_tables::OdtLimitProfile;
use redlnx_render::pipeline::LinearImage;

/// Keeps a near-sRGB panel (green weight -0.0138) on sRGB; wide-gamut panels miss by -0.09.
const CONTAINMENT_TOL: f32 = 0.014;

/// Handle of the window the preview is presented on, registered once by `main`
/// after window creation. `0` = no window registered (primary display).
#[cfg(windows)]
static WINDOW_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// Register the main window whose monitor drives the preview transform. Window
/// moves are picked up per render through `MonitorFromWindow` on this handle.
#[cfg(windows)]
pub fn set_window_handle(handle: isize) {
    WINDOW_HANDLE.store(handle, Ordering::Relaxed);
}

/// Outcome of resolving the monitor transform. Only [`Applied`] changes
/// pixels; every other variant is an unchanged preview with its own diagnosis.
///
/// [`Applied`]: DisplayCmResolution::Applied
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DisplayCmResolution {
    /// The monitor matrix is applied (preview only; working and export never
    /// receive it).
    Applied(MonitorColorants),
    /// The profile is a usable matrix and effectively sRGB: an sRGB frame
    /// needs no transform.
    NearIdentity(MonitorColorants),
    /// The desktop colour-manages the preview window itself and converts its
    /// sRGB pixels to the monitor profile: no transform here.
    SystemManaged,
    /// No system display profile could be read.
    NoProfile,
    /// A display profile exists but is not matrix/TRC-interpretable
    /// (LUT-based or non-RGB): the preview stays sRGB.
    UnsupportedProfile,
    /// A display profile exists but is malformed: the preview stays sRGB.
    MalformedProfile,
}

/// Monitor linear RGB -> XYZ (D50 PCS): the ICC matrix colorants as stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorColorants(Matrix3);

impl MonitorColorants {
    /// `source` linear RGB -> monitor linear RGB, through XYZ D50.
    fn matrix_from(self, source: OutputProfile) -> Option<Matrix3> {
        // sRGB keeps the published inverse, so an sRGB frame's matrix stays bit for bit.
        let source_to_xyz_d65 = if source.is_srgb() {
            inv3(&XYZ_D65_TO_SRGB)?
        } else {
            source.rgb_to_xyz()
        };
        let bradford_d65_to_d50 = inv3(&BRADFORD_D50_TO_D65)?;
        let source_to_xyz_d50 = mat3_mul_mat3(&bradford_d65_to_d50, &source_to_xyz_d65);
        let xyz_d50_to_monitor = inv3(&self.0)?;
        Some(mat3_mul_mat3(&xyz_d50_to_monitor, &source_to_xyz_d50))
    }

    /// Whether every monitor primary lies in `profile`'s chromaticity triangle,
    /// by its barycentric weights in the D50 frame the colorants are stored in.
    fn within(self, profile: OutputProfile) -> bool {
        let Some(bradford_d65_to_d50) = inv3(&BRADFORD_D50_TO_D65) else {
            return false;
        };
        let profile_to_xyz_d50 = mat3_mul_mat3(&bradford_d65_to_d50, &profile.rgb_to_xyz());
        let Some(xyz_d50_to_profile) = inv3(&profile_to_xyz_d50) else {
            return false;
        };
        let weights = mat3_mul_mat3(&xyz_d50_to_profile, &self.0);
        (0..3).all(|primary| {
            let sum: f32 = (0..3).map(|row| weights[row][primary]).sum();
            sum > 0.0 && (0..3).all(|row| weights[row][primary] / sum >= -CONTAINMENT_TOL)
        })
    }
}

/// `source` linear RGB -> linear sRGB; `None` for sRGB itself.
fn to_srgb(source: OutputProfile) -> Option<Matrix3> {
    (!source.is_srgb())
        .then(|| inv3(&source.srgb_to_output()))
        .flatten()
}

/// The matrix the presenter draws a frame closed on `source` with: to the
/// monitor when display CM is on (`monitor` resolved), to sRGB otherwise.
/// `None` draws the frame as it is.
pub fn frame_matrix(
    monitor: Option<DisplayCmResolution>,
    source: OutputProfile,
) -> Option<Matrix3> {
    match monitor {
        Some(resolution) => resolution.matrix_from(source),
        None => to_srgb(source),
    }
}

impl DisplayCmResolution {
    /// The transform that takes a frame closed on `source` to this monitor;
    /// `None` leaves it untouched. Without a usable monitor matrix a wider
    /// frame still goes back to sRGB, the space the desktop is assumed to show.
    pub fn matrix_from(self, source: OutputProfile) -> Option<Matrix3> {
        match self {
            Self::Applied(monitor) | Self::NearIdentity(monitor) => monitor
                .matrix_from(source)
                .filter(|matrix| !is_near_identity(matrix)),
            _ => to_srgb(source),
        }
    }

    /// The profile the preview's display tail closes on: the first of the ODT
    /// limit profiles (ordered from the smallest gamut to the widest) that
    /// contains the monitor primaries, Rec.2020 when none does. sRGB unless the
    /// monitor matrix is applied.
    pub fn preview_profile(self) -> OutputProfile {
        let Self::Applied(monitor) = self else {
            return OutputProfile::Srgb;
        };
        OdtLimitProfile::ALL
            .iter()
            .filter_map(|limit| OutputProfile::from_token(limit.token))
            .find(|&profile| monitor.within(profile))
            .unwrap_or(OutputProfile::Rec2020)
    }

    /// Short user-facing description of the effective state.
    pub fn label(self) -> &'static str {
        match self {
            Self::Applied(_) => "applied",
            Self::NearIdentity(_) => "sRGB — no transform needed",
            Self::SystemManaged => "applied by the system",
            Self::NoProfile => "not found — preview in sRGB",
            Self::UnsupportedProfile => "not matrix-based — preview in sRGB",
            Self::MalformedProfile => "unreadable — preview in sRGB",
        }
    }

    /// Who converts the preview into the monitor profile, for the settings
    /// page diagram.
    pub fn converter(self) -> &'static str {
        match self {
            Self::Applied(_) => "app",
            Self::SystemManaged => "system",
            Self::NearIdentity(_) => "none",
            Self::NoProfile | Self::UnsupportedProfile | Self::MalformedProfile => "unavailable",
        }
    }

    /// Whether the toggle is effectively doing what it says.
    pub fn is_effective(self) -> bool {
        matches!(
            self,
            Self::Applied(_) | Self::NearIdentity(_) | Self::SystemManaged
        )
    }
}

/// The monitor state the settings page shows under the toggle, so a fallback
/// is not reported as colour management.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayCmStatus {
    pub effective: bool,
    pub label: &'static str,
    pub converter: &'static str,
    /// The monitor profile's own name, when it could be read.
    pub profile: Option<String>,
    /// Token of the profile the preview closes on.
    pub preview_profile: &'static str,
    /// Linear-light matrices that make the sample photo on this page look as
    /// it does without and with the transform; `None` shows it untouched.
    pub unmanaged_sample: Option<[[f32; 3]; 3]>,
    pub managed_sample: Option<[[f32; 3]; 3]>,
}

#[tauri::command(async)]
pub fn display_cm_status() -> DisplayCmStatus {
    // One read of the monitor profile (GDI, a file read, a parse) for both.
    #[cfg(windows)]
    let (resolution, profile) = {
        let icc = monitor_icc_bytes();
        let profile = icc.as_deref().and_then(icc_description);
        (resolve_from_icc(icc), profile)
    };
    #[cfg(not(windows))]
    let (resolution, profile) = (resolve(), profile_name());
    let (unmanaged_sample, managed_sample) = sample_matrices(resolution);
    DisplayCmStatus {
        effective: resolution.is_effective(),
        label: resolution.label(),
        converter: resolution.converter(),
        profile,
        preview_profile: resolution.preview_profile().token(),
        unmanaged_sample,
        managed_sample,
    }
}

type Matrix3 = [[f32; 3]; 3];

/// The settings page is a webview, and webviews disagree on colour: WebView2
/// converts page images to the monitor profile, WebKitGTK sends them as they
/// are. So on Windows the raw photo already looks managed and the unmanaged
/// look is rebuilt with the inverse; on Linux the raw photo is the unmanaged
/// look and the managed one gets the transform.
fn sample_matrices(resolution: DisplayCmResolution) -> (Option<Matrix3>, Option<Matrix3>) {
    // The sample is an sRGB image.
    let Some(matrix) = resolution.matrix_from(OutputProfile::Srgb) else {
        return (None, None);
    };
    if cfg!(windows) {
        (inv3(&matrix), None)
    } else {
        (None, Some(matrix))
    }
}

#[cfg(not(windows))]
fn profile_name() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        linux::profile_name()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn icc_description(bytes: &[u8]) -> Option<String> {
    redlnx_render::icc::parse_input_profile(bytes)
        .ok()?
        .description
}

/// Resolve the monitor transform for the registered preview window.
pub fn resolve() -> DisplayCmResolution {
    #[cfg(windows)]
    {
        resolve_from_icc(monitor_icc_bytes())
    }
    #[cfg(target_os = "linux")]
    {
        linux::current()
    }
    // WKWebView draws the untagged preview as sRGB and ColorSync converts it
    // to the profile of the screen the window is on.
    #[cfg(target_os = "macos")]
    {
        DisplayCmResolution::SystemManaged
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        resolve_from_icc(None)
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn resolve_from_icc(icc: Option<Vec<u8>>) -> DisplayCmResolution {
    let Some(bytes) = icc else {
        return DisplayCmResolution::NoProfile;
    };
    match redlnx_render::icc::parse_input_profile(&bytes) {
        Err(IccInputError::Unsupported(_)) => DisplayCmResolution::UnsupportedProfile,
        Err(IccInputError::Malformed(_)) => DisplayCmResolution::MalformedProfile,
        Ok(profile) => {
            let monitor = MonitorColorants(profile.rgb_to_xyz_d50);
            // A profile that is effectively sRGB needs no transform.
            match monitor.matrix_from(OutputProfile::Srgb) {
                Some(matrix) if !is_near_identity(&matrix) => DisplayCmResolution::Applied(monitor),
                _ => DisplayCmResolution::NearIdentity(monitor),
            }
        }
    }
}

fn is_near_identity(m: &[[f32; 3]; 3]) -> bool {
    (0..3).all(|i| (0..3).all(|j| (m[i][j] - IDENTITY3[i][j]).abs() < 2e-3))
}

/// Apply display colour management to a preview image when `enabled` and a
/// usable monitor profile exists; otherwise return it unchanged. The image is
/// display-linear in `source`, the profile the preview tail closed on; the
/// result stays display-linear and is re-encoded with the sRGB OETF by the
/// caller.
pub fn apply_if_enabled(image: LinearImage, enabled: bool, source: OutputProfile) -> LinearImage {
    let Some(m) = frame_matrix(enabled.then(resolve), source) else {
        return image;
    };
    let LinearImage {
        width,
        height,
        mut pixels,
    } = image;
    for px in pixels.iter_mut() {
        let o = mat3_mul_vec3(&m, *px);
        *px = [
            o[0].clamp(0.0, 1.0),
            o[1].clamp(0.0, 1.0),
            o[2].clamp(0.0, 1.0),
        ];
    }
    LinearImage {
        width,
        height,
        pixels,
    }
}

#[cfg(windows)]
fn monitor_icc_bytes() -> Option<Vec<u8>> {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;

    // SAFETY: standard GDI handle lifecycle — GetDC on the preview window (or
    // NULL for the primary display when no window is registered), two
    // GetICMProfileW calls (size probe, then fetch), ReleaseDC.
    unsafe {
        let hwnd = WINDOW_HANDLE.load(Ordering::Relaxed) as *mut c_void;
        let hdc = GetDC(hwnd);
        if hdc.is_null() {
            return None;
        }
        // Probe: a NULL filename makes GetICMProfileW report the required
        // wide-char buffer length in `size`.
        let mut size: u32 = 0;
        let _ = GetICMProfileW(hdc, &mut size, std::ptr::null_mut());
        if size == 0 {
            ReleaseDC(hwnd, hdc);
            return None;
        }
        let mut buf = vec![0u16; size as usize];
        let ok = GetICMProfileW(hdc, &mut size, buf.as_mut_ptr());
        ReleaseDC(hwnd, hdc);
        if ok == 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let path = String::from_utf16_lossy(&buf[..end]);
        std::fs::read(path).ok()
    }
}
