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
// Minimal ICC v2 matrix/TRC profile writer + reader. No lcms2.
//
// The output profiles (`color::OutputProfile`) are matrix-shaper: a 3x3
// RGB->XYZ colorant matrix plus a per-channel TRC (encoded -> linear PCS),
// synthesized as a `mntr`/`RGB `/`XYZ ` v2 profile from the published primaries
// and the profile's EOTF. The reader parses the colorants of any matrix profile
// (display CM reads the monitor profile with it).
//
// References: ICC.1:2001-04 (v2), Bruce Lindbloom (chromatic adaptation).

use std::borrow::Cow;
use std::sync::OnceLock;

use crate::color::{
    BRADFORD_D50_TO_D65, OutputProfile, XYZ_D65_TO_SRGB, inv3, mat3_mul_mat3, mat3_mul_vec3,
};

/// The shipped sRGB profile asset (IEC 61966-2.1). Exports use [`icc_bytes`],
/// which synthesizes a compact ~1 KB v2 matrix/TRC profile for sRGB.
pub const SRGB_ICC: &[u8] = include_bytes!("../assets/srgb-v2.icc");

/// ICC PCS white (D50), per spec: X=0.9642, Y=1.0, Z=0.8249.
const D50_XYZ: [f32; 3] = [0.9642, 1.0, 0.8249];

/// ICC bytes for a given output profile. sRGB returns a compact ~1 KB ICC v2
/// matrix/TRC profile (256-entry exact 8-bit EOTF table) cached once; wider
/// profiles return their generated 1024-entry matrix/TRC profiles.
pub fn icc_bytes(profile: OutputProfile) -> Cow<'static, [u8]> {
    if profile.is_srgb() {
        static COMPACT_SRGB: OnceLock<Vec<u8>> = OnceLock::new();
        Cow::Borrowed(COMPACT_SRGB.get_or_init(|| {
            build_matrix_profile_from(
                OutputProfile::Srgb.rgb_to_xyz(),
                curve_type(OutputProfile::Srgb, 256),
                OutputProfile::Srgb.description(),
            )
        }))
    } else {
        Cow::Owned(build_matrix_profile(profile))
    }
}

/// Linear-light Rec.2020 profile for the scene-referred float export
/// (TIFF-32f): `OutputProfile::Rec2020` colorants with a linear TRC, so readers
/// take the f32 samples as scene-linear.
pub fn linear_rec2020_icc() -> Vec<u8> {
    build_matrix_profile_from(
        OutputProfile::Rec2020.rgb_to_xyz(),
        linear_curve_type(),
        "RedLnx Rec.2020 Linear (scene-referred)",
    )
}

/// Build a v2 matrix-shaper ICC profile for a non-sRGB output profile.
fn build_matrix_profile(profile: OutputProfile) -> Vec<u8> {
    // ICC matrix-profile TRCs map encoded device values to linear PCS values.
    build_matrix_profile_from(
        profile.rgb_to_xyz(),
        curve_type(profile, 1024),
        profile.description(),
    )
}

/// Assemble a v2 matrix-shaper ICC profile from D65 colorants, a pre-built TRC
/// block, and a description. Shared by the [`OutputProfile`] profiles and the
/// scene-linear Rec.2020 tag.
fn build_matrix_profile_from(
    rgb_to_xyz_d65: [[f32; 3]; 3],
    trc: Vec<u8>,
    description: &str,
) -> Vec<u8> {
    // Colorants are stored D50-adapted (the ICC PCS white). Bradford-adapt the
    // D65 colorant matrix to D50.
    let bradford_d65_to_d50 = inv3(&BRADFORD_D50_TO_D65).expect("Bradford invertible");
    let m_d50 = mat3_mul_mat3(&bradford_d65_to_d50, &rgb_to_xyz_d65);
    assemble_matrix_profile(m_d50, trc, description)
}

