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

use crate::app_paths::default_runtime_assets_dir;
use redlnx_common::{CameraProfile, DevelopSettings, FilmSimulation};
use redlnx_core::raw_processor::DcpIdentity;
use redlnx_render::{Lut3D, PostLut, read_cube};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const CAMERA_LOOKS_URL: &str = "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v1-camera-looks-f/redlnx-camera-looks-f-v1.zip";
pub const CAMERA_LOOKS_ARCHIVE: &str = "redlnx-camera-looks-f-v1.zip";
pub const CAMERA_LOOKS_SHA256: &str =
    "7b5266f1e15e9b7bf8f40919a5d00b56892c6158f291486bac6410d44ef6830e";
pub const CAMERA_LOOKS_PACK_DIR: &str = "f-v1";

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraLookDescriptor {
    pub id: &'static str,
    pub file: &'static str,
}

pub const CAMERA_LOOKS: [CameraLookDescriptor; 6] = [
    CameraLookDescriptor {
        id: "F-CC",
        file: "f-cc.cube",
    },
    CameraLookDescriptor {
        id: "F-PR",
        file: "f-pr.cube",
    },
    CameraLookDescriptor {
        id: "F-VE",
        file: "f-ve.cube",
    },
    CameraLookDescriptor {
        id: "F-AS",
        file: "f-as.cube",
    },
    CameraLookDescriptor {
        id: "F-MO",
        file: "f-mo.cube",
    },
    CameraLookDescriptor {
        id: "F-AC",
        file: "f-ac.cube",
    },
];

static LUT_CACHE: OnceLock<Mutex<BTreeMap<PathBuf, Arc<Lut3D>>>> = OnceLock::new();

pub fn camera_looks_dir() -> PathBuf {
    default_runtime_assets_dir()
        .join("camera-looks")
        .join(CAMERA_LOOKS_PACK_DIR)
}

pub fn imported_dcp_dir() -> PathBuf {
    crate::catalog_dir::camera_profiles_dir().join("imported")
}

pub fn installed_looks() -> Vec<CameraLookDescriptor> {
    let base = camera_looks_dir();
    CAMERA_LOOKS
        .iter()
        .copied()
        .filter(|look| base.join(look.file).is_file())
        .collect()
}

/// The installed camera looks as film looks for the look carousel.
pub fn camera_look_pack_entries() -> Vec<redlnx_render::PackLook> {
    let base = camera_looks_dir();
    installed_looks()
        .into_iter()
        .filter_map(|look| {
            Some(redlnx_render::PackLook {
                key: format!("camera-looks/{}", look.id),
                label: look.id.to_string(),
                pack: "camera-looks".to_string(),
                attribution: "darktable (GPL-3.0-or-later)".to_string(),
                colorspace: redlnx_render::PackColorspace::Srgb,
                file: base.join(look.file),
                lut: load_lut(&look)?,
            })
        })
        .collect()
}

pub fn imported_dcp_files() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(imported_dcp_dir()) else {
        return Vec::new();
    };
    // The extension first and the entry's own file type: a DCP import is
    // thousands of profiles, and a stat per file cost every Fuji open ~150 ms
    // on Windows. Only a link is resolved through the filesystem.
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let dcp = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dcp"));
            let file = entry
                .file_type()
                .is_ok_and(|kind| kind.is_file() || (kind.is_symlink() && path.is_file()));
            (dcp && file).then_some(path)
        })
        .collect();
    files.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    });
    files
}

/// How one imported `.dcp` presents itself in the dropdown.
///
/// Both halves come from one read of the profile header (one per candidate file
/// when the dropdown opens).
pub struct ImportedDcpNaming {
    /// The section the row belongs under, e.g. `"Nikon → Z 6"`, read from the
    /// profile's `UniqueCameraModel` (file names spell one body several ways).
    /// Without the tag, the file name's opening words; `None` when those do not
    /// split into a body, and the caller shows the generic section.
    pub group: Option<String>,
    /// What the row itself reads: the file stem with the camera name taken off
    /// its head (the section header above already declares the body), with any
    /// third-party brand token redacted.
    pub label: String,
}

pub fn imported_dcp_naming(path: &Path, stem: &str) -> ImportedDcpNaming {
    let camera_name = redlnx_core::raw_processor::read_dcp_camera_name(path);
    match camera_name.as_deref() {
        Some(name) => ImportedDcpNaming {
            group: camera_name_group(name),
            label: sovereign_profile_label(
                &stem_without_camera_name(stem, name).unwrap_or_else(|| stem.to_string()),
            ),
        },
        // No tag: derive the section from the file name's opening words.
        None => ImportedDcpNaming {
            group: file_name_group(stem),
            label: sovereign_profile_label(stem),
        },
    }
}

