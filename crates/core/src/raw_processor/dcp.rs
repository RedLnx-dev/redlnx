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
// Minimal DNG Camera Profile (.dcp) reader: the ForwardMatrix (camera RGB
// -> CIE XYZ, D50) of an external linear DCP, in place of the inverted D65
// `ColorMatrix` the default path uses (not white-adapted). A ForwardMatrix
// is not the complete camera-to-XYZ transform: DNG applies the capture
// white-balance diagonal (`FM * D`) before it fills
// `RawLinearFrame.cam_to_xyz`.
//
// A .dcp is a little-endian TIFF-like container ("II" + magic 0x4352), parsed
// by hand at IFD0: ForwardMatrix2 (D65) preferred, else ForwardMatrix1,
// returned as `[[f32;4];3]` (4th column 0, the shape of
// `invert_xyz_to_cam_3x3`). Any anomaly yields `None` and the caller keeps
// the embedded matrix.

// DNG tag ids.
use std::fs::File;
use std::io::Read;
use std::path::Path;

const TAG_FORWARD_MATRIX_1: u16 = 50964;
const TAG_FORWARD_MATRIX_2: u16 = 50965;
const TAG_UNIQUE_CAMERA_MODEL: u16 = 50708;
const TAG_PROFILE_NAME: u16 = 50936;
// TIFF field type 10 = SRATIONAL (two i32: numerator, denominator).
const TYPE_SRATIONAL: u16 = 10;
// TIFF field type 2 = ASCII (NUL-terminated bytes).
const TYPE_ASCII: u16 = 2;
/// Bound on the name read: naming a whole imported inventory must cost one
/// short syscall per profile, not the megabytes of matrices behind IFD0. A name
/// stored past it reads as absent.
const NAME_PREFIX_BYTES: u64 = 64 * 1024;
// 16-bit magic at byte offset 2 (after the "II" byte-order mark): 42 for a
// plain TIFF/DNG container, 0x4352 for a DCP. Anything else is not a
// profile this reader parses, so we reject it before trusting any offset.
const MAGIC_TIFF: u16 = 42;
const MAGIC_DCP: u16 = 0x4352;

#[inline]
fn rd_u16(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}
#[inline]
fn rd_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
#[inline]
fn rd_i32(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4)
        .map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Read a 9-element SRATIONAL matrix at byte offset `data_off` into a
/// row-major 3x3, returned as `[[f32;4];3]` (4th col = 0). `None` if
/// any element is unreadable / non-finite / the matrix is all-zero.
fn read_fwd_matrix(buf: &[u8], data_off: usize) -> Option<[[f32; 4]; 3]> {
    let mut m = [[0.0f32; 4]; 3];
    let mut any_nonzero = false;
    for k in 0..9 {
        let num = rd_i32(buf, data_off + k * 8)?;
        let den = rd_i32(buf, data_off + k * 8 + 4)?;
        if den == 0 {
            return None;
        }
        let v = num as f32 / den as f32;
        if !v.is_finite() {
            return None;
        }
        if v != 0.0 {
            any_nonzero = true;
        }
        m[k / 3][k % 3] = v;
    }
    if any_nonzero { Some(m) } else { None }
}

/// Load a `.dcp`'s ForwardMatrix as camera->XYZ (D50). Prefers
/// ForwardMatrix2 (D65 illuminant), falls back to ForwardMatrix1.
/// Returns `None` on any read/parse failure or if the profile has no
/// ForwardMatrix (caller then keeps the embedded matrix).
pub fn load_dcp_cam_to_xyz(path: &Path) -> Option<[[f32; 4]; 3]> {
    let buf = std::fs::read(path).ok()?;
    parse_dcp_cam_to_xyz(&buf)
}

/// Bound on the declared entry count. A real DCP header carries tens of entries;
/// a corrupt count must not drive a long loop over a short buffer.
const MAX_IFD_ENTRIES: usize = 1024;

/// Where IFD0's entry table starts and how many entries it declares.
///
/// Little-endian only ("II"): big-endian DCPs do not occur. The magic is
/// checked before the IFD0 offset is trusted; an entry count above
/// [`MAX_IFD_ENTRIES`] is rejected.
fn ifd0_entries(buf: &[u8]) -> Option<(usize, usize)> {
    if buf.len() < 8 || buf[0] != b'I' || buf[1] != b'I' {
        return None;
    }
    let magic = rd_u16(buf, 2)?;
    if magic != MAGIC_DCP && magic != MAGIC_TIFF {
        return None;
    }
    let ifd0 = rd_u32(buf, 4)? as usize;
    let n = rd_u16(buf, ifd0)? as usize;
    if n > MAX_IFD_ENTRIES {
        return None;
    }
    Some((ifd0 + 2, n))
}