/// Assemble a v2 matrix-shaper profile whose colorants are already D50 PCS, so
/// a natively D50 profile (ProPhoto) is not adapted twice.
fn assemble_matrix_profile(m_d50: [[f32; 3]; 3], trc: Vec<u8>, description: &str) -> Vec<u8> {
    let r_xyz = [m_d50[0][0], m_d50[1][0], m_d50[2][0]];
    let g_xyz = [m_d50[0][1], m_d50[1][1], m_d50[2][1]];
    let b_xyz = [m_d50[0][2], m_d50[1][2], m_d50[2][2]];

    let desc = desc_type(description);
    let cprt = text_type("RedLnx — AGPL-3.0, generated matrix profile (no lcms2)");
    let wtpt = xyz_type(D50_XYZ);
    let r = xyz_type(r_xyz);
    let g = xyz_type(g_xyz);
    let b = xyz_type(b_xyz);

    // Tag table: (signature, data block). rTRC/gTRC/bTRC point to one shared
    // curve block.
    let mut blocks: Vec<Vec<u8>> = vec![desc, cprt, wtpt, r, g, b, trc];
    // Offsets are filled after we know the table size.
    let n_tags = 9u32; // desc cprt wtpt rXYZ gXYZ bXYZ rTRC gTRC bTRC
    let table_size = 4 + 12 * n_tags as usize;
    let mut data_start = 128 + table_size;
    data_start = (data_start + 3) & !3;

    // Assign offsets to each block (4-aligned).
    let mut offsets = Vec::with_capacity(blocks.len());
    let mut cursor = data_start;
    for blk in &mut blocks {
        offsets.push(cursor as u32);
        cursor += blk.len();
        let pad = (4 - (blk.len() & 3)) & 3;
        for _ in 0..pad {
            blk.push(0);
        }
        cursor += pad;
    }
    let total_size = cursor;
    let trc_off = offsets[6];

    // Header (128 bytes) + tag table region, zero-filled; data blocks appended.
    let mut out = vec![0u8; data_start];
    // Header. CMM type 4..8, date/time 24..36 and platform..attributes 40..64
    // stay zero.
    put_u32(&mut out, 0, total_size as u32);
    // Profile version 2.1.0.
    put_u32(&mut out, 8, 0x0210_0000);
    out[12..16].copy_from_slice(b"mntr");
    out[16..20].copy_from_slice(b"RGB ");
    out[20..24].copy_from_slice(b"XYZ ");
    out[36..40].copy_from_slice(b"acsp");
    // Rendering intent hint: media-relative colorimetric.
    put_u32(&mut out, 64, 1);
    // PCS illuminant (D50).
    put_s15f16(&mut out, 68, D50_XYZ[0]);
    put_s15f16(&mut out, 72, D50_XYZ[1]);
    put_s15f16(&mut out, 76, D50_XYZ[2]);
    // Profile creator.
    out[80..84].copy_from_slice(b"RDLX");

    // Tag table.
    put_u32(&mut out, 128, n_tags);
    let sigs: [&[u8; 4]; 6] = [b"desc", b"cprt", b"wtpt", b"rXYZ", b"gXYZ", b"bXYZ"];
    let mut t = 132;
    for (i, sig) in sigs.iter().enumerate() {
        out[t..t + 4].copy_from_slice(*sig);
        put_u32(&mut out, t + 4, offsets[i]);
        put_u32(&mut out, t + 8, blocks[i].len() as u32);
        t += 12;
    }
    // The three TRC tags share the single curve block.
    for sig in [b"rTRC", b"gTRC", b"bTRC"] {
        out[t..t + 4].copy_from_slice(sig);
        put_u32(&mut out, t + 4, trc_off);
        put_u32(&mut out, t + 8, blocks[6].len() as u32);
        t += 12;
    }

    // Append the (already 4-aligned) data blocks.
    for blk in &blocks {
        out.extend_from_slice(blk);
    }
    debug_assert_eq!(out.len(), total_size);
    out
}

/// `XYZType` data block.
fn xyz_type(xyz: [f32; 3]) -> Vec<u8> {
    let mut v = Vec::with_capacity(20);
    v.extend_from_slice(b"XYZ ");
    v.extend_from_slice(&[0, 0, 0, 0]); // reserved
    push_s15f16(&mut v, xyz[0]);
    push_s15f16(&mut v, xyz[1]);
    push_s15f16(&mut v, xyz[2]);
    v
}

/// `curveType` (`curv`): a `count`-entry uint16 sampling of the EOTF.
fn curve_type(profile: OutputProfile, count: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + 2 * count);
    v.extend_from_slice(b"curv");
    v.extend_from_slice(&[0, 0, 0, 0]); // reserved
    push_u32(&mut v, count as u32);
    for i in 0..count {
        let x = i as f32 / (count - 1) as f32;
        let y = profile.eotf(x).clamp(0.0, 1.0);
        push_u16(&mut v, (y * 65535.0).round() as u16);
    }
    v
}

