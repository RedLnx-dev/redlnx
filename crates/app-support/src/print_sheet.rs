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

//! Print workspace geometry, vector PDF writer, JPEG page compositor, ICC RGB
//! output conversion, saved layouts/jobs persistence, and native print session
//! lifecycle. Every output format (PDF, JPEG, and system Print) reads the same
//! page ops produced by the workspace model.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use image::{Rgb, RgbImage, RgbaImage};
use redlnx_render::color::{
    BRADFORD_D50_TO_D65, IDENTITY3, OutputProfile, XYZ_D65_TO_SRGB, inv3, mat3_mul_mat3,
    mat3_mul_vec3, srgb_decode, srgb_encode,
};
use redlnx_render::icc::{IccCurve, IccInputProfile, icc_bytes, parse_input_profile};
use serde::{Deserialize, Serialize};

const MM_PER_INCH: f32 = 25.4;
const POINTS_PER_MM: f32 = 72.0 / MM_PER_INCH;
const ICC_MAX_CHUNK: usize = 65_519;

/// Current on-disk format version for saved print layouts and print jobs.
/// Raised whenever a field is added that an older build would lose on rewrite.
pub const PRINT_FORMAT_VERSION: u32 = 1;

/// The PDF last written for printing, kept for the PDF-viewer fallback.
pub static PRINTED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Active native OS print window session: full-resolution page images on disk
/// and their physical dimensions so the print window sizes `@page` verbatim.
pub static PRINT_SESSION: Mutex<Option<PrintSession>> = Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintSessionPage {
    pub path: String,
    pub width_mm: f32,
    pub height_mm: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintSession {
    pub folder: PathBuf,
    pub pages: Vec<PrintSessionPage>,
    pub pdf_path: Option<String>,
    /// The job asked for a profile, which the system's print dialog does not
    /// take: its pages are sRGB.
    pub profile_unused: bool,
}

/// Replace the active print session and remove the page images of any other.
pub fn set_print_session(session: PrintSession) {
    let mut guard = PRINT_SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = guard.insert(session).folder.clone();
    // The pages of an earlier job, one a crash left behind too.
    for entry in folder
        .parent()
        .and_then(|sessions| std::fs::read_dir(sessions).ok())
        .into_iter()
        .flatten()
        .flatten()
    {
        let old = entry.path();
        if old != folder
            && entry
                .file_name()
                .to_string_lossy()
                .starts_with("print-session-")
        {
            let _ = std::fs::remove_dir_all(&old);
        }
    }
}

/// Read the active print session for the print window.
pub fn current_print_session() -> Option<PrintSession> {
    PRINT_SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Remove the active print session's temporary page images when the print
/// window closes.
pub fn cleanup_print_session() {
    let old = PRINT_SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(session) = old {
        let _ = std::fs::remove_dir_all(&session.folder);
    }
}

// ── Saved Layouts and Jobs (format-versioned JSON in app data) ───────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedLayout {
    pub id: String,
    pub name: String,
    pub settings: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedJob {
    pub id: String,
    pub name: String,
    pub updated_at: String,
    pub doc: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedLayoutsFile {
    version: u32,
    #[serde(default)]
    layouts: Vec<SavedLayout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedJobsFile {
    version: u32,
    #[serde(default)]
    jobs: Vec<SavedJob>,
}

fn print_data_dir() -> PathBuf {
    crate::app_paths::default_app_data_dir().join("print")
}

fn layouts_path() -> PathBuf {
    print_data_dir().join("layouts.json")
}

fn jobs_path() -> PathBuf {
    print_data_dir().join("jobs.json")
}

fn check_version(version: u32, label: &str) -> Result<(), String> {
    if version > PRINT_FORMAT_VERSION {
        return Err(format!(
            "{label} uses format version {version}, newer than this build supports (v{PRINT_FORMAT_VERSION}); update RedLnx to open it"
        ));
    }
    Ok(())
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T, label: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    redlnx_common::canonical_io::atomic_write_canonical(path, &bytes)
        .map_err(|error| format!("write {label}: {error}"))
}

pub fn list_layouts() -> Result<Vec<SavedLayout>, String> {
    let path = layouts_path();
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let parsed: SavedLayoutsFile =
        serde_json::from_slice(&bytes).map_err(|error| format!("parse print layouts: {error}"))?;
    check_version(parsed.version, "print layouts")?;
    Ok(parsed.layouts)
}

pub fn save_layout(layout: SavedLayout) -> Result<Vec<SavedLayout>, String> {
    let name = layout.name.trim().to_string();
    if name.is_empty() {
        return Err("layout name cannot be empty".to_string());
    }
    let mut layouts = list_layouts()?;
    let id = if layout.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        layout.id
    };
    let stored = SavedLayout {
        id: id.clone(),
        name,
        settings: layout.settings,
    };
    if let Some(existing) = layouts.iter_mut().find(|item| item.id == id) {
        *existing = stored;
    } else {
        layouts.push(stored);
    }
    write_json_atomic(
        &layouts_path(),
        &SavedLayoutsFile {
            version: PRINT_FORMAT_VERSION,
            layouts: layouts.clone(),
        },
        "print layouts",
    )?;
    Ok(layouts)
}

pub fn rename_layout(id: &str, name: &str) -> Result<Vec<SavedLayout>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("layout name cannot be empty".to_string());
    }
    let mut layouts = list_layouts()?;
    let target = layouts
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| "layout not found".to_string())?;
    target.name = name.to_string();
    write_json_atomic(
        &layouts_path(),
        &SavedLayoutsFile {
            version: PRINT_FORMAT_VERSION,
            layouts: layouts.clone(),
        },
        "print layouts",
    )?;
    Ok(layouts)
}

pub fn delete_layout(id: &str) -> Result<Vec<SavedLayout>, String> {
    let mut layouts = list_layouts()?;
    layouts.retain(|item| item.id != id);
    write_json_atomic(
        &layouts_path(),
        &SavedLayoutsFile {
            version: PRINT_FORMAT_VERSION,
            layouts: layouts.clone(),
        },
        "print layouts",
    )?;
    Ok(layouts)
}

pub fn list_jobs() -> Result<Vec<SavedJob>, String> {
    let path = jobs_path();
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let parsed: SavedJobsFile =
        serde_json::from_slice(&bytes).map_err(|error| format!("parse print jobs: {error}"))?;
    check_version(parsed.version, "print jobs")?;
    Ok(parsed.jobs)
}

pub fn save_job(job: SavedJob) -> Result<Vec<SavedJob>, String> {
    let name = job.name.trim().to_string();
    if name.is_empty() {
        return Err("job name cannot be empty".to_string());
    }
    let mut jobs = list_jobs()?;
    let id = if job.id.trim().is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        job.id
    };
    let stored = SavedJob {
        id: id.clone(),
        name,
        updated_at: chrono::Utc::now().to_rfc3339(),
        doc: job.doc,
    };
    if let Some(existing) = jobs.iter_mut().find(|item| item.id == id) {
        *existing = stored;
    } else {
        jobs.insert(0, stored);
    }
    write_json_atomic(
        &jobs_path(),
        &SavedJobsFile {
            version: PRINT_FORMAT_VERSION,
            jobs: jobs.clone(),
        },
        "print jobs",
    )?;
    Ok(jobs)
}

pub fn rename_job(id: &str, name: &str) -> Result<Vec<SavedJob>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("job name cannot be empty".to_string());
    }
    let mut jobs = list_jobs()?;
    let target = jobs
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| "job not found".to_string())?;
    target.name = name.to_string();
    write_json_atomic(
        &jobs_path(),
        &SavedJobsFile {
            version: PRINT_FORMAT_VERSION,
            jobs: jobs.clone(),
        },
        "print jobs",
    )?;
    Ok(jobs)
}

pub fn delete_job(id: &str) -> Result<Vec<SavedJob>, String> {
    let mut jobs = list_jobs()?;
    jobs.retain(|item| item.id != id);
    write_json_atomic(
        &jobs_path(),
        &SavedJobsFile {
            version: PRINT_FORMAT_VERSION,
            jobs: jobs.clone(),
        },
        "print jobs",
    )?;
    Ok(jobs)
}

// ── Unified Page Ops (shared source of truth with sheet.js) ──────────────────

/// Millimetres from the top-left corner of the page.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Shaped text rasterized by the webview at high DPI (black on transparent),
/// centred on its baseline so any of the 22 scripts prints identically to screen.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextRaster {
    pub png: String,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum PrintOp {
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        colour: String,
    },
    Photo {
        key: String,
        clip: Rect,
        image: Rect,
        #[serde(default)]
        turn: u8,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        text: String,
        colour: String,
        #[serde(default)]
        png: Option<TextRaster>,
    },
    Plate {
        kind: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        #[serde(default)]
        turn: u8,
        #[serde(default = "default_opacity")]
        opacity: f32,
        #[serde(default)]
        colour: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        image: String,
        #[serde(default)]
        png: Option<TextRaster>,
    },
}

fn default_opacity() -> f32 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintPageSpec {
    pub width: f32,
    pub height: f32,
    pub ops: Vec<PrintOp>,
}

/// One rendered photo ready for embedding into PDF or compositing into JPEG.
pub struct RenderedPhoto {
    /// Privacy-clean JPEG bytes (in target profile when PDF embeds directly).
    pub jpeg_path: PathBuf,
    pub width: u32,
    pub height: u32,
}

pub fn mm_to_px(mm: f32, dpi: f32) -> u32 {
    ((mm / MM_PER_INCH) * dpi).round().max(1.0) as u32
}

/// A folder in `cache` for intermediate files of one sheet, removed on drop.
/// Stale artifacts older than 24 hours are swept on entry.
pub fn work_folder(cache: &Path) -> Result<tempfile::TempDir, String> {
    const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
    let failed = |error: io::Error| format!("prepare {}: {error}", cache.display());
    std::fs::create_dir_all(cache).map_err(failed)?;
    for entry in std::fs::read_dir(cache).map_err(failed)?.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT));
        if old {
            let path = entry.path();
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        }
    }
    tempfile::Builder::new()
        .prefix("sheet-")
        .tempdir_in(cache)
        .map_err(failed)
}