/// What a `.dcp` says it IS, read from the profile's own tags rather than from
/// its file name: a user's imports can be called anything, these two tags are
/// the profile's identity.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DcpIdentity {
    /// `UniqueCameraModel` ("Canon EOS 5D Mark IV", "NIKON Z 6") — the body the
    /// profile was built for.
    pub camera: Option<String>,
    /// `ProfileName` ("Camera Standard", "Camera CLASSIC Neg") — the rendering
    /// the profile carries; the same string a sidecar's `crs:CameraProfile`
    /// holds, so an import pairs with a photo's simulation without parsing
    /// file names.
    pub profile_name: Option<String>,
}

/// Both identity tags in one read of the profile header: an inventory listing
/// runs over thousands of files, and two reads double its syscalls.
///
/// Empty when a tag is absent, stored past [`NAME_PREFIX_BYTES`], or the
/// container is not a profile.
pub fn read_dcp_identity(path: &Path) -> DcpIdentity {
    let mut buf = Vec::new();
    let read = File::open(path)
        .ok()
        .and_then(|file| file.take(NAME_PREFIX_BYTES).read_to_end(&mut buf).ok());
    if read.is_none() {
        return DcpIdentity::default();
    }
    parse_dcp_identity(&buf)
}

/// The camera a `.dcp` was built for. Convenience over [`read_dcp_identity`]
/// for the callers that need nothing else.
pub fn read_dcp_camera_name(path: &Path) -> Option<String> {
    read_dcp_identity(path).camera
}

/// Both ASCII identity tags of a `.dcp` byte buffer, in one IFD0 walk.
pub(super) fn parse_dcp_identity(buf: &[u8]) -> DcpIdentity {
    let mut identity = DcpIdentity::default();
    let Some((entries, n)) = ifd0_entries(buf) else {
        return identity;
    };
    for i in 0..n {
        let e = entries + i * 12;
        // A declared entry past EOF stops the walk (as in the matrix scan).
        let Some(tag) = rd_u16(buf, e) else { break };
        let slot = match tag {
            TAG_UNIQUE_CAMERA_MODEL => &mut identity.camera,
            TAG_PROFILE_NAME => &mut identity.profile_name,
            _ => continue,
        };
        if slot.is_some() {
            continue;
        }
        let Some(typ) = rd_u16(buf, e + 2) else { break };
        let Some(count) = rd_u32(buf, e + 4).map(|c| c as usize) else {
            break;
        };
        if typ != TYPE_ASCII || count == 0 {
            continue;
        }
        // TIFF stores a value of 4 bytes or fewer inside the entry itself.
        let bytes = if count <= 4 {
            buf.get(e + 8..e + 8 + count)
        } else {
            rd_u32(buf, e + 8)
                .map(|start| start as usize)
                .and_then(|start| buf.get(start..start.checked_add(count)?))
        };
        let Some(bytes) = bytes else { continue };
        let text = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
        let name = String::from_utf8_lossy(text).trim().to_string();
        if !name.is_empty() {
            *slot = Some(name);
        }
    }
    identity
}

/// A `.dcp`/DNG byte buffer's ForwardMatrix. A declared IFD entry past EOF
/// stops the scan and keeps a matrix already read.
fn parse_dcp_cam_to_xyz(buf: &[u8]) -> Option<[[f32; 4]; 3]> {
    let (entries, n) = ifd0_entries(buf)?;

    let mut fwd1: Option<[[f32; 4]; 3]> = None;
    let mut fwd2: Option<[[f32; 4]; 3]> = None;
    for i in 0..n {
        let e = entries + i * 12;
        // An entry past EOF (truncated file) stops the loop without dropping
        // a matrix already captured: `break`, never `?`.
        let Some(tag) = rd_u16(buf, e) else { break };
        if tag != TAG_FORWARD_MATRIX_1 && tag != TAG_FORWARD_MATRIX_2 {
            continue;
        }
        let Some(typ) = rd_u16(buf, e + 2) else { break };
        let Some(count) = rd_u32(buf, e + 4).map(|c| c as usize) else {
            break;
        };
        if typ != TYPE_SRATIONAL || count != 9 {
            continue;
        }
        // 9 * 8 bytes = 72 > 4, so the value field is an offset.
        let Some(data_off) = rd_u32(buf, e + 8).map(|o| o as usize) else {
            break;
        };
        let m = read_fwd_matrix(buf, data_off);
        if tag == TAG_FORWARD_MATRIX_2 {
            fwd2 = m;
        } else {
            fwd1 = m;
        }
    }
    fwd2.or(fwd1)
}

#[cfg(test)]
#[path = "dcp_tests.rs"]
mod tests;