/// Identity `curveType` (`curv`, count 0): marks the channel scene-linear so a
/// reader applies no decoding gamma.
fn linear_curve_type() -> Vec<u8> {
    let mut v = Vec::with_capacity(12);
    v.extend_from_slice(b"curv");
    v.extend_from_slice(&[0, 0, 0, 0]); // reserved
    push_u32(&mut v, 0); // count 0 => identity (linear) transfer
    v
}

/// v2 `textDescriptionType` (`desc`): ASCII + empty unicode/scriptcode sections.
fn desc_type(s: &str) -> Vec<u8> {
    let ascii: Vec<u8> = s.bytes().filter(|b| b.is_ascii()).collect();
    let count = ascii.len() as u32 + 1; // includes trailing NUL
    let mut v = Vec::new();
    v.extend_from_slice(b"desc");
    v.extend_from_slice(&[0, 0, 0, 0]); // reserved
    push_u32(&mut v, count);
    v.extend_from_slice(&ascii);
    v.push(0); // NUL
    push_u32(&mut v, 0); // unicode language code
    push_u32(&mut v, 0); // unicode count
    push_u16(&mut v, 0); // scriptcode code
    v.push(0); // mac description length
    v.extend_from_slice(&[0u8; 67]); // mac description body
    v
}

/// v2 `textType` (`text`): NUL-terminated ASCII.
fn text_type(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"text");
    v.extend_from_slice(&[0, 0, 0, 0]); // reserved
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    v
}

#[inline]
fn put_u32(buf: &mut [u8], at: usize, val: u32) {
    buf[at..at + 4].copy_from_slice(&val.to_be_bytes());
}
#[inline]
fn put_s15f16(buf: &mut [u8], at: usize, val: f32) {
    let fixed = (val * 65536.0).round() as i32;
    buf[at..at + 4].copy_from_slice(&fixed.to_be_bytes());
}
#[inline]
fn push_u32(buf: &mut Vec<u8>, val: u32) {
    buf.extend_from_slice(&val.to_be_bytes());
}
#[inline]
fn push_u16(buf: &mut Vec<u8>, val: u16) {
    buf.extend_from_slice(&val.to_be_bytes());
}
#[inline]
fn push_s15f16(buf: &mut Vec<u8>, val: f32) {
    let fixed = (val * 65536.0).round() as i32;
    buf.extend_from_slice(&fixed.to_be_bytes());
}

// ── Reader (matrix colorants only) ────────────────────────────────────────────

/// Parsed colorants of a matrix-shaper ICC profile: the linear RGB -> XYZ matrix
/// in the profile's PCS (D50). Enough to build a display transform.
#[derive(Clone, Copy, Debug)]
pub struct IccMatrix {
    pub rgb_to_xyz_d50: [[f32; 3]; 3],
}

#[inline]
fn be_u32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}
#[inline]
fn s15f16(d: &[u8], at: usize) -> Option<f32> {
    d.get(at..at + 4)
        .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f32 / 65536.0)
}

fn read_xyz_tag(d: &[u8], off: u32) -> Option<[f32; 3]> {
    let o = off as usize;
    if d.get(o..o + 4)? != b"XYZ " {
        return None;
    }
    Some([s15f16(d, o + 8)?, s15f16(d, o + 12)?, s15f16(d, o + 16)?])
}

/// Parse the RGB colorants of a matrix-shaper ICC profile. Returns `None` if the
/// data is not an `acsp` profile or lacks `rXYZ`/`gXYZ`/`bXYZ` (e.g. a LUT/CMYK
/// profile — the caller then falls back to assuming sRGB).
pub fn parse_matrix_profile(data: &[u8]) -> Option<IccMatrix> {
    if data.len() < 132 || data.get(36..40)? != b"acsp" {
        return None;
    }
    let n = be_u32(data, 128)? as usize;
    let mut r = None;
    let mut g = None;
    let mut b = None;
    for i in 0..n {
        let t = 132 + i * 12;
        let sig = data.get(t..t + 4)?;
        let off = be_u32(data, t + 4)?;
        match sig {
            b"rXYZ" => r = read_xyz_tag(data, off),
            b"gXYZ" => g = read_xyz_tag(data, off),
            b"bXYZ" => b = read_xyz_tag(data, off),
            _ => {}
        }
    }
    let (r, g, b) = (r?, g?, b?);
    Some(IccMatrix {
        rgb_to_xyz_d50: [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]],
    })
}