// ── Color Management (Built-in Spaces, Matrix/TRC RGB ICC, LUT RGB ICC) ──────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrintIntent {
    #[default]
    Relative,
    Perceptual,
}

/// Output color transform for print files: converts linear sRGB `[0, 1]` to
/// encoded 8-bit RGB in the selected profile, and provides the ICC bytes to
/// embed in PDF or JPEG.
pub enum PrintColorTransform {
    /// Standard matrix-shaper output space (sRGB, Display P3, Adobe RGB,
    /// Rec.2020, ProPhoto).
    Standard(OutputProfile),
    /// Custom matrix/TRC RGB ICC profile.
    Matrix {
        icc: Vec<u8>,
        srgb_to_device: [[f32; 3]; 3],
        inv_r: Vec<f32>,
        inv_g: Vec<f32>,
        inv_b: Vec<f32>,
        bpc_lift: f32,
        /// Forward matrix/curves kept for soft-proof round-trip.
        forward: Box<IccInputProfile>,
    },
    /// Custom table-based RGB ICC profile (`mft1`, `mft2`, or v4 `mBA `).
    Lut {
        icc: Vec<u8>,
        b2a: Box<IccLut3D>,
        a2b: Option<Box<IccLut3D>>,
        pcs_is_lab: bool,
        bpc_lift: f32,
        media_white: Option<[f32; 3]>,
    },
}

impl PrintColorTransform {
    /// Build a transform from a profile token (`""` = printer-managed sRGB,
    /// built-in output space token, or raw ICC bytes loaded from an imported or
    /// system profile file). Non-RGB profiles (such as CMYK) are rejected with
    /// an explicit reason.
    pub fn build(
        profile: &str,
        custom_icc: Option<Vec<u8>>,
        intent: PrintIntent,
        black_point: bool,
    ) -> Result<Self, String> {
        let trimmed = profile.trim();
        if trimmed.is_empty() {
            return Ok(Self::Standard(OutputProfile::Srgb));
        }
        if let Some(space) = OutputProfile::from_token(trimmed) {
            return Ok(Self::Standard(space));
        }
        let icc = custom_icc.ok_or_else(|| format!("ICC profile '{trimmed}' could not be read"))?;
        Self::from_icc(icc, intent, black_point)
    }