/// Strip a third-party brand token from a user-facing profile label ("<brand>
/// Standard" reads "Standard"); the sidecar keeps the tag verbatim. Only the
/// standalone token is removed: a colour-space name that contains it stays.
pub fn sovereign_profile_label(text: &str) -> String {
    let cleaned: Vec<&str> = text
        .split_whitespace()
        .filter(|word| !word.eq_ignore_ascii_case("adobe"))
        .collect();
    let cleaned = cleaned.join(" ");
    if cleaned.is_empty() {
        text.to_string()
    } else {
        cleaned
    }
}

/// The section an untagged profile falls under, guessed from the file name:
/// first word as the make (the `OM SYSTEM` run is one make), the next one or
/// two words as the model (`EOS <body>`). Same shape as [`camera_name_group`],
/// but bounded because the stem also carries the rendering after the body.
fn file_name_group(stem: &str) -> Option<String> {
    let words: Vec<&str> = stem.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let first = words[0];
    let compound_om = first.eq_ignore_ascii_case("om")
        && words
            .get(1)
            .is_some_and(|word| word.eq_ignore_ascii_case("system"));
    let (make, model_start) = if compound_om {
        (
            format!(
                "{} {}",
                normalized_brand_case(first),
                normalized_brand_case(words[1])
            ),
            2,
        )
    } else {
        (normalized_brand_case(first), 1)
    };
    let model_words = usize::from(
        make.eq_ignore_ascii_case("canon")
            && words
                .get(model_start)
                .is_some_and(|word| word.eq_ignore_ascii_case("eos")),
    ) + 1;
    let model = words.get(model_start..model_start + model_words)?.join(" ");
    (!model.is_empty()).then(|| format!("{} → {model}", sovereign_profile_label(&make)))
}

/// The stem minus the camera name it opens with: `FUJIFILM X-H2 Standard`
/// under a `FUJIFILM X-H2` profile reads `Standard`. `None` when the stem
/// does not start with that name, or when nothing survives it; the row then
/// keeps the whole stem.
fn stem_without_camera_name(stem: &str, camera_name: &str) -> Option<String> {
    let camera_name = camera_name.trim();
    if camera_name.is_empty()
        || !stem
            .get(..camera_name.len())?
            .eq_ignore_ascii_case(camera_name)
    {
        return None;
    }
    let rest = stem[camera_name.len()..]
        .trim_matches(|ch: char| ch.is_whitespace() || "-_.,:–—".contains(ch));
    (!rest.is_empty()).then(|| rest.to_string())
}

/// Split a `UniqueCameraModel` into `"<Make> → <Model>"`: leading token as the
/// make (the whole `OM …` run for the one multi-word brand), everything after
/// it as the model (`Mark IV` belongs to the body).
fn camera_name_group(unique_camera_model: &str) -> Option<String> {
    let words: Vec<&str> = unique_camera_model.split_whitespace().collect();
    let (first, rest) = words.split_first()?;
    let mut make = vec![normalized_brand_case(first)];
    let mut model_start = 0;
    if first.eq_ignore_ascii_case("om") {
        while let Some(word) = rest.get(model_start).filter(|word| {
            ["system", "digital", "solutions"]
                .iter()
                .any(|part| word.eq_ignore_ascii_case(part))
        }) {
            make.push(normalized_brand_case(word));
            model_start += 1;
        }
    }
    let model = rest[model_start..].join(" ");
    (!model.is_empty()).then(|| format!("{} → {model}", make.join(" ")))
}

/// `NIKON` -> `Nikon`, so one maker spelled two ways opens one section. Short
/// all-caps tokens (`OM`, `DJI`) and mixed-case names stay verbatim.
fn normalized_brand_case(word: &str) -> String {
    let shouting = word.len() > 3 && word.chars().all(|ch| !ch.is_lowercase());
    if !shouting {
        return word.to_string();
    }
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_string() + &chars.as_str().to_lowercase(),
        None => word.to_string(),
    }
}

pub fn resolve_imported_dcp(profile: &CameraProfile) -> Option<PathBuf> {
    let CameraProfile::Custom(name) = profile else {
        return None;
    };
    let file_name = Path::new(name).file_name()?;
    let candidate = imported_dcp_dir().join(file_name);
    candidate.is_file().then_some(candidate)
}

/// The imported profile that renders the photo's film simulation on this body.
/// DCP-first: an imported profile outranks the community look pack and the
/// internal preset.
///
/// Identity comes from the tags: `UniqueCameraModel` names the body and
/// `ProfileName` carries the same string the sidecar would
/// ([`redlnx_xmp::encode_camera_profile`]).
///
/// The file-name pre-filter bounds the header reads (an import can hold
/// thousands of profiles): a profile whose file name does not name the body is
/// never auto-selected, only picked by hand.
pub fn camera_matched_dcp(model: Option<&str>, simulation: FilmSimulation) -> Option<PathBuf> {
    pick_camera_matched_dcp(imported_dcp_files(), model, simulation, |path| {
        redlnx_core::raw_processor::read_dcp_identity(path)
    })
}