// ── Input reader (device RGB -> linear sRGB) ──────────────────────────────────
//
// The non-raw path decodes a file's device values through its embedded profile
// into the display-linear sRGB of the display-referred seam. Matrix/TRC only;
// LUT profiles are reported unsupported, not approximated. The TRC is read from
// the profile: colorants alone cannot decode an arbitrary gamma or sampled curve.

/// A parsed TRC (`curv` or `para` tag): the encoded device value -> linear
/// device value mapping of one channel.
#[derive(Clone, Debug, PartialEq)]
pub enum IccCurve {
    /// `curv` count 0: the identity response.
    Identity,
    /// `curv` count 1: `u8Fixed8` gamma, `y = x^gamma`.
    Gamma(f32),
    /// `curv` count >= 2: sampled response, read by linear interpolation.
    Table(Vec<f32>),
    /// `para` function types 0..=4, ICC.1:2010 §10.16.
    Parametric { kind: u8, params: [f32; 7] },
}

impl IccCurve {
    /// Decode one encoded device channel in `[0, 1]` to its linear value.
    pub fn decode(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::Identity => x,
            Self::Gamma(gamma) => x.powf(*gamma),
            Self::Table(values) => {
                let last = match values.len().checked_sub(1) {
                    Some(0) | None => return x,
                    Some(last) => last,
                };
                let pos = x * last as f32;
                let index = pos.floor() as usize;
                if index >= last {
                    return values[last];
                }
                let frac = pos - index as f32;
                values[index] * (1.0 - frac) + values[index + 1] * frac
            }
            Self::Parametric { kind, params } => {
                let [g, a, b, c, d, e, f] = *params;
                let base = a * x + b;
                let power = base.max(0.0).powf(g);
                match kind {
                    0 => x.powf(g),
                    1 => {
                        if x >= transition(a, b) {
                            power
                        } else {
                            0.0
                        }
                    }
                    2 => {
                        if x >= transition(a, b) {
                            power + c
                        } else {
                            c
                        }
                    }
                    3 => {
                        if x >= d {
                            power
                        } else {
                            c * x
                        }
                    }
                    4 => {
                        if x >= d {
                            power + e
                        } else {
                            c * x + f
                        }
                    }
                    _ => x,
                }
            }
        }
    }
}

/// Threshold of the parametric types 1/2: `-b/a`, or 0 when `a` is zero (the
/// spec's domain split for a pure offset).
fn transition(a: f32, b: f32) -> f32 {
    if a.abs() < f32::EPSILON { 0.0 } else { -b / a }
}

/// A matrix/TRC input profile: enough to interpret encoded device RGB as linear
/// sRGB (D65) — the domain of the non-raw display-referred seam.
#[derive(Clone, Debug)]
pub struct IccInputProfile {
    /// Linear device RGB -> PCS XYZ, D50-referenced as the ICC stores it.
    pub rgb_to_xyz_d50: [[f32; 3]; 3],
    pub red: IccCurve,
    pub green: IccCurve,
    pub blue: IccCurve,
    /// `desc` text when readable (diagnostics/provenance only).
    pub description: Option<String>,
}

impl IccInputProfile {
    /// Encoded device RGB in `[0, 1]` -> linear sRGB (D65). Values outside the
    /// sRGB gamut stay outside `[0, 1]`; the caller owns the gamut decision.
    pub fn decode_to_linear_srgb(&self, encoded: [f32; 3]) -> [f32; 3] {
        let linear_device = [
            self.red.decode(encoded[0]),
            self.green.decode(encoded[1]),
            self.blue.decode(encoded[2]),
        ];
        let xyz_d50 = mat3_mul_vec3(&self.rgb_to_xyz_d50, linear_device);
        let xyz_d65 = mat3_mul_vec3(&BRADFORD_D50_TO_D65, xyz_d50);
        mat3_mul_vec3(&XYZ_D65_TO_SRGB, xyz_d65)
    }
}