    pub fn from_icc(icc: Vec<u8>, intent: PrintIntent, black_point: bool) -> Result<Self, String> {
        if icc.len() < 132 || icc.get(36..40) != Some(b"acsp") {
            return Err("selected file is not a valid ICC profile".to_string());
        }
        let space = &icc[16..20];
        if space != b"RGB " {
            let label = String::from_utf8_lossy(space).trim().to_string();
            return Err(format!(
                "{label} ICC profiles are not supported for RGB JPEG and print sheet output; select an RGB profile"
            ));
        }
        let pcs_is_lab = &icc[20..24] == b"Lab ";
        if !pcs_is_lab && &icc[20..24] != b"XYZ " {
            return Err("ICC profile uses an unsupported connection space".to_string());
        }

        // Prefer LUT pipeline (`B2A0` perceptual / `B2A1` relative) when present.
        let primary_b2a = match intent {
            PrintIntent::Perceptual => b"B2A0",
            PrintIntent::Relative => b"B2A1",
        };
        if let Some(b2a) = parse_icc_lut_tag(&icc, primary_b2a)
            .or_else(|| parse_icc_lut_tag(&icc, b"B2A0"))
            .or_else(|| parse_icc_lut_tag(&icc, b"B2A1"))
        {
            let a2b = parse_icc_lut_tag(&icc, b"A2B1").or_else(|| parse_icc_lut_tag(&icc, b"A2B0"));
            let media_white = read_icc_xyz_tag(&icc, b"wtpt");
            let bpc_lift = if black_point {
                estimate_bpc_lift(
                    &b2a,
                    a2b.as_ref(),
                    pcs_is_lab,
                    read_icc_xyz_tag(&icc, b"bkpt"),
                )
            } else {
                0.0
            };
            return Ok(Self::Lut {
                icc,
                b2a: Box::new(b2a),
                a2b: a2b.map(Box::new),
                pcs_is_lab,
                bpc_lift,
                media_white,
            });
        }

        // Fall back to Matrix/TRC RGB profiles via the render crate's reader.
        let parsed = parse_input_profile(&icc)
            .map_err(|error| format!("ICC profile cannot be used for print output: {error:?}"))?;
        let srgb_to_xyz_d65 = inv3(&XYZ_D65_TO_SRGB).ok_or("sRGB primaries not invertible")?;
        let d65_to_d50 = inv3(&BRADFORD_D50_TO_D65).ok_or("Bradford matrix not invertible")?;
        let srgb_to_d50 = mat3_mul_mat3(&d65_to_d50, &srgb_to_xyz_d65);
        let d50_to_device =
            inv3(&parsed.rgb_to_xyz_d50).ok_or("ICC profile colorant matrix is singular")?;
        let srgb_to_device = mat3_mul_mat3(&d50_to_device, &srgb_to_d50);
        let inv_r = invert_curve(&parsed.red);
        let inv_g = invert_curve(&parsed.green);
        let inv_b = invert_curve(&parsed.blue);
        let bpc_lift = if black_point {
            read_icc_xyz_tag(&icc, b"bkpt")
                .map(|bk| bk[1].clamp(0.0, 0.12))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        Ok(Self::Matrix {
            icc,
            srgb_to_device,
            inv_r,
            inv_g,
            inv_b,
            bpc_lift,
            forward: Box::new(parsed),
        })
    }

    /// The `OutputProfile` to ask `redlnx_render` to close on during develop.
    /// Built-in profiles render directly into their own primaries; custom ICC
    /// profiles close on ProPhoto RGB (wide gamut) or sRGB before conversion.
    pub fn develop_profile(&self) -> OutputProfile {
        match self {
            Self::Standard(space) => *space,
            Self::Matrix { .. } | Self::Lut { .. } => OutputProfile::Srgb,
        }
    }

    pub fn is_custom(&self) -> bool {
        !matches!(self, Self::Standard(_))
    }

    pub fn icc_bytes(&self) -> Vec<u8> {
        match self {
            Self::Standard(space) => icc_bytes(*space).into_owned(),
            Self::Matrix { icc, .. } | Self::Lut { icc, .. } => icc.clone(),
        }
    }

    /// Convert one linear sRGB pixel `[0, 1]` to encoded target RGB `[0, 1]`.
    #[inline]
    pub fn convert_linear_srgb(&self, linear_srgb: [f32; 3]) -> [f32; 3] {
        match self {
            Self::Standard(space) => {
                let converted = mat3_mul_vec3(&space.srgb_to_output(), linear_srgb);
                [
                    space.oetf(converted[0]),
                    space.oetf(converted[1]),
                    space.oetf(converted[2]),
                ]
            }
            Self::Matrix {
                srgb_to_device,
                inv_r,
                inv_g,
                inv_b,
                bpc_lift,
                ..
            } => {
                let lifted = apply_bpc(linear_srgb, *bpc_lift);
                let device = mat3_mul_vec3(srgb_to_device, lifted);
                [
                    sample_lut(inv_r, device[0]),
                    sample_lut(inv_g, device[1]),
                    sample_lut(inv_b, device[2]),
                ]
            }
            Self::Lut {
                b2a,
                pcs_is_lab,
                bpc_lift,
                ..
            } => {
                let lifted = apply_bpc(linear_srgb, *bpc_lift);
                let pcs = linear_srgb_to_pcs_d50(lifted, *pcs_is_lab, b2a.is_v2_lab);
                b2a.eval(pcs)
            }
        }
    }

    /// Convert encoded sRGB `[0, 255]` (for solid frame colors, page background,
    /// or composited elements) into encoded target RGB `[0, 255]`.
    #[inline]
    pub fn convert_srgb_u8(&self, rgb: [u8; 3]) -> [u8; 3] {
        if matches!(self, Self::Standard(OutputProfile::Srgb)) {
            return rgb;
        }
        let lin = [
            srgb_decode(rgb[0] as f32 / 255.0),
            srgb_decode(rgb[1] as f32 / 255.0),
            srgb_decode(rgb[2] as f32 / 255.0),
        ];
        let out = self.convert_linear_srgb(lin);
        [
            (out[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (out[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (out[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    }

    /// Build a compact 17×17×17 sRGB8 soft-proof round-trip LUT (red fastest,
    /// `17^3 * 3` bytes) for live workspace preview of the selected profile.
    /// `None` for one that says how to print a colour and not how it then looks.
    pub fn soft_proof_lut(&self, paper_white: bool) -> Option<Vec<u8>> {
        if matches!(self, Self::Lut { a2b: None, .. }) {
            return None;
        }
        const N: usize = 17;
        let mut out = Vec::with_capacity(N * N * N * 3);
        let d50_to_d65 = BRADFORD_D50_TO_D65;
        for bi in 0..N {
            let b = bi as f32 / (N - 1) as f32;
            for gi in 0..N {
                let g = gi as f32 / (N - 1) as f32;
                for ri in 0..N {
                    let r = ri as f32 / (N - 1) as f32;
                    let lin = [srgb_decode(r), srgb_decode(g), srgb_decode(b)];
                    let seen_lin = match self {
                        Self::Standard(space) => {
                            let enc = self.convert_linear_srgb(lin);
                            let dev = [space.eotf(enc[0]), space.eotf(enc[1]), space.eotf(enc[2])];
                            let xyz = mat3_mul_vec3(&space.rgb_to_xyz(), dev);
                            mat3_mul_vec3(&XYZ_D65_TO_SRGB, xyz)
                        }
                        Self::Matrix { forward, .. } => {
                            let enc = self.convert_linear_srgb(lin);
                            forward.decode_to_linear_srgb(enc)
                        }
                        Self::Lut {
                            a2b,
                            pcs_is_lab,
                            media_white,
                            ..
                        } => {
                            let dev = self.convert_linear_srgb(lin);
                            if let Some(a2b) = a2b {
                                let pcs = a2b.eval(dev);
                                let mut xyz_d50 = pcs_d50_to_xyz(pcs, *pcs_is_lab, a2b.is_v2_lab);
                                if paper_white && let Some(white) = media_white {
                                    // Scale relative to D50 PCS white for paper-tint simulation.
                                    xyz_d50 = [
                                        xyz_d50[0] * (white[0] / 0.9642),
                                        xyz_d50[1] * white[1],
                                        xyz_d50[2] * (white[2] / 0.8249),
                                    ];
                                }
                                let xyz_d65 = mat3_mul_vec3(&d50_to_d65, xyz_d50);
                                mat3_mul_vec3(&XYZ_D65_TO_SRGB, xyz_d65)
                            } else {
                                lin
                            }
                        }
                    };
                    for channel in seen_lin {
                        out.push((srgb_encode(channel.clamp(0.0, 1.0)) * 255.0).round() as u8);
                    }
                }
            }
        }
        Some(out)
    }
}

#[inline]
fn apply_bpc(rgb: [f32; 3], lift: f32) -> [f32; 3] {
    if lift <= 0.0 {
        return rgb;
    }
    let keep = 1.0 - lift;
    [
        rgb[0].clamp(0.0, 1.0) * keep + lift,
        rgb[1].clamp(0.0, 1.0) * keep + lift,
        rgb[2].clamp(0.0, 1.0) * keep + lift,
    ]
}

fn invert_curve(curve: &IccCurve) -> Vec<f32> {
    const SAMPLES: usize = 4096;
    let mut table = Vec::with_capacity(SAMPLES);
    for index in 0..SAMPLES {
        let target = index as f32 / (SAMPLES - 1) as f32;
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..18 {
            let mid = 0.5 * (lo + hi);
            if curve.decode(mid) < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        table.push(0.5 * (lo + hi));
    }
    table
}

#[inline]
fn sample_lut(table: &[f32], x: f32) -> f32 {
    if table.is_empty() {
        return x.clamp(0.0, 1.0);
    }
    let last = table.len() - 1;
    let pos = x.clamp(0.0, 1.0) * last as f32;
    let i = (pos.floor() as usize).min(last);
    if i >= last {
        return table[last];
    }
    let f = pos - i as f32;
    table[i] * (1.0 - f) + table[i + 1] * f
}

/// 3-in / 3-out ICC LUT pipeline (v2 `mft1`/`mft2` or v4 `mBA ` / `mAB `).
#[derive(Clone)]
pub struct IccLut3D {
    in_curves: [Vec<f32>; 3],
    grid: [usize; 3],
    clut: Vec<[f32; 3]>,
    out_curves: [Vec<f32>; 3],
    /// Optional 3×3 matrix + offset applied before CLUT (v4 `mBA `).
    matrix: Option<([[f32; 3]; 3], [f32; 3])>,
    m_curves: Option<[Vec<f32>; 3]>,
    is_v2_lab: bool,
}

impl IccLut3D {
    /// Evaluate PCS `[0, 1]^3` -> output `[0, 1]^3` with trilinear interpolation.
    fn eval(&self, input: [f32; 3]) -> [f32; 3] {
        let mut v = [
            sample_lut(&self.in_curves[0], input[0]),
            sample_lut(&self.in_curves[1], input[1]),
            sample_lut(&self.in_curves[2], input[2]),
        ];
        if let Some((mat, bias)) = self.matrix {
            let m = mat3_mul_vec3(&mat, v);
            v = [
                (m[0] + bias[0]).clamp(0.0, 1.0),
                (m[1] + bias[1]).clamp(0.0, 1.0),
                (m[2] + bias[2]).clamp(0.0, 1.0),
            ];
        }
        if let Some(m_curves) = &self.m_curves {
            v = [
                sample_lut(&m_curves[0], v[0]),
                sample_lut(&m_curves[1], v[1]),
                sample_lut(&m_curves[2], v[2]),
            ];
        }
        let sampled = if !self.clut.is_empty() {
            trilinear_sample(&self.clut, self.grid, v)
        } else {
            v
        };
        [
            sample_lut(&self.out_curves[0], sampled[0]),
            sample_lut(&self.out_curves[1], sampled[1]),
            sample_lut(&self.out_curves[2], sampled[2]),
        ]
    }
}

fn trilinear_sample(clut: &[[f32; 3]], grid: [usize; 3], v: [f32; 3]) -> [f32; 3] {
    let [g0, g1, g2] = grid;
    if g0 < 2 || g1 < 2 || g2 < 2 {
        return v;
    }
    let pos = [
        v[0].clamp(0.0, 1.0) * (g0 - 1) as f32,
        v[1].clamp(0.0, 1.0) * (g1 - 1) as f32,
        v[2].clamp(0.0, 1.0) * (g2 - 1) as f32,
    ];
    let i0 = (pos[0].floor() as usize).min(g0 - 2);
    let i1 = (pos[1].floor() as usize).min(g1 - 2);
    let i2 = (pos[2].floor() as usize).min(g2 - 2);
    let f0 = pos[0] - i0 as f32;
    let f1 = pos[1] - i1 as f32;
    let f2 = pos[2] - i2 as f32;
    let at = |a: usize, b: usize, c: usize| -> [f32; 3] {
        clut.get((a * g1 + b) * g2 + c).copied().unwrap_or([0.0; 3])
    };
    let lerp = |p: [f32; 3], q: [f32; 3], t: f32| -> [f32; 3] {
        [
            p[0] + (q[0] - p[0]) * t,
            p[1] + (q[1] - p[1]) * t,
            p[2] + (q[2] - p[2]) * t,
        ]
    };
    let c00 = lerp(at(i0, i1, i2), at(i0, i1, i2 + 1), f2);
    let c01 = lerp(at(i0, i1 + 1, i2), at(i0, i1 + 1, i2 + 1), f2);
    let c10 = lerp(at(i0 + 1, i1, i2), at(i0 + 1, i1, i2 + 1), f2);
    let c11 = lerp(at(i0 + 1, i1 + 1, i2), at(i0 + 1, i1 + 1, i2 + 1), f2);
    let c0 = lerp(c00, c01, f1);
    let c1 = lerp(c10, c11, f1);
    lerp(c0, c1, f0)
}

fn be_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be_u16(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
}

fn s15f16(data: &[u8], at: usize) -> Option<f32> {
    data.get(at..at + 4)
        .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f32 / 65536.0)
}

fn find_icc_tag<'a>(icc: &'a [u8], sig: &[u8; 4]) -> Option<&'a [u8]> {
    let count = be_u32(icc, 128)? as usize;
    for index in 0..count.min(256) {
        let at = 132 + index * 12;
        if icc.get(at..at + 4)? == sig {
            let offset = be_u32(icc, at + 4)? as usize;
            let size = be_u32(icc, at + 8)? as usize;
            return icc.get(offset..offset.checked_add(size)?);
        }
    }
    None
}

fn read_icc_xyz_tag(icc: &[u8], sig: &[u8; 4]) -> Option<[f32; 3]> {
    let block = find_icc_tag(icc, sig)?;
    if block.get(0..4) != Some(b"XYZ ") {
        return None;
    }
    Some([s15f16(block, 8)?, s15f16(block, 12)?, s15f16(block, 16)?])
}

fn parse_icc_lut_tag(icc: &[u8], sig: &[u8; 4]) -> Option<IccLut3D> {
    let block = find_icc_tag(icc, sig)?;
    let kind = block.get(0..4)?;
    match kind {
        b"mft1" => parse_mft1(block),
        b"mft2" => parse_mft2(block),
        b"mBA " => parse_mba(block),
        b"mAB " => parse_mab(block),
        _ => None,
    }
}

fn parse_mft1(block: &[u8]) -> Option<IccLut3D> {
    if block.len() < 48 || block[8] != 3 || block[9] != 3 {
        return None;
    }
    let grid = block[10] as usize;
    if !(2..=65).contains(&grid) {
        return None;
    }
    let mut cursor = 48usize;
    let read_table = |at: &mut usize| -> Option<Vec<f32>> {
        let slice = block.get(*at..*at + 256)?;
        *at += 256;
        Some(slice.iter().map(|&v| v as f32 / 255.0).collect())
    };
    let in_curves = [
        read_table(&mut cursor)?,
        read_table(&mut cursor)?,
        read_table(&mut cursor)?,
    ];
    let nodes = grid.checked_mul(grid)?.checked_mul(grid)?;
    let clut_bytes = block.get(cursor..cursor + nodes * 3)?;
    cursor += nodes * 3;
    let clut = clut_bytes
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| {
            [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
            ]
        })
        .collect();
    let out_curves = [
        read_table(&mut cursor)?,
        read_table(&mut cursor)?,
        read_table(&mut cursor)?,
    ];
    Some(IccLut3D {
        in_curves,
        grid: [grid, grid, grid],
        clut,
        out_curves,
        matrix: None,
        m_curves: None,
        // The 65280/65535 scale belongs to the 16-bit encoding alone.
        is_v2_lab: false,
    })
}

fn parse_mft2(block: &[u8]) -> Option<IccLut3D> {
    if block.len() < 52 || block[8] != 3 || block[9] != 3 {
        return None;
    }
    let grid = block[10] as usize;
    if !(2..=65).contains(&grid) {
        return None;
    }
    let in_len = be_u16(block, 48)? as usize;
    let out_len = be_u16(block, 50)? as usize;
    if !(2..=4096).contains(&in_len) || !(2..=4096).contains(&out_len) {
        return None;
    }
    let mut cursor = 52usize;
    let read_table = |at: &mut usize, len: usize| -> Option<Vec<f32>> {
        let slice = block.get(*at..*at + len * 2)?;
        *at += len * 2;
        Some(
            slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]) as f32 / 65535.0)
                .collect(),
        )
    };
    let in_curves = [
        read_table(&mut cursor, in_len)?,
        read_table(&mut cursor, in_len)?,
        read_table(&mut cursor, in_len)?,
    ];
    let nodes = grid.checked_mul(grid)?.checked_mul(grid)?;
    let clut_bytes = block.get(cursor..cursor + nodes * 6)?;
    cursor += nodes * 6;
    let clut = clut_bytes
        .as_chunks::<6>()
        .0
        .iter()
        .map(|c| {
            [
                u16::from_be_bytes([c[0], c[1]]) as f32 / 65535.0,
                u16::from_be_bytes([c[2], c[3]]) as f32 / 65535.0,
                u16::from_be_bytes([c[4], c[5]]) as f32 / 65535.0,
            ]
        })
        .collect();
    let out_curves = [
        read_table(&mut cursor, out_len)?,
        read_table(&mut cursor, out_len)?,
        read_table(&mut cursor, out_len)?,
    ];
    Some(IccLut3D {
        in_curves,
        grid: [grid, grid, grid],
        clut,
        out_curves,
        matrix: None,
        m_curves: None,
        is_v2_lab: true,
    })
}

fn identity_curve() -> Vec<f32> {
    vec![0.0, 1.0]
}

fn parse_v4_curve_at(block: &[u8], offset: usize) -> Option<(Vec<f32>, usize)> {
    let sub = block.get(offset..)?;
    match sub.get(0..4)? {
        b"curv" => {
            let count = be_u32(sub, 8)? as usize;
            let bytes = 12 + count * 2;
            let curve = match count {
                0 => identity_curve(),
                1 => {
                    let gamma = be_u16(sub, 12)? as f32 / 256.0;
                    (0..256).map(|i| (i as f32 / 255.0).powf(gamma)).collect()
                }
                _ => {
                    let slice = sub.get(12..12 + count * 2)?;
                    slice
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_be_bytes([c[0], c[1]]) as f32 / 65535.0)
                        .collect()
                }
            };
            Some((curve, (bytes + 3) & !3))
        }
        b"para" => {
            let kind = be_u16(sub, 8)? as u8;
            let n = match kind {
                0 => 1,
                1 => 3,
                2 => 4,
                3 => 5,
                4 => 7,
                _ => return None,
            };
            let mut params = [1.0_f32, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            for (index, slot) in params.iter_mut().enumerate().take(n) {
                *slot = s15f16(sub, 12 + index * 4)?;
            }
            let parsed = IccCurve::Parametric { kind, params };
            let curve = (0..256).map(|i| parsed.decode(i as f32 / 255.0)).collect();
            Some((curve, (12 + n * 4 + 3) & !3))
        }
        _ => None,
    }
}

fn parse_v4_curves(block: &[u8], offset: usize) -> Option<[Vec<f32>; 3]> {
    if offset == 0 {
        return Some([identity_curve(), identity_curve(), identity_curve()]);
    }
    let (c0, s0) = parse_v4_curve_at(block, offset)?;
    let (c1, s1) = parse_v4_curve_at(block, offset + s0)?;
    let (c2, _) = parse_v4_curve_at(block, offset + s0 + s1)?;
    Some([c0, c1, c2])
}

fn parse_v4_clut(block: &[u8], offset: usize) -> Option<([usize; 3], Vec<[f32; 3]>)> {
    if offset == 0 {
        return Some(([0, 0, 0], Vec::new()));
    }
    let sub = block.get(offset..)?;
    if sub.len() < 20 {
        return None;
    }
    let grid = [sub[0] as usize, sub[1] as usize, sub[2] as usize];
    if grid.iter().any(|&g| !(2..=65).contains(&g)) {
        return None;
    }
    let precision = sub[16];
    let nodes = grid[0].checked_mul(grid[1])?.checked_mul(grid[2])?;
    let data = sub.get(20..)?;
    let clut = match precision {
        1 => data
            .get(..nodes * 3)?
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| {
                [
                    c[0] as f32 / 255.0,
                    c[1] as f32 / 255.0,
                    c[2] as f32 / 255.0,
                ]
            })
            .collect(),
        2 => data
            .get(..nodes * 6)?
            .as_chunks::<6>()
            .0
            .iter()
            .map(|c| {
                [
                    u16::from_be_bytes([c[0], c[1]]) as f32 / 65535.0,
                    u16::from_be_bytes([c[2], c[3]]) as f32 / 65535.0,
                    u16::from_be_bytes([c[4], c[5]]) as f32 / 65535.0,
                ]
            })
            .collect(),
        _ => return None,
    };
    Some((grid, clut))
}

fn parse_v4_matrix(block: &[u8], offset: usize) -> Option<([[f32; 3]; 3], [f32; 3])> {
    if offset == 0 {
        return None;
    }
    let sub = block.get(offset..offset + 48)?;
    let m = [
        [s15f16(sub, 0)?, s15f16(sub, 4)?, s15f16(sub, 8)?],
        [s15f16(sub, 12)?, s15f16(sub, 16)?, s15f16(sub, 20)?],
        [s15f16(sub, 24)?, s15f16(sub, 28)?, s15f16(sub, 32)?],
    ];
    let bias = [s15f16(sub, 36)?, s15f16(sub, 40)?, s15f16(sub, 44)?];
    Some((m, bias))
}

/// ICC v4 `mBA ` (PCS -> device): B-curves -> Matrix -> M-curves -> CLUT -> A-curves.
fn parse_mba(block: &[u8]) -> Option<IccLut3D> {
    if block.len() < 32 || block[8] != 3 || block[9] != 3 {
        return None;
    }
    let b_off = be_u32(block, 12)? as usize;
    let mat_off = be_u32(block, 16)? as usize;
    let m_off = be_u32(block, 20)? as usize;
    let clut_off = be_u32(block, 24)? as usize;
    let a_off = be_u32(block, 28)? as usize;
    let in_curves = parse_v4_curves(block, b_off)?;
    let matrix = parse_v4_matrix(block, mat_off);
    let m_curves = (m_off != 0)
        .then(|| parse_v4_curves(block, m_off))
        .flatten();
    let (grid, clut) = parse_v4_clut(block, clut_off)?;
    let out_curves = parse_v4_curves(block, a_off)?;
    Some(IccLut3D {
        in_curves,
        grid,
        clut,
        out_curves,
        matrix,
        m_curves,
        is_v2_lab: false,
    })
}

/// ICC v4 `mAB ` (device -> PCS, used for soft-proof round-trip): A-curves -> CLUT -> M/B-curves.
fn parse_mab(block: &[u8]) -> Option<IccLut3D> {
    if block.len() < 32 || block[8] != 3 || block[9] != 3 {
        return None;
    }
    let b_off = be_u32(block, 12)? as usize;
    let clut_off = be_u32(block, 24)? as usize;
    let a_off = be_u32(block, 28)? as usize;
    let in_curves = parse_v4_curves(block, a_off)?;
    let (grid, clut) = parse_v4_clut(block, clut_off)?;
    let out_curves = parse_v4_curves(block, b_off)?;
    Some(IccLut3D {
        in_curves,
        grid,
        clut,
        out_curves,
        matrix: None,
        m_curves: None,
        is_v2_lab: false,
    })
}

fn linear_srgb_to_pcs_d50(linear_srgb: [f32; 3], pcs_is_lab: bool, is_v2_lab: bool) -> [f32; 3] {
    let srgb_to_xyz_d65 = inv3(&XYZ_D65_TO_SRGB).unwrap_or(IDENTITY3);
    let d65_to_d50 = inv3(&BRADFORD_D50_TO_D65).unwrap_or(IDENTITY3);
    let xyz_d65 = mat3_mul_vec3(&srgb_to_xyz_d65, linear_srgb);
    let xyz_d50 = mat3_mul_vec3(&d65_to_d50, xyz_d65);
    if !pcs_is_lab {
        // ICC XYZ PCS encoding: u1Fixed15Number (1.0 == 32768 / 65535).
        let scale = 32768.0 / 65535.0;
        return [
            (xyz_d50[0] * scale).clamp(0.0, 1.0),
            (xyz_d50[1] * scale).clamp(0.0, 1.0),
            (xyz_d50[2] * scale).clamp(0.0, 1.0),
        ];
    }
    let [l, a, b] = xyz_d50_to_lab(xyz_d50);
    let v2 = if is_v2_lab { 65280.0 / 65535.0 } else { 1.0 };
    [
        ((l / 100.0) * v2).clamp(0.0, 1.0),
        (((a + 128.0) / 255.0) * v2).clamp(0.0, 1.0),
        (((b + 128.0) / 255.0) * v2).clamp(0.0, 1.0),
    ]
}

fn pcs_d50_to_xyz(pcs: [f32; 3], pcs_is_lab: bool, is_v2_lab: bool) -> [f32; 3] {
    if !pcs_is_lab {
        let scale = 65535.0 / 32768.0;
        return [pcs[0] * scale, pcs[1] * scale, pcs[2] * scale];
    }
    let inv_v2 = if is_v2_lab { 65535.0 / 65280.0 } else { 1.0 };
    let l = (pcs[0] * inv_v2) * 100.0;
    let a = (pcs[1] * inv_v2) * 255.0 - 128.0;
    let b = (pcs[2] * inv_v2) * 255.0 - 128.0;
    lab_to_xyz_d50([l, a, b])
}

fn xyz_d50_to_lab(xyz: [f32; 3]) -> [f32; 3] {
    const WHITE: [f32; 3] = [0.9642, 1.0, 0.8249];
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    let f = |v: f32| {
        if v > EPSILON {
            v.cbrt()
        } else {
            (KAPPA * v + 16.0) / 116.0
        }
    };
    let fx = f((xyz[0] / WHITE[0]).max(0.0));
    let fy = f((xyz[1] / WHITE[1]).max(0.0));
    let fz = f((xyz[2] / WHITE[2]).max(0.0));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_to_xyz_d50(lab: [f32; 3]) -> [f32; 3] {
    const WHITE: [f32; 3] = [0.9642, 1.0, 0.8249];
    const DELTA: f32 = 6.0 / 29.0;
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let inv = |t: f32| {
        if t > DELTA {
            t * t * t
        } else {
            3.0 * DELTA * DELTA * (t - 4.0 / 29.0)
        }
    };
    [inv(fx) * WHITE[0], inv(fy) * WHITE[1], inv(fz) * WHITE[2]]
}

fn estimate_bpc_lift(
    b2a: &IccLut3D,
    a2b: Option<&IccLut3D>,
    pcs_is_lab: bool,
    bkpt: Option<[f32; 3]>,
) -> f32 {
    if let Some(a2b) = a2b {
        let zero_pcs = linear_srgb_to_pcs_d50([0.0, 0.0, 0.0], pcs_is_lab, b2a.is_v2_lab);
        let dev = b2a.eval(zero_pcs);
        let back_pcs = a2b.eval(dev);
        let xyz = pcs_d50_to_xyz(back_pcs, pcs_is_lab, a2b.is_v2_lab);
        return xyz[1].clamp(0.0, 0.184);
    }
    bkpt.map(|bk| bk[1].clamp(0.0, 0.184)).unwrap_or(0.0)
}

// ── Hex Colour & Base64 Helpers ──────────────────────────────────────────────

pub fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        )
    {
        return [r, g, b];
    }
    [0, 0, 0]
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for byte in input.bytes() {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("invalid base64 data in rasterized text".to_string()),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Resolve a watermark library image reference safely (single filename only).
pub fn resolve_plate_image_path(reference: &str) -> Result<PathBuf, String> {
    let name = reference.trim();
    if name.is_empty() || Path::new(name).components().count() != 1 {
        return Err(format!("invalid identity plate image reference: '{name}'"));
    }
    let dir = crate::catalog_dir::watermarks_dir();
    let direct = dir.join(name);
    if direct.is_file() {
        return Ok(direct);
    }
    let found = std::fs::read_dir(&dir).ok().and_then(|entries| {
        entries.flatten().map(|entry| entry.path()).find(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(name))
        })
    });
    found.ok_or_else(|| format!("identity plate image '{name}' not found in watermark library"))
}