/// The selector itself, over a supplied inventory and identity source. Pure (no
/// filesystem access of its own) so the precedence it encodes is testable
/// without an installed profile library.
fn pick_camera_matched_dcp(
    files: Vec<PathBuf>,
    model: Option<&str>,
    simulation: FilmSimulation,
    identity_of: impl Fn(&Path) -> DcpIdentity,
) -> Option<PathBuf> {
    let body = squashed(model?);
    // One or two characters match half an inventory; a body is never named that
    // briefly, so a stub model is treated as no model at all.
    if body.len() < 2 {
        return None;
    }
    let wanted = squashed(&redlnx_xmp::encode_camera_profile(
        &redlnx_common::camera_profile_for_film_simulation(simulation),
    ));
    if wanted.is_empty() {
        return None;
    }
    files.into_iter().find(|path| {
        let Some(stem) = path
            .file_stem()
            .map(|stem| squashed(&stem.to_string_lossy()))
        else {
            return false;
        };
        if !stem.contains(&body) {
            return false;
        }
        let identity = identity_of(path);
        // A profile without tags is judged on its file name: the pre-filter
        // proved the body, and the stem's tail names the rendering.
        let body_ok = identity
            .camera
            .as_deref()
            .is_none_or(|camera| squashed(camera).contains(&body));
        let rendering_ok = identity
            .profile_name
            .as_deref()
            .map_or_else(|| stem.ends_with(&wanted), |name| squashed(name) == wanted);
        body_ok && rendering_ok
    })
}

/// A name reduced to lowercase letters and digits, so EXIF, profile tags and
/// file names compare regardless of separators and case (`X-H2`, `Camera
/// PROVIA/Standard`).
fn squashed(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The community look a prepared render carries, read back off the
/// adjustments: [`prepare_camera_look`] rewrites `camera_profile` with the
/// look's id, so this cannot disagree with what ran.
pub fn prepared_camera_look(
    adjustments: &DevelopSettings,
) -> Option<&'static CameraLookDescriptor> {
    manual_look(&adjustments.camera_profile)
}

pub fn prepare_camera_look(adjustments: &mut DevelopSettings) -> Option<PostLut> {
    let descriptor = camera_look_for(
        &adjustments.camera_profile,
        resolve_imported_dcp(&adjustments.camera_profile).is_some(),
    )?;
    let lut = load_lut(descriptor)?;
    adjustments.camera_profile = CameraProfile::Custom(descriptor.id.to_string());
    adjustments.film_simulation = None;
    Some(PostLut { lut, weight: 1.0 })
}

pub fn prepare_render_sources(
    adjustments: &mut DevelopSettings,
) -> (Option<PostLut>, Option<PathBuf>) {
    let camera_look = prepare_camera_look(adjustments);
    let dcp_path = resolve_imported_dcp(&adjustments.camera_profile);
    if dcp_path.is_some() {
        adjustments.film_simulation = None;
    }
    adjustments.dcp_look = dcp_path
        .as_deref()
        .and_then(|path| redlnx_core::raw_processor::load_dcp_profile(path).ok())
        .map(|profile| profile.look);
    (camera_look, dcp_path)
}

/// The look a develop saved as its profile, if any; a film simulation brings none.
///
/// DCP-first: with an imported profile driving colour the look must not fire,
/// because [`prepare_camera_look`] rewrites `camera_profile` and would drop the
/// DCP.
fn camera_look_for(
    profile: &CameraProfile,
    imported_dcp_active: bool,
) -> Option<&'static CameraLookDescriptor> {
    if imported_dcp_active {
        return None;
    }
    manual_look(profile)
}

fn manual_look(profile: &CameraProfile) -> Option<&'static CameraLookDescriptor> {
    let CameraProfile::Custom(id) = profile else {
        return None;
    };
    CAMERA_LOOKS.iter().find(|look| look.id == id)
}

fn load_lut(descriptor: &CameraLookDescriptor) -> Option<Arc<Lut3D>> {
    let path = camera_looks_dir().join(descriptor.file);
    if !path.is_file() {
        return None;
    }
    let cache = LUT_CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(lut) = guard.get(&path)
    {
        return Some(lut.clone());
    }
    let lut = Arc::new(read_cube(BufReader::new(File::open(&path).ok()?)).ok()?);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(path, lut.clone());
    }
    Some(lut)
}