/// Why an embedded profile was not interpreted: unreadable bytes
/// ([`Malformed`]) or a profile model this reader does not implement
/// ([`Unsupported`]). Both fall back to sRGB but must stay distinguishable from
/// "no profile".
///
/// [`Malformed`]: IccInputError::Malformed
/// [`Unsupported`]: IccInputError::Unsupported
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IccInputError {
    Malformed(String),
    Unsupported(String),
}

#[derive(Clone, Copy)]
struct IccTag {
    signature: [u8; 4],
    offset: usize,
    size: usize,
}

fn tag_table(data: &[u8]) -> Option<Vec<IccTag>> {
    let count = be_u32(data, 128)? as usize;
    let mut tags = Vec::with_capacity(count);
    for index in 0..count {
        let at = 132 + index * 12;
        let signature: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        let offset = be_u32(data, at + 4)? as usize;
        let size = be_u32(data, at + 8)? as usize;
        tags.push(IccTag {
            signature,
            offset,
            size,
        });
    }
    Some(tags)
}

fn read_text_description(data: &[u8], tag: IccTag) -> Option<String> {
    if &tag.signature != b"desc" || tag.size < 12 {
        return None;
    }
    let count = be_u32(data, tag.offset + 8)? as usize;
    let bytes = data.get(tag.offset + 12..tag.offset + 12 + count)?;
    let text = bytes
        .split(|b| *b == 0)
        .next()
        .map(String::from_utf8_lossy)?
        .trim()
        .to_string();
    (!text.is_empty()).then_some(text)
}

fn parse_curve(data: &[u8], tag: IccTag) -> Result<IccCurve, IccInputError> {
    let end = tag
        .offset
        .checked_add(tag.size)
        .filter(|end| *end <= data.len())
        .ok_or_else(|| IccInputError::Malformed("TRC tag runs past the profile".into()))?;
    let block = &data[tag.offset..end];
    match block.get(0..4) {
        Some(b"curv") => {
            let count = be_u32(block, 8).ok_or_else(|| {
                IccInputError::Malformed("curv tag shorter than its header".into())
            })? as usize;
            match count {
                0 => Ok(IccCurve::Identity),
                1 => {
                    let gamma_raw = block
                        .get(12..14)
                        .map(|b| u16::from_be_bytes([b[0], b[1]]))
                        .ok_or_else(|| {
                            IccInputError::Malformed("gamma curve missing its value".into())
                        })?;
                    Ok(IccCurve::Gamma(gamma_raw as f32 / 256.0))
                }
                _ => {
                    let values = block
                        .get(12..12 + count * 2)
                        .ok_or_else(|| {
                            IccInputError::Malformed(format!(
                                "curv table of {count} entries is truncated"
                            ))
                        })?
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]) as f32 / 65535.0)
                        .collect();
                    Ok(IccCurve::Table(values))
                }
            }
        }
        Some(b"para") => {
            let kind = block
                .get(8..10)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .ok_or_else(|| {
                    IccInputError::Malformed("para tag shorter than its header".into())
                })? as u8;
            if kind > 4 {
                return Err(IccInputError::Unsupported(format!(
                    "parametric curve function type {kind}"
                )));
            }
            // Defaults from ICC.1:2010 §10.16 when the tag is truncated.
            let mut params = [1.0_f32, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            for (index, param) in params.iter_mut().enumerate().take(param_count(kind)) {
                *param = s15f16(block, 12 + index * 4).ok_or_else(|| {
                    IccInputError::Malformed("parametric curve parameters are truncated".into())
                })?;
            }
            Ok(IccCurve::Parametric { kind, params })
        }
        Some(other) => Err(IccInputError::Unsupported(format!(
            "TRC curve type '{}'",
            String::from_utf8_lossy(other)
        ))),
        None => Err(IccInputError::Malformed("empty TRC tag".into())),
    }
}

fn param_count(kind: u8) -> usize {
    match kind {
        0 => 1,
        1 => 3,
        2 => 4,
        3 => 5,
        _ => 7,
    }
}