// ── Vector PDF Writer (Frames, Multi-Script Text, Logos, ICC, Zero EXIF) ────

/// Write `pages` to a privacy-clean PDF at `path`, returning page count.
/// Frames, page backgrounds, mats, borders and crop marks are emitted as exact
/// PDF vector geometry; photos are embedded once as `/DCTDecode` streams; text
/// in any script embeds as lossless alpha-masked rasters or WinAnsi vector text.
pub fn write_pdf(
    path: &Path,
    pages: &[PrintPageSpec],
    photos: &HashMap<String, RenderedPhoto>,
    color: &PrintColorTransform,
    embed_icc: bool,
) -> Result<usize, String> {
    File::create(path)
        .and_then(|file| write_pdf_stream(BufWriter::new(file), pages, photos, color, embed_icc))
        .map_err(|error| format!("write {}: {error}", path.display()))
}

fn write_pdf_stream(
    out: impl Write,
    pages: &[PrintPageSpec],
    photos: &HashMap<String, RenderedPhoto>,
    color: &PrintColorTransform,
    embed_icc: bool,
) -> io::Result<usize> {
    let mut pdf = Pdf {
        out,
        written: 0,
        offsets: Vec::new(),
    };
    pdf.put(b"%PDF-1.6\n%\xE2\xE3\xCF\xD3\n")?;
    let catalog = pdf.reserve();
    let tree = pdf.reserve();
    let font = pdf.reserve();
    pdf.object(
        catalog,
        &format!(
            "<< /Type /Catalog /Pages {tree} 0 R /ViewerPreferences << /PrintScaling /None >> >>"
        ),
    )?;
    pdf.object(
        font,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    )?;

    let icc_id = if embed_icc {
        let icc = color.icc_bytes();
        let id = pdf.reserve();
        pdf.stream(id, "/N 3 /Alternate /DeviceRGB", icc.len() as u64, &icc[..])?;
        Some(id)
    } else {
        None
    };
    let color_space = match icc_id {
        Some(id) => format!("[/ICCBased {id} 0 R]"),
        None => "/DeviceRGB".to_string(),
    };

    // Embed each unique photo JPEG once so repeat/package sheets stay compact.
    let mut photo_objects: HashMap<String, usize> = HashMap::new();
    for (key, photo) in photos {
        let data = File::open(&photo.jpeg_path)?;
        let bytes = data.metadata()?.len();
        let id = pdf.reserve();
        pdf.stream(
            id,
            &format!(
                "/Type /XObject /Subtype /Image /Width {} /Height {} \
                 /ColorSpace {color_space} /BitsPerComponent 8 /Filter /DCTDecode",
                photo.width, photo.height
            ),
            bytes,
            data,
        )?;
        photo_objects.insert(key.clone(), id);
    }

    // Cache logo plate images across pages.
    let mut logo_objects: HashMap<String, usize> = HashMap::new();
    // Cache opacity ExtGState objects (percent integer 1..=100 -> object id).
    let mut gstates: HashMap<u8, usize> = HashMap::new();

    let mut kids = String::new();
    for page in pages {
        let mut content = String::new();
        let mut xobjects = String::new();
        let mut gs_res = String::new();
        let mut seen_xobj: HashMap<String, ()> = HashMap::new();
        let mut seen_gs: HashMap<u8, ()> = HashMap::new();
        let mut inline_counter = 0usize;

        for op in &page.ops {
            match op {
                PrintOp::Rect {
                    x,
                    y,
                    width,
                    height,
                    colour,
                } => {
                    let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                    let _ = writeln!(
                        content,
                        "{:.4} {:.4} {:.4} rg {:.3} {:.3} {:.3} {:.3} re f",
                        rgb[0] as f32 / 255.0,
                        rgb[1] as f32 / 255.0,
                        rgb[2] as f32 / 255.0,
                        *x * POINTS_PER_MM,
                        (page.height - y - height) * POINTS_PER_MM,
                        *width * POINTS_PER_MM,
                        *height * POINTS_PER_MM,
                    );
                }
                PrintOp::Photo {
                    key,
                    clip,
                    image: img_rect,
                    turn,
                } => {
                    let Some(&obj_id) = photo_objects.get(key) else {
                        continue;
                    };
                    let name = format!("P{obj_id}");
                    if seen_xobj.insert(name.clone(), ()).is_none() {
                        let _ = write!(xobjects, "/{name} {obj_id} 0 R ");
                    }
                    draw_pdf_photo(&mut content, &name, *clip, *img_rect, *turn, page.height);
                }
                PrintOp::Text {
                    x,
                    y,
                    size,
                    text,
                    colour,
                    png,
                } => {
                    let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                    if let Some(raster) = png {
                        let obj = embed_tinted_png_mask(&mut pdf, &raster.png, rgb, &color_space)?;
                        let name = format!("T{inline_counter}");
                        inline_counter += 1;
                        let _ = write!(xobjects, "/{name} {obj} 0 R ");
                        // `drawText` centres the baseline horizontally & vertically.
                        let rect = Rect {
                            x: x - raster.width / 2.0,
                            y: y - raster.height / 2.0,
                            width: raster.width,
                            height: raster.height,
                        };
                        draw_pdf_image_box(&mut content, &name, rect, 0, page.height);
                    } else if !text.is_empty() && text.chars().all(|c| win_ansi(c).is_some()) {
                        draw_pdf_winansi_line(&mut content, text, *x, *y, *size, rgb, page.height);
                    } else if !text.is_empty() {
                        let obj =
                            embed_fallback_text_mask(&mut pdf, text, *size, rgb, &color_space)?;
                        if let Some((obj_id, w_mm, h_mm)) = obj {
                            let name = format!("T{inline_counter}");
                            inline_counter += 1;
                            let _ = write!(xobjects, "/{name} {obj_id} 0 R ");
                            let rect = Rect {
                                x: x - w_mm / 2.0,
                                y: y - h_mm * 0.85,
                                width: w_mm,
                                height: h_mm,
                            };
                            draw_pdf_image_box(&mut content, &name, rect, 0, page.height);
                        }
                    }
                }
                PrintOp::Plate {
                    kind,
                    x,
                    y,
                    width,
                    height,
                    turn,
                    opacity,
                    colour,
                    text,
                    image: image_ref,
                    png,
                } => {
                    let op_pct = (opacity.clamp(0.05, 1.0) * 100.0).round() as u8;
                    let gs_id = if op_pct < 100 {
                        let id = match gstates.get(&op_pct).copied() {
                            Some(id) => id,
                            None => {
                                let id = pdf.reserve();
                                let a = op_pct as f32 / 100.0;
                                pdf.object(
                                    id,
                                    &format!("<< /Type /ExtGState /CA {a:.3} /ca {a:.3} >>"),
                                )?;
                                gstates.insert(op_pct, id);
                                id
                            }
                        };
                        if seen_gs.insert(op_pct, ()).is_none() {
                            let _ = write!(gs_res, "/GS{op_pct} {id} 0 R ");
                        }
                        Some(op_pct)
                    } else {
                        None
                    };

                    if kind == "image" && !image_ref.is_empty() {
                        let obj_id = match logo_objects.get(image_ref).copied() {
                            Some(id) => id,
                            None => {
                                let Ok(logo_path) = resolve_plate_image_path(image_ref) else {
                                    continue;
                                };
                                let Ok(img) = image::open(&logo_path) else {
                                    continue;
                                };
                                let rgba = img.into_rgba8();
                                let id = embed_rgba_image(&mut pdf, &rgba, color, &color_space)?;
                                logo_objects.insert(image_ref.clone(), id);
                                id
                            }
                        };
                        let name = format!("L{obj_id}");
                        if seen_xobj.insert(name.clone(), ()).is_none() {
                            let _ = write!(xobjects, "/{name} {obj_id} 0 R ");
                        }
                        let _ = writeln!(content, "q");
                        if let Some(pct) = gs_id {
                            let _ = writeln!(content, "/GS{pct} gs");
                        }
                        draw_pdf_centered_image(
                            &mut content,
                            &name,
                            *x,
                            *y,
                            *width,
                            *height,
                            *turn,
                            page.height,
                        );
                        let _ = writeln!(content, "Q");
                    } else if kind == "text" {
                        let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                        let _ = writeln!(content, "q");
                        if let Some(pct) = gs_id {
                            let _ = writeln!(content, "/GS{pct} gs");
                        }
                        if let Some(raster) = png {
                            let obj =
                                embed_tinted_png_mask(&mut pdf, &raster.png, rgb, &color_space)?;
                            let name = format!("TP{inline_counter}");
                            inline_counter += 1;
                            let _ = write!(xobjects, "/{name} {obj} 0 R ");
                            let rect = Rect {
                                x: x - raster.width / 2.0,
                                y: y - raster.height / 2.0,
                                width: raster.width,
                                height: raster.height,
                            };
                            draw_pdf_image_box(&mut content, &name, rect, 0, page.height);
                        } else if !text.is_empty()
                            && let Some((obj_id, w_mm, h_mm)) = embed_fallback_text_mask(
                                &mut pdf,
                                text,
                                (*height * 0.7).max(2.0),
                                rgb,
                                &color_space,
                            )?
                        {
                            let name = format!("TP{inline_counter}");
                            inline_counter += 1;
                            let _ = write!(xobjects, "/{name} {obj_id} 0 R ");
                            draw_pdf_centered_image(
                                &mut content,
                                &name,
                                *x,
                                *y,
                                w_mm,
                                h_mm,
                                *turn,
                                page.height,
                            );
                        }
                        let _ = writeln!(content, "Q");
                    }
                }
            }
        }

        let contents = pdf.reserve();
        let compressed = zlib_compress(content.as_bytes())?;
        pdf.stream(
            contents,
            "/Filter /FlateDecode",
            compressed.len() as u64,
            &compressed[..],
        )?;
        let sheet = pdf.reserve();
        let gs_dict = if gs_res.is_empty() {
            String::new()
        } else {
            format!("/ExtGState << {gs_res}>> ")
        };
        pdf.object(
            sheet,
            &format!(
                "<< /Type /Page /Parent {tree} 0 R /MediaBox [0 0 {:.3} {:.3}] \
                 /Resources << /Font << /F1 {font} 0 R >> {gs_dict}/XObject << {xobjects}>> >> \
                 /Contents {contents} 0 R >>",
                page.width * POINTS_PER_MM,
                page.height * POINTS_PER_MM,
            ),
        )?;
        let _ = write!(kids, "{sheet} 0 R ");
    }

    pdf.object(
        tree,
        &format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()),
    )?;
    pdf.finish(catalog)?;
    Ok(pages.len())
}

fn zlib_compress(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}

fn embed_tinted_png_mask<W: Write>(
    pdf: &mut Pdf<W>,
    png_base64: &str,
    rgb: [u8; 3],
    color_space: &str,
) -> io::Result<usize> {
    let bytes = decode_base64(png_base64).map_err(io::Error::other)?;
    let rgba = image::load_from_memory(&bytes)
        .map_err(io::Error::other)?
        .into_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb_raw = Vec::with_capacity((w as usize) * (h as usize) * 3);
    let mut alpha_raw = Vec::with_capacity((w as usize) * (h as usize));
    for pixel in rgba.pixels() {
        rgb_raw.extend_from_slice(&rgb);
        alpha_raw.push(pixel.0[3]);
    }
    let alpha_z = zlib_compress(&alpha_raw)?;
    let smask = pdf.reserve();
    pdf.stream(
        smask,
        &format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} \
             /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode"
        ),
        alpha_z.len() as u64,
        &alpha_z[..],
    )?;
    let rgb_z = zlib_compress(&rgb_raw)?;
    let img = pdf.reserve();
    pdf.stream(
        img,
        &format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} \
             /ColorSpace {color_space} /BitsPerComponent 8 /SMask {smask} 0 R /Filter /FlateDecode"
        ),
        rgb_z.len() as u64,
        &rgb_z[..],
    )?;
    Ok(img)
}