/// Parse a matrix/TRC input profile into a device-RGB interpreter.
///
/// `Unsupported`: LUT pipelines, non-RGB data, non-XYZ PCS. `Malformed`: ICC
/// bytes that cannot be read.
pub fn parse_input_profile(data: &[u8]) -> Result<IccInputProfile, IccInputError> {
    if data.len() < 132 {
        return Err(IccInputError::Malformed(
            "shorter than a profile header plus tag count".into(),
        ));
    }
    if data.get(36..40) != Some(b"acsp") {
        return Err(IccInputError::Malformed("missing 'acsp' signature".into()));
    }
    let declared =
        be_u32(data, 0).ok_or_else(|| IccInputError::Malformed("no size".into()))? as usize;
    if declared > data.len() {
        return Err(IccInputError::Malformed(format!(
            "declared size {declared} exceeds {} available bytes",
            data.len()
        )));
    }
    let data = &data[..declared];
    match data.get(16..20) {
        Some(b"RGB ") => {}
        Some(space) => {
            return Err(IccInputError::Unsupported(format!(
                "data colour space '{}' is not RGB",
                String::from_utf8_lossy(space)
            )));
        }
        None => return Err(IccInputError::Malformed("truncated header".into())),
    }
    if data.get(20..24) != Some(b"XYZ ") {
        return Err(IccInputError::Unsupported(
            "PCS is not XYZ (Lab-PCS profiles are not implemented)".into(),
        ));
    }

    let tags = tag_table(data).ok_or_else(|| IccInputError::Malformed("bad tag table".into()))?;
    let mut colorants: [Option<[f32; 3]>; 3] = [None; 3];
    let mut curves: [Option<IccCurve>; 3] = [None, None, None];
    let mut description = None;
    let mut lut_tags = Vec::new();
    for tag in tags {
        match &tag.signature {
            b"rXYZ" => colorants[0] = read_xyz_tag(data, tag.offset as u32),
            b"gXYZ" => colorants[1] = read_xyz_tag(data, tag.offset as u32),
            b"bXYZ" => colorants[2] = read_xyz_tag(data, tag.offset as u32),
            b"rTRC" => curves[0] = Some(parse_curve(data, tag)?),
            b"gTRC" => curves[1] = Some(parse_curve(data, tag)?),
            b"bTRC" => curves[2] = Some(parse_curve(data, tag)?),
            b"A2B0" | b"A2B1" | b"B2A0" | b"B2A1" | b"mAB " | b"mft1" | b"mft2" => {
                lut_tags.push(String::from_utf8_lossy(&tag.signature).trim().to_string());
            }
            _ => {}
        }
        if description.is_none() {
            description = read_text_description(data, tag);
        }
    }

    if colorants.iter().all(Option::is_none) {
        return Err(IccInputError::Unsupported(if lut_tags.is_empty() {
            "no matrix colorants (rXYZ/gXYZ/bXYZ) and no LUT pipeline".into()
        } else {
            format!("LUT-based profile ({})", lut_tags.join(", "))
        }));
    }
    let [Some(red_xyz), Some(green_xyz), Some(blue_xyz)] = colorants else {
        return Err(IccInputError::Malformed(
            "only part of the rXYZ/gXYZ/bXYZ colorant set is present".into(),
        ));
    };
    let [Some(red), Some(green), Some(blue)] = curves else {
        return Err(IccInputError::Malformed(
            "missing one of the rTRC/gTRC/bTRC curve tags".into(),
        ));
    };
    Ok(IccInputProfile {
        rgb_to_xyz_d50: [
            [red_xyz[0], green_xyz[0], blue_xyz[0]],
            [red_xyz[1], green_xyz[1], blue_xyz[1]],
            [red_xyz[2], green_xyz[2], blue_xyz[2]],
        ],
        red,
        green,
        blue,
        description,
    })
}

#[cfg(test)]
pub(crate) fn d50_test_profile(
    rgb_to_xyz_d50: [[f32; 3]; 3],
    gamma: f32,
    description: &str,
) -> Vec<u8> {
    assemble_matrix_profile(rgb_to_xyz_d50, gamma_curve_bytes(gamma), description)
}

#[cfg(test)]
fn gamma_curve_bytes(gamma: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity(14);
    v.extend_from_slice(b"curv");
    v.extend_from_slice(&[0, 0, 0, 0]);
    push_u32(&mut v, 1);
    push_u16(&mut v, (gamma * 256.0).round() as u16);
    v
}

#[cfg(test)]
#[path = "icc_tests.rs"]
mod tests;