fn embed_fallback_text_mask<W: Write>(
    pdf: &mut Pdf<W>,
    text: &str,
    size_mm: f32,
    rgb: [u8; 3],
    color_space: &str,
) -> io::Result<Option<(usize, f32, f32)>> {
    const FALLBACK_DPI: f32 = 300.0;
    let target_h = ((size_mm / MM_PER_INCH) * FALLBACK_DPI).round().max(12.0) as u32;
    let mask = redlnx_render::watermark::text::rasterize(text, target_h * 4, None);
    if mask.is_empty() {
        return Ok(None);
    }
    let mut rgb_raw = Vec::with_capacity(mask.alpha.len() * 3);
    let mut alpha_raw = Vec::with_capacity(mask.alpha.len());
    for &a in &mask.alpha {
        rgb_raw.extend_from_slice(&rgb);
        alpha_raw.push((a.clamp(0.0, 1.0) * 255.0).round() as u8);
    }
    let alpha_z = zlib_compress(&alpha_raw)?;
    let smask = pdf.reserve();
    pdf.stream(
        smask,
        &format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode",
            mask.width, mask.height
        ),
        alpha_z.len() as u64,
        &alpha_z[..],
    )?;
    let rgb_z = zlib_compress(&rgb_raw)?;
    let img = pdf.reserve();
    pdf.stream(
        img,
        &format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace {color_space} /BitsPerComponent 8 /SMask {smask} 0 R /Filter /FlateDecode",
            mask.width, mask.height
        ),
        rgb_z.len() as u64,
        &rgb_z[..],
    )?;
    let aspect = mask.width as f32 / mask.height.max(1) as f32;
    let h_mm = size_mm * 1.15;
    let w_mm = h_mm * aspect;
    Ok(Some((img, w_mm, h_mm)))
}

fn embed_rgba_image<W: Write>(
    pdf: &mut Pdf<W>,
    rgba: &RgbaImage,
    color: &PrintColorTransform,
    color_space: &str,
) -> io::Result<usize> {
    let (w, h) = rgba.dimensions();
    let mut rgb_raw = Vec::with_capacity((w as usize) * (h as usize) * 3);
    let mut alpha_raw = Vec::with_capacity((w as usize) * (h as usize));
    let mut has_alpha = false;
    for pixel in rgba.pixels() {
        let converted = color.convert_srgb_u8([pixel.0[0], pixel.0[1], pixel.0[2]]);
        rgb_raw.extend_from_slice(&converted);
        alpha_raw.push(pixel.0[3]);
        if pixel.0[3] < 255 {
            has_alpha = true;
        }
    }
    let smask_entry = if has_alpha {
        let alpha_z = zlib_compress(&alpha_raw)?;
        let smask = pdf.reserve();
        pdf.stream(
            smask,
            &format!(
                "/Type /XObject /Subtype /Image /Width {w} /Height {h} \
                 /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode"
            ),
            alpha_z.len() as u64,
            &alpha_z[..],
        )?;
        format!(" /SMask {smask} 0 R")
    } else {
        String::new()
    };
    let rgb_z = zlib_compress(&rgb_raw)?;
    let img = pdf.reserve();
    pdf.stream(
        img,
        &format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} \
             /ColorSpace {color_space} /BitsPerComponent 8{smask_entry} /Filter /FlateDecode"
        ),
        rgb_z.len() as u64,
        &rgb_z[..],
    )?;
    Ok(img)
}

fn pdf_box_matrix(rect: Rect, turn: u8, page_height: f32) -> String {
    let px = rect.x * POINTS_PER_MM;
    let py = (page_height - rect.y - rect.height) * POINTS_PER_MM;
    let pw = rect.width * POINTS_PER_MM;
    let ph = rect.height * POINTS_PER_MM;
    match turn % 4 {
        0 => format!("{pw:.3} 0 0 {ph:.3} {px:.3} {py:.3}"),
        1 => format!("0 {ph:.3} {:.3} 0 {:.3} {py:.3}", -pw, px + pw),
        2 => format!("{:.3} 0 0 {:.3} {:.3} {:.3}", -pw, -ph, px + pw, py + ph),
        _ => format!("0 {:.3} {pw:.3} 0 {px:.3} {:.3}", -ph, py + ph),
    }
}

fn draw_pdf_photo(
    content: &mut String,
    name: &str,
    clip: Rect,
    image_rect: Rect,
    turn: u8,
    page_height: f32,
) {
    let matrix = pdf_box_matrix(image_rect, turn, page_height);
    let _ = writeln!(
        content,
        "q {:.3} {:.3} {:.3} {:.3} re W n {matrix} cm /{name} Do Q",
        clip.x * POINTS_PER_MM,
        (page_height - clip.y - clip.height) * POINTS_PER_MM,
        clip.width * POINTS_PER_MM,
        clip.height * POINTS_PER_MM,
    );
}

fn draw_pdf_image_box(content: &mut String, name: &str, rect: Rect, turn: u8, page_height: f32) {
    let matrix = pdf_box_matrix(rect, turn, page_height);
    let _ = writeln!(content, "q {matrix} cm /{name} Do Q");
}

#[allow(clippy::too_many_arguments)]
fn draw_pdf_centered_image(
    content: &mut String,
    name: &str,
    cx_mm: f32,
    cy_mm: f32,
    width_mm: f32,
    height_mm: f32,
    turn: u8,
    page_height: f32,
) {
    let (disp_w, disp_h) = if turn % 2 == 1 {
        (height_mm, width_mm)
    } else {
        (width_mm, height_mm)
    };
    let rect = Rect {
        x: cx_mm - disp_w / 2.0,
        y: cy_mm - disp_h / 2.0,
        width: disp_w,
        height: disp_h,
    };
    draw_pdf_image_box(content, name, rect, turn, page_height);
}

fn draw_pdf_winansi_line(
    content: &mut String,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    rgb: [u8; 3],
    page_height: f32,
) {
    let _ = write!(
        content,
        "{:.4} {:.4} {:.4} rg BT /F1 {:.3} Tf {:.3} {:.3} Td <",
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        size * POINTS_PER_MM,
        (x - winansi_text_width(text, size) / 2.0) * POINTS_PER_MM,
        (page_height - y) * POINTS_PER_MM,
    );
    for code in text.chars().filter_map(win_ansi) {
        let _ = write!(content, "{code:02X}");
    }
    content.push_str("> Tj ET\n");
}

// ── JPEG Page Compositor & Privacy-Clean JPEG Writer ────────────────────────

/// Render one sheet page to an RGB8 image at `dpi`, executing the exact same
/// `PrintOp` sequence as screen and PDF. Photos are decoded from `photos` (already
/// sharpened, tone-adjusted, and converted to target color space).
pub fn compose_page_rgb(
    page: &PrintPageSpec,
    dpi: f32,
    photos: &HashMap<String, RenderedPhoto>,
    color: &PrintColorTransform,
) -> Result<RgbImage, String> {
    let canvas_w = mm_to_px(page.width, dpi);
    let canvas_h = mm_to_px(page.height, dpi);
    let mut canvas = RgbImage::from_pixel(canvas_w, canvas_h, Rgb([255, 255, 255]));
    // One at a time: a contact sheet of full-size photos does not fit in memory
    // whole, and a photo printed several times comes several times in a row.
    let mut decoded_photo: Option<(&str, RgbImage)> = None;
    let mut decoded_logos: HashMap<&str, RgbaImage> = HashMap::new();

    for op in &page.ops {
        match op {
            PrintOp::Rect {
                x,
                y,
                width,
                height,
                colour,
            } => {
                let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                let x0 = ((x / MM_PER_INCH) * dpi).round().max(0.0) as u32;
                let y0 = ((y / MM_PER_INCH) * dpi).round().max(0.0) as u32;
                let x1 = (((x + width) / MM_PER_INCH) * dpi).round().max(0.0) as u32;
                let y1 = (((y + height) / MM_PER_INCH) * dpi).round().max(0.0) as u32;
                fill_rect(&mut canvas, x0, y0, x1, y1, rgb);
            }
            PrintOp::Photo {
                key,
                clip,
                image: img_rect,
                turn,
            } => {
                let Some(photo) = photos.get(key) else {
                    continue;
                };
                let kept = decoded_photo.take().filter(|(held, _)| *held == key);
                let (_, src) = match kept {
                    Some(kept) => decoded_photo.insert(kept),
                    None => {
                        let loaded = image::open(&photo.jpeg_path)
                            .map_err(|error| format!("read rendered photo: {error}"))?
                            .into_rgb8();
                        decoded_photo.insert((key.as_str(), loaded))
                    }
                };
                let oriented = rotate_rgb_ccw(src, *turn);
                let target_w = mm_to_px(img_rect.width, dpi);
                let target_h = mm_to_px(img_rect.height, dpi);
                let clip_x0 = ((clip.x / MM_PER_INCH) * dpi).round() as i64;
                let clip_y0 = ((clip.y / MM_PER_INCH) * dpi).round() as i64;
                let clip_x1 = (((clip.x + clip.width) / MM_PER_INCH) * dpi).round() as i64;
                let clip_y1 = (((clip.y + clip.height) / MM_PER_INCH) * dpi).round() as i64;
                let img_x0 = ((img_rect.x / MM_PER_INCH) * dpi).round() as i64;
                let img_y0 = ((img_rect.y / MM_PER_INCH) * dpi).round() as i64;
                if oriented.width() == target_w && oriented.height() == target_h {
                    blit_clipped(
                        &mut canvas,
                        &oriented,
                        img_x0,
                        img_y0,
                        clip_x0,
                        clip_y0,
                        clip_x1,
                        clip_y1,
                    );
                    continue;
                }
                // What of the resized photo the page shows, on each axis.
                let shown = |at: i64, size: u32, from: i64, to: i64, page: u32| {
                    let end = (at + i64::from(size)).min(to).min(i64::from(page));
                    let start = at.max(from).max(0);
                    (start < end).then(|| ((start - at) as u32, (end - start) as u32))
                };
                let (Some(across), Some(down)) = (
                    shown(img_x0, target_w, clip_x0, clip_x1, canvas_w),
                    shown(img_y0, target_h, clip_y0, clip_y1, canvas_h),
                ) else {
                    continue;
                };
                let window = redlnx_render::print_window::resize_window(
                    oriented.as_raw(),
                    oriented.dimensions(),
                    (target_w, target_h),
                    across,
                    down,
                )?;
                let window = RgbImage::from_raw(across.1, down.1, window)
                    .ok_or("the resized photo does not fill its window")?;
                blit_clipped(
                    &mut canvas,
                    &window,
                    img_x0 + i64::from(across.0),
                    img_y0 + i64::from(down.0),
                    clip_x0,
                    clip_y0,
                    clip_x1,
                    clip_y1,
                );
            }
            PrintOp::Text {
                x,
                y,
                size,
                text,
                colour,
                png,
            } => {
                let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                if let Some(raster) = png {
                    let bytes = decode_base64(&raster.png)?;
                    let rgba = image::load_from_memory(&bytes)
                        .map_err(|error| format!("decode text raster: {error}"))?
                        .into_rgba8();
                    let tw = mm_to_px(raster.width, dpi);
                    let th = mm_to_px(raster.height, dpi);
                    let scaled = if rgba.width() == tw && rgba.height() == th {
                        rgba
                    } else {
                        image::imageops::resize(
                            &rgba,
                            tw,
                            th,
                            image::imageops::FilterType::Lanczos3,
                        )
                    };
                    let dx = (((x - raster.width / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                    let dy = (((y - raster.height / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                    blend_tinted_mask(&mut canvas, &scaled, dx, dy, rgb, 1.0);
                } else if !text.is_empty() {
                    let target_h = ((*size / MM_PER_INCH) * dpi).round().max(10.0) as u32;
                    let mask = redlnx_render::watermark::text::rasterize(text, target_h * 4, None);
                    if !mask.is_empty() {
                        let dx =
                            ((*x / MM_PER_INCH) * dpi).round() as i64 - (mask.width as i64 / 2);
                        let dy = ((*y / MM_PER_INCH) * dpi).round() as i64
                            - (mask.height as i64 * 4 / 5);
                        blend_alpha_slice(
                            &mut canvas,
                            mask.width,
                            mask.height,
                            &mask.alpha,
                            dx,
                            dy,
                            rgb,
                            1.0,
                        );
                    }
                }
            }
            PrintOp::Plate {
                kind,
                x,
                y,
                width,
                height,
                turn,
                opacity,
                colour,
                text,
                image: image_ref,
                png,
            } => {
                let alpha_scale = opacity.clamp(0.05, 1.0);
                if kind == "image" && !image_ref.is_empty() {
                    if !decoded_logos.contains_key(image_ref.as_str()) {
                        let Ok(path) = resolve_plate_image_path(image_ref) else {
                            continue;
                        };
                        let Ok(img) = image::open(&path) else {
                            continue;
                        };
                        decoded_logos.insert(image_ref.as_str(), img.into_rgba8());
                    }
                    let src = &decoded_logos[image_ref.as_str()];
                    let oriented = rotate_rgba_ccw(src, *turn);
                    let (disp_w, disp_h) = if turn % 2 == 1 {
                        (*height, *width)
                    } else {
                        (*width, *height)
                    };
                    let tw = mm_to_px(disp_w, dpi);
                    let th = mm_to_px(disp_h, dpi);
                    let scaled = image::imageops::resize(
                        &oriented,
                        tw,
                        th,
                        image::imageops::FilterType::Lanczos3,
                    );
                    let dx = (((x - disp_w / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                    let dy = (((y - disp_h / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                    blend_rgba_image(&mut canvas, &scaled, dx, dy, color, alpha_scale);
                } else if kind == "text" {
                    let rgb = color.convert_srgb_u8(parse_hex_rgb(colour));
                    if let Some(raster) = png {
                        let bytes = decode_base64(&raster.png)?;
                        let rgba = image::load_from_memory(&bytes)
                            .map_err(|error| format!("decode plate raster: {error}"))?
                            .into_rgba8();
                        let tw = mm_to_px(raster.width, dpi);
                        let th = mm_to_px(raster.height, dpi);
                        let scaled = if rgba.width() == tw && rgba.height() == th {
                            rgba
                        } else {
                            image::imageops::resize(
                                &rgba,
                                tw,
                                th,
                                image::imageops::FilterType::Lanczos3,
                            )
                        };
                        let dx = (((x - raster.width / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                        let dy = (((y - raster.height / 2.0) / MM_PER_INCH) * dpi).round() as i64;
                        blend_tinted_mask(&mut canvas, &scaled, dx, dy, rgb, alpha_scale);
                    } else if !text.is_empty() {
                        let target_h =
                            ((*height * 0.7 / MM_PER_INCH) * dpi).round().max(12.0) as u32;
                        let mask =
                            redlnx_render::watermark::text::rasterize(text, target_h * 4, None);
                        if !mask.is_empty() {
                            let dx =
                                ((*x / MM_PER_INCH) * dpi).round() as i64 - (mask.width as i64 / 2);
                            let dy = ((*y / MM_PER_INCH) * dpi).round() as i64
                                - (mask.height as i64 / 2);
                            blend_alpha_slice(
                                &mut canvas,
                                mask.width,
                                mask.height,
                                &mask.alpha,
                                dx,
                                dy,
                                rgb,
                                alpha_scale,
                            );
                        }
                    }
                }
            }
        }
    }
    Ok(canvas)
}

/// Encode `rgb` as a privacy-clean JPEG (no EXIF, GPS or XMP) with physical
/// JFIF DPI header and optional ICC profile chunks.
pub fn encode_print_jpeg(
    rgb: &RgbImage,
    dpi: u16,
    quality: u8,
    icc: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let raw = redlnx_core::preview_jpeg::encode_rgb8(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        quality.clamp(60, 100),
    )
    .map_err(|error| format!("encode print JPEG: {error}"))?;
    inject_jfif_and_icc(&raw, dpi.max(72), icc)
}

/// Insert JFIF DPI (`APP0`) and optional chunked `APP2 ICC_PROFILE` right after
/// SOI (`FF D8`), never carrying any EXIF or XMP segments.
pub fn inject_jfif_and_icc(jpeg: &[u8], dpi: u16, icc: Option<&[u8]>) -> Result<Vec<u8>, String> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return Err("JPEG stream missing SOI".to_string());
    }
    let dpi_be = dpi.to_be_bytes();
    let has_jfif = jpeg.len() >= 20
        && jpeg[2] == 0xFF
        && jpeg[3] == 0xE0
        && jpeg[4] == 0x00
        && jpeg[5] == 0x10
        && &jpeg[6..11] == b"JFIF\0";
    let body_start = if has_jfif { 20 } else { 2 };
    let icc_slice = icc.unwrap_or(&[]);
    let icc_chunks = if icc_slice.is_empty() {
        0
    } else {
        icc_slice.len().div_ceil(ICC_MAX_CHUNK)
    };
    if icc_chunks > usize::from(u8::MAX) {
        return Err("ICC profile exceeds JPEG chunk limit".to_string());
    }
    let mut out = Vec::with_capacity(jpeg.len() + 20 + icc_slice.len() + icc_chunks * 18);
    if has_jfif {
        out.extend_from_slice(&jpeg[..20]);
        out[13] = 1; // dots per inch
        out[14..16].copy_from_slice(&dpi_be);
        out[16..18].copy_from_slice(&dpi_be);
    } else {
        out.extend_from_slice(&[
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x01,
            dpi_be[0], dpi_be[1], dpi_be[0], dpi_be[1], 0x00, 0x00,
        ]);
    }
    if icc_chunks > 0 {
        let total = icc_chunks as u8;
        for (idx, chunk) in icc_slice.chunks(ICC_MAX_CHUNK).enumerate() {
            let len = (2 + 14 + chunk.len()) as u16;
            out.extend_from_slice(&[0xFF, 0xE2]);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(b"ICC_PROFILE\0");
            out.push((idx + 1) as u8);
            out.push(total);
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&jpeg[body_start..]);
    Ok(out)
}

fn fill_rect(canvas: &mut RgbImage, x0: u32, y0: u32, x1: u32, y1: u32, rgb: [u8; 3]) {
    let w = canvas.width();
    let h = canvas.height();
    let x0 = x0.min(w);
    let x1 = x1.min(w);
    let y0 = y0.min(h);
    let y1 = y1.min(h);
    let pixel = Rgb(rgb);
    for y in y0..y1 {
        for x in x0..x1 {
            canvas.put_pixel(x, y, pixel);
        }
    }
}

fn rotate_rgb_ccw(src: &RgbImage, turn: u8) -> Cow<'_, RgbImage> {
    match turn % 4 {
        1 => Cow::Owned(image::imageops::rotate270(src)),
        2 => Cow::Owned(image::imageops::rotate180(src)),
        3 => Cow::Owned(image::imageops::rotate90(src)),
        _ => Cow::Borrowed(src),
    }
}

fn rotate_rgba_ccw(src: &RgbaImage, turn: u8) -> RgbaImage {
    match turn % 4 {
        1 => image::imageops::rotate270(src),
        2 => image::imageops::rotate180(src),
        3 => image::imageops::rotate90(src),
        _ => src.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_clipped(
    canvas: &mut RgbImage,
    src: &RgbImage,
    img_x0: i64,
    img_y0: i64,
    clip_x0: i64,
    clip_y0: i64,
    clip_x1: i64,
    clip_y1: i64,
) {
    let cw = canvas.width() as i64;
    let ch = canvas.height() as i64;
    let x_start = clip_x0.max(img_x0).max(0);
    let y_start = clip_y0.max(img_y0).max(0);
    let x_end = clip_x1.min(img_x0 + src.width() as i64).min(cw);
    let y_end = clip_y1.min(img_y0 + src.height() as i64).min(ch);
    for dy in y_start..y_end {
        let sy = (dy - img_y0) as u32;
        for dx in x_start..x_end {
            let sx = (dx - img_x0) as u32;
            canvas.put_pixel(dx as u32, dy as u32, *src.get_pixel(sx, sy));
        }
    }
}

fn blend_tinted_mask(
    canvas: &mut RgbImage,
    mask: &RgbaImage,
    ox: i64,
    oy: i64,
    rgb: [u8; 3],
    opacity: f32,
) {
    let cw = canvas.width() as i64;
    let ch = canvas.height() as i64;
    for my in 0..mask.height() as i64 {
        let dy = oy + my;
        if dy < 0 || dy >= ch {
            continue;
        }
        for mx in 0..mask.width() as i64 {
            let dx = ox + mx;
            if dx < 0 || dx >= cw {
                continue;
            }
            let a = (mask.get_pixel(mx as u32, my as u32).0[3] as f32 / 255.0) * opacity;
            if a <= 0.0 {
                continue;
            }
            let dst = canvas.get_pixel_mut(dx as u32, dy as u32);
            for c in 0..3 {
                dst.0[c] = (rgb[c] as f32 * a + dst.0[c] as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_alpha_slice(
    canvas: &mut RgbImage,
    mw: u32,
    mh: u32,
    alpha: &[f32],
    ox: i64,
    oy: i64,
    rgb: [u8; 3],
    opacity: f32,
) {
    let cw = canvas.width() as i64;
    let ch = canvas.height() as i64;
    for my in 0..mh as i64 {
        let dy = oy + my;
        if dy < 0 || dy >= ch {
            continue;
        }
        for mx in 0..mw as i64 {
            let dx = ox + mx;
            if dx < 0 || dx >= cw {
                continue;
            }
            let a = alpha[(my as usize) * (mw as usize) + (mx as usize)].clamp(0.0, 1.0) * opacity;
            if a <= 0.0 {
                continue;
            }
            let dst = canvas.get_pixel_mut(dx as u32, dy as u32);
            for c in 0..3 {
                dst.0[c] = (rgb[c] as f32 * a + dst.0[c] as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
}

fn blend_rgba_image(
    canvas: &mut RgbImage,
    src: &RgbaImage,
    ox: i64,
    oy: i64,
    color: &PrintColorTransform,
    opacity: f32,
) {
    let cw = canvas.width() as i64;
    let ch = canvas.height() as i64;
    for sy in 0..src.height() as i64 {
        let dy = oy + sy;
        if dy < 0 || dy >= ch {
            continue;
        }
        for sx in 0..src.width() as i64 {
            let dx = ox + sx;
            if dx < 0 || dx >= cw {
                continue;
            }
            let px = src.get_pixel(sx as u32, sy as u32).0;
            let a = (px[3] as f32 / 255.0) * opacity;
            if a <= 0.0 {
                continue;
            }
            let rgb = color.convert_srgb_u8([px[0], px[1], px[2]]);
            let dst = canvas.get_pixel_mut(dx as u32, dy as u32);
            for c in 0..3 {
                dst.0[c] = (rgb[c] as f32 * a + dst.0[c] as f32 * (1.0 - a)).round() as u8;
            }
        }
    }
}

// ── Low-Level PDF Writer & WinAnsi Metrics ───────────────────────────────────

struct Pdf<W: Write> {
    out: W,
    written: u64,
    offsets: Vec<u64>,
}

impl<W: Write> Pdf<W> {
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn reserve(&mut self) -> usize {
        self.offsets.push(0);
        self.offsets.len()
    }

    fn open(&mut self, id: usize) -> io::Result<()> {
        self.offsets[id - 1] = self.written;
        self.put(format!("{id} 0 obj\n").as_bytes())
    }

    fn object(&mut self, id: usize, body: &str) -> io::Result<()> {
        self.open(id)?;
        self.put(body.as_bytes())?;
        self.put(b"\nendobj\n")
    }

    fn stream(
        &mut self,
        id: usize,
        entries: &str,
        length: u64,
        mut data: impl Read,
    ) -> io::Result<()> {
        self.open(id)?;
        self.put(format!("<< {entries} /Length {length} >>\nstream\n").as_bytes())?;
        self.written += io::copy(&mut data, &mut self.out)?;
        self.put(b"\nendstream\nendobj\n")
    }

    fn finish(mut self, catalog: usize) -> io::Result<()> {
        let table = self.written;
        let size = self.offsets.len() + 1;
        let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for offset in &self.offsets {
            let _ = writeln!(end, "{offset:010} 00000 n ");
        }
        let _ = write!(
            end,
            "trailer\n<< /Size {size} /Root {catalog} 0 R >>\nstartxref\n{table}\n%%EOF\n"
        );
        self.put(end.as_bytes())?;
        self.out.flush()
    }
}

fn win_ansi(ch: char) -> Option<u8> {
    Some(match ch {
        ' '..='~' | '\u{a0}'..='\u{ff}' => ch as u8,
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8a,
        '‹' => 0x8b,
        'Œ' => 0x8c,
        'Ž' => 0x8e,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9a,
        '›' => 0x9b,
        'œ' => 0x9c,
        'ž' => 0x9e,
        'Ÿ' => 0x9f,
        _ => return None,
    })
}

fn winansi_text_width(text: &str, size: f32) -> f32 {
    let thousandths: u32 = text
        .chars()
        .filter_map(win_ansi)
        .map(|code| u32::from(HELVETICA_WIDTHS[usize::from(code) - 32]))
        .sum();
    thousandths as f32 * size / 1000.0
}

#[rustfmt::skip]
const HELVETICA_WIDTHS: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 350,
    556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350,
    350, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];

#[cfg(test)]
#[path = "print_sheet_tests.rs"]
mod tests;
