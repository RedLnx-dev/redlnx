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

use std::fs::File;
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};

use redlnx_common::{AlterEgo, StyleProfile};
use redlnx_render::read_cube;
use serde_json::{Value, json};
use tauri::State;
use uuid::Uuid;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::state::AppState;

#[path = "style_pack_family.rs"]
mod style_pack_family;
#[path = "style_pack_update.rs"]
mod style_pack_update;

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum StylePackSource {
    StyleId(Uuid),
}

#[derive(Debug, Clone)]
struct PackBuild {
    id: Uuid,
    name: String,
    slug: String,
    kind: &'static str,
    provenance: Value,
    parametric: Option<Value>,
    profiles: Vec<StyleProfile>,
    models: Vec<PackModelRef>,
    looks: Vec<PackLookRef>,
    cover: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct PackModelRef {
    profile_id: Uuid,
    source: PathBuf,
    file: String,
}

#[derive(Debug, Clone)]
struct PackLookRef {
    key: String,
    source_cube: PathBuf,
    file: String,
    weight: f32,
}

const MAX_STYLE_PACK_ENTRIES: usize = 128;
const MAX_STYLE_PACK_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_STYLE_PACK_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

struct StagingCleanup {
    paths: Vec<PathBuf>,
}

impl StagingCleanup {
    fn new(path: PathBuf) -> Self {
        Self { paths: vec![path] }
    }

    fn track(&mut self, path: PathBuf) {
        self.paths.push(path);
    }

    fn disarm(&mut self) {
        self.paths.clear();
    }
}

impl Drop for StagingCleanup {
    fn drop(&mut self) {
        for path in self.paths.iter().rev() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

fn validate_archive_layout<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<String, String> {
    if zip.len() > MAX_STYLE_PACK_ENTRIES {
        return Err(format!(
            "style pack has {} entries; limit is {MAX_STYLE_PACK_ENTRIES}",
            zip.len()
        ));
    }

    let mut root: Option<String> = None;
    let mut declared_total = 0_u64;
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|e| e.to_string())?;
        let entry_name = entry.name().map_err(|e| e.to_string())?;
        if entry.size() > MAX_STYLE_PACK_ENTRY_BYTES {
            return Err(format!(
                "archive entry {entry_name} declares {} bytes; per-entry limit is {MAX_STYLE_PACK_ENTRY_BYTES}",
                entry.size()
            ));
        }
        declared_total = declared_total
            .checked_add(entry.size())
            .ok_or_else(|| "style pack declared size overflow".to_string())?;
        if declared_total > MAX_STYLE_PACK_TOTAL_BYTES {
            return Err(format!(
                "style pack declares {declared_total} bytes; total limit is {MAX_STYLE_PACK_TOTAL_BYTES}"
            ));
        }

        let Some(name) = entry.enclosed_name() else {
            return Err(format!("unsafe path in archive: {entry_name}"));
        };
        let Some(std::path::Component::Normal(first)) = name.components().next() else {
            return Err(format!("unsafe path in archive: {entry_name}"));
        };
        let first = first.to_string_lossy().to_string();
        match &root {
            None => root = Some(first),
            Some(existing) if *existing == first => {}
            Some(_) => return Err("archive has more than one top-level directory".to_string()),
        }
    }
    root.ok_or_else(|| "archive is empty".to_string())
}

fn extract_archive<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    target: &Path,
) -> Result<(), String> {
    let mut extracted_total = 0_u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let entry_name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let rel: PathBuf = entry
            .enclosed_name()
            .ok_or_else(|| format!("unsafe path in archive: {entry_name}"))?
            .components()
            .skip(1)
            .collect();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest = target.join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let mut bytes = Vec::with_capacity(
            usize::try_from(entry.size().min(MAX_STYLE_PACK_ENTRY_BYTES)).unwrap_or(0),
        );
        (&mut entry)
            .take(MAX_STYLE_PACK_ENTRY_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("extract {entry_name}: {e}"))?;
        let copied = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if copied > MAX_STYLE_PACK_ENTRY_BYTES {
            return Err(format!(
                "archive entry {entry_name} exceeds the {MAX_STYLE_PACK_ENTRY_BYTES}-byte limit"
            ));
        }
        extracted_total = extracted_total
            .checked_add(copied)
            .ok_or_else(|| "style pack extracted size overflow".to_string())?;
        if extracted_total > MAX_STYLE_PACK_TOTAL_BYTES {
            return Err(format!(
                "style pack exceeds the {MAX_STYLE_PACK_TOTAL_BYTES}-byte extracted limit"
            ));
        }
        redlnx_common::canonical_io::atomic_write_canonical(&dest, &bytes)
            .map_err(|e| format!("write {}: {e}", dest.display()))?;
    }
    Ok(())
}

/// Import a `.redlnxstyle` archive through the catalog scanner. New IDs install
/// at a collision-free path; an existing ID with changed content replaces its
/// baseline only while the local family still matches it. Equal content remains
/// a duplicate and does not create another installed directory.
#[derive(Debug, serde::Serialize)]
pub struct StylePackImportOutcome {
    pub name: String,
    pub slug: String,
    pub duplicate: bool,
    pub updated: bool,
}

#[tauri::command]
pub async fn import_style_pack(
    path: String,
    state: State<'_, AppState>,
) -> Result<StylePackImportOutcome, String> {
    let archive_path = PathBuf::from(&path);
    let styles_root = redlnx_app::catalog_dir::styles_dir();
    std::fs::create_dir_all(&styles_root)
        .map_err(|e| format!("create {}: {e}", styles_root.display()))?;

    let file =
        File::open(&archive_path).map_err(|e| format!("open {}: {e}", archive_path.display()))?;
    let mut zip = zip::ZipArchive::new(BufReader::new(file))
        .map_err(|e| format!("read {}: {e}", archive_path.display()))?;

    let root = validate_archive_layout(&mut zip)?;
    let staging_root = styles_root.join(format!(".import-{}", Uuid::now_v7()));
    let staging_target = staging_root.join(&root);
    std::fs::create_dir(&staging_root)
        .map_err(|e| format!("create {}: {e}", staging_root.display()))?;
    let mut cleanup = StagingCleanup::new(staging_root.clone());

    extract_archive(&mut zip, &staging_target)?;
    let scanned = redlnx_catalog::scan_styles_dirs(std::slice::from_ref(&staging_root));
    let Some(mut manifest) = scanned.into_iter().find(|m| m.path == staging_target) else {
        return Err(format!(
            "not a valid .redlnxstyle pack: {}",
            archive_path.display()
        ));
    };
    let mut profiles = style_pack_family::load_profiles(&manifest)?;
    let pool = super::library::library_pool().await?;
    let store = redlnx_catalog::Store::new(pool);

    if let Some(existing) = store
        .style_by_id(manifest.id)
        .await
        .map_err(|error| error.to_string())?
    {
        if existing.content_hash == manifest.content_hash.as_deref().unwrap_or_default() {
            return Ok(StylePackImportOutcome {
                name: manifest.name,
                slug: existing.slug,
                duplicate: true,
                updated: false,
            });
        }

        style_pack_update::replace(
            &store,
            style_pack_update::UpdateContext {
                styles_root: &styles_root,
                library: &state.style_library,
                library_path: &state.style_library_path,
                existing_id: existing.id,
                existing_path: &existing.path,
                staging_target: &staging_target,
            },
            &mut manifest,
            &mut profiles,
        )
        .await?;
        return Ok(StylePackImportOutcome {
            name: manifest.name,
            slug: manifest.slug,
            duplicate: false,
            updated: true,
        });
    }

    let slug = super::lr_preset::unique_slug(&styles_root, &root);
    let target = styles_root.join(&slug);
    style_pack_family::rebase_installed_model_paths(&mut profiles, &manifest.slug, &slug);

    std::fs::rename(&staging_target, &target).map_err(|e| {
        format!(
            "install style pack {} to {}: {e}",
            archive_path.display(),
            target.display()
        )
    })?;
    cleanup.track(target.clone());
    manifest.path = target;

    std::fs::remove_dir(&staging_root)
        .map_err(|e| format!("remove staging {}: {e}", staging_root.display()))?;

    let library_snapshot = install_imported_profiles(&state, &profiles)?;

    let stored_id = match store.upsert_style_by_content_hash(&manifest).await {
        Ok(stored_id) => stored_id,
        Err(error) => {
            if let Some(snapshot) = library_snapshot {
                restore_style_library(&state, snapshot).map_err(|rollback| {
                    format!("store imported style pack: {error}; library rollback: {rollback}")
                })?;
            }
            return Err(error.to_string());
        }
    };
    cleanup.disarm();
    Ok(StylePackImportOutcome {
        name: manifest.name,
        slug: manifest.slug,
        duplicate: stored_id != manifest.id,
        updated: false,
    })
}

fn install_imported_profiles(
    state: &AppState,
    profiles: &[StyleProfile],
) -> Result<Option<redlnx_common::StyleLibrary>, String> {
    if profiles.is_empty() {
        return Ok(None);
    }
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let existing: Vec<Option<&StyleProfile>> = profiles
        .iter()
        .map(|profile| library.get_profile(profile.id))
        .collect();
    if existing.iter().zip(profiles).all(|(local, imported)| {
        local.is_some_and(|local| profiles_are_import_equivalent(local, imported))
    }) {
        return Ok(None);
    }
    if existing.iter().any(Option::is_some) {
        return Err("style pack profile ids collide with different local profiles".to_string());
    }

    let snapshot = library.clone();
    for profile in profiles {
        library.add_profile(profile.clone());
    }
    if let Err(error) = library.save(&state.style_library_path) {
        *library = snapshot;
        return Err(format!("save imported style profiles: {error}"));
    }
    Ok(Some(snapshot))
}

fn profiles_are_import_equivalent(local: &StyleProfile, imported: &StyleProfile) -> bool {
    let projected = style_pack_family::portable_profile(local, imported.model_path.clone());
    if projected != *imported {
        return false;
    }
    match (
        resolve_profile_model(&local.model_path),
        resolve_profile_model(&imported.model_path),
    ) {
        (None, None) => true,
        (Some(local), Some(imported)) => match (
            redlnx_core::content_identity::fingerprint_file_tagged(&local),
            redlnx_core::content_identity::fingerprint_file_tagged(&imported),
        ) {
            (Ok(local), Ok(imported)) => local == imported,
            _ => false,
        },
        _ => false,
    }
}

fn restore_style_library(
    state: &AppState,
    snapshot: redlnx_common::StyleLibrary,
) -> Result<(), String> {
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    *library = snapshot;
    library
        .save(&state.style_library_path)
        .map_err(|error| format!("restore style library: {error}"))
}

#[tauri::command(async)]
pub fn export_style_as_pack(
    source: StylePackSource,
    dest_dir: String,
    state: State<'_, AppState>,
) -> Result<PathBuf, String> {
    let StylePackSource::StyleId(style_id) = source;
    let mut build = {
        let library = state.style_library.lock().map_err(|e| e.to_string())?;
        let profiles: Vec<StyleProfile> = library
            .profile_family(style_id)
            .into_iter()
            .cloned()
            .collect();
        if profiles.is_empty() {
            return Err(format!("Style '{style_id}' not found"));
        }
        build_from_style_profiles(&profiles)?
    };
    build.cover = build.cover.map(|cover| {
        redlnx_app::app_paths::resolve_style_cover_path(&cover, &state.style_library_path)
    });
    export_style_pack_build(&build, &PathBuf::from(dest_dir))
}

fn build_from_style_profiles(profiles: &[StyleProfile]) -> Result<PackBuild, String> {
    let default = profiles
        .iter()
        .find(|profile| profile.is_pack_default)
        .or_else(|| (profiles.len() == 1).then_some(&profiles[0]))
        .ok_or_else(|| "style family has no default profile".to_string())?;
    let name = default
        .pack_name
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.name.clone());
    let slug = redlnx_engine::profiling::slugify_filename(&name);
    let mut models = Vec::new();
    let mut portable_profiles = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let file = format!("models/{}.onnx", profile.id);
        let installed = PathBuf::from(format!("styles/{slug}/{file}"));
        let installed = if let Some(source) = resolve_profile_model(&profile.model_path) {
            models.push(PackModelRef {
                profile_id: profile.id,
                source,
                file,
            });
            installed
        } else {
            PathBuf::from(format!(
                "styles/{slug}/models/unavailable-{}.onnx",
                profile.id
            ))
        };
        portable_profiles.push(style_pack_family::portable_profile(profile, installed));
    }
    style_pack_family::validate_profiles(&portable_profiles, default.id)?;
    Ok(PackBuild {
        id: default.id,
        name,
        slug,
        kind: "authored",
        provenance: json!({"kind": "authored"}),
        parametric: None,
        profiles: portable_profiles,
        models,
        looks: Vec::new(),
        cover: default.preview_image.clone(),
    })
}

/// Build and export the archive of a look-only JPG pack from an extraction
/// directory (`alter_ego.json` and its `.cube` assets). The manifest `kind`
/// stays `extracted`, from the scanner's closed vocabulary; the pack's nature
/// is in `provenance`, where the Styles badge reads it.
pub(crate) fn export_look_only_jpg_pack(
    alter_ego: &Path,
    name: String,
    slug: String,
    provenance: Value,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    let mut build = build_from_alter_ego_path(alter_ego)?;
    build.name = name;
    build.slug = slug;
    build.provenance = provenance;
    export_style_pack_build(&build, dest_dir)
}

fn build_from_alter_ego_path(path: &Path) -> Result<PackBuild, String> {
    let doc = AlterEgo::load(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut looks = Vec::new();
    for entry in &doc.looks {
        let stem = entry
            .layer
            .lut_ref
            .rsplit('/')
            .next()
            .unwrap_or(&entry.layer.lut_ref);
        let slug = redlnx_engine::profiling::slugify_filename(stem);
        looks.push(PackLookRef {
            key: entry.key(),
            source_cube: base_dir.join(format!("{stem}.cube")),
            file: format!("look/{slug}.cube"),
            weight: entry.layer.weight,
        });
    }
    let parametric = doc
        .has_parametric()
        .then(|| json!({"adaptive_model": &doc.parametric}));
    let cover = [
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
        "cover.webp",
        "cover.avif",
    ]
    .iter()
    .map(|file| base_dir.join(file))
    .find(|path| path.exists());
    Ok(PackBuild {
        id: Uuid::now_v7(),
        name: "Alter Ego".into(),
        slug: "alter-ego".into(),
        kind: "extracted",
        provenance: json!({"kind": "extracted-from-catalog", "source_file": path.to_string_lossy()}),
        parametric,
        profiles: Vec::new(),
        models: Vec::new(),
        looks,
        cover,
    })
}

fn resolve_profile_model(path: &Path) -> Option<PathBuf> {
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }

    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        roots.push(parent.to_path_buf());
        roots.push(parent.join("resources"));
        roots.push(parent.join("resources").join("models"));
    }
    if let Some(app_data) = std::env::var_os("REDLNX_APP_DATA_DIR").map(PathBuf::from) {
        roots.push(app_data.clone());
        roots.push(app_data.join("models"));
    }
    roots.push(redlnx_app::app_paths::default_app_data_dir());
    roots
        .into_iter()
        .map(|root| root.join(path))
        .find(|candidate| candidate.is_file())
}

pub fn export_named_alter_ego_pack(
    source: &Path,
    dest_dir: &Path,
    name: String,
    slug: String,
) -> Result<PathBuf, String> {
    let build = build_named_alter_ego_pack(source, name, slug)?;
    export_validated_style_pack_build(&build, dest_dir)
}

fn build_named_alter_ego_pack(
    source: &Path,
    name: String,
    slug: String,
) -> Result<PackBuild, String> {
    let mut build = build_from_alter_ego_path(source)?;
    build.name = name;
    build.slug = slug;
    Ok(build)
}

fn export_validated_style_pack_build(
    build: &PackBuild,
    dest_dir: &Path,
) -> Result<PathBuf, String> {
    let (archive, staging) = stage_style_pack_build(build, dest_dir)?;
    let scan_root = dest_dir.to_path_buf();
    let scanned = redlnx_catalog::scan_styles_dirs(std::slice::from_ref(&scan_root));
    let verdict = scanned
        .iter()
        .find(|manifest| manifest.path == staging)
        .map(|manifest| {
            format!(
                "catalog scanner accepted '{}' ({}, hash {})",
                manifest.name,
                manifest.slug,
                manifest.content_hash.as_deref().unwrap_or("missing")
            )
        })
        .ok_or_else(|| {
            format!(
                "catalog scanner rejected exported pack {}",
                archive.display()
            )
        });
    let _ = std::fs::remove_dir_all(&staging);
    eprintln!("{}", verdict?);
    Ok(archive)
}

/// One export leaves one artifact, `<slug>.redlnxstyle`: the staging
/// directory the zip is built from is removed by the same call (the importer
/// reads only the archive).
fn export_style_pack_build(build: &PackBuild, dest_dir: &Path) -> Result<PathBuf, String> {
    let (archive, staging) = stage_style_pack_build(build, dest_dir)?;
    let _ = std::fs::remove_dir_all(&staging);
    Ok(archive)
}

/// Write the exploded pack and its archive; returns both, staging still on disk
/// for whoever needs to read it back (the scanner validation does).
fn stage_style_pack_build(
    build: &PackBuild,
    dest_dir: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    std::fs::create_dir_all(dest_dir).map_err(|e| format!("create {}: {e}", dest_dir.display()))?;
    let pack_dir = dest_dir.join(&build.slug);
    if pack_dir.exists() {
        return Err(format!(
            "style pack directory already exists: {}",
            pack_dir.display()
        ));
    }
    std::fs::create_dir_all(&pack_dir)
        .map_err(|e| format!("create {}: {e}", pack_dir.display()))?;
    let mut cleanup = StagingCleanup::new(pack_dir.clone());

    let mut layers = serde_json::Map::new();
    if let Some(parametric) = &build.parametric {
        let path = pack_dir.join("parametric.json");
        write_json(&path, parametric)?;
        layers.insert("parametric".into(), json!("parametric.json"));
    }
    if !build.profiles.is_empty() {
        let profiles_dir = pack_dir.join("profiles");
        std::fs::create_dir_all(&profiles_dir)
            .map_err(|e| format!("create {}: {e}", profiles_dir.display()))?;
        let mut profiles: Vec<&StyleProfile> = build.profiles.iter().collect();
        profiles.sort_by(|left, right| {
            right
                .is_pack_default
                .cmp(&left.is_pack_default)
                .then_with(|| left.id.cmp(&right.id))
        });
        let mut profile_layers = Vec::with_capacity(profiles.len());
        for profile in profiles {
            let file = format!("profiles/{}.json", profile.id);
            write_json(
                &pack_dir.join(&file),
                &serde_json::to_value(profile).map_err(|e| e.to_string())?,
            )?;
            profile_layers.push(json!({
                "id": profile.id,
                "file": file,
                "is_pack_default": profile.is_pack_default,
            }));
        }
        layers.insert("profiles".into(), Value::Array(profile_layers));
    }
    if !build.models.is_empty() {
        let model_dir = pack_dir.join("models");
        std::fs::create_dir_all(&model_dir)
            .map_err(|e| format!("create {}: {e}", model_dir.display()))?;
        let mut model_layers = Vec::with_capacity(build.models.len());
        for model in &build.models {
            let model_size = std::fs::metadata(&model.source)
                .map_err(|e| format!("inspect {}: {e}", model.source.display()))?
                .len();
            if model_size > MAX_STYLE_PACK_ENTRY_BYTES {
                return Err(format!(
                    "style model {} exceeds the per-file pack limit",
                    model.source.display()
                ));
            }
            let bytes = std::fs::read(&model.source)
                .map_err(|e| format!("read {}: {e}", model.source.display()))?;
            if bytes.len() as u64 > MAX_STYLE_PACK_ENTRY_BYTES {
                return Err(format!(
                    "style model {} changed while it was being packed",
                    model.source.display()
                ));
            }
            let target = pack_dir.join(&model.file);
            redlnx_common::canonical_io::atomic_write_canonical(&target, &bytes)
                .map_err(|e| format!("write {}: {e}", target.display()))?;
            model_layers.push(json!({
                "profile_id": model.profile_id,
                "file": model.file,
            }));
        }
        layers.insert("models".into(), Value::Array(model_layers));
    }
    if !build.looks.is_empty() {
        let look_dir = pack_dir.join("look");
        std::fs::create_dir_all(&look_dir)
            .map_err(|e| format!("create {}: {e}", look_dir.display()))?;
        let mut look_layers = Vec::new();
        for look in &build.looks {
            let source = File::open(&look.source_cube)
                .map_err(|e| format!("open {}: {e}", look.source_cube.display()))?;
            let lut = read_cube(BufReader::new(source))
                .map_err(|e| format!("read {}: {e}", look.source_cube.display()))?;
            let target = pack_dir.join(&look.file);
            redlnx_engine::style_extract::lut::write_lut_file(&lut, &target)?;
            look_layers.push(json!({
                "key": look.key,
                "file": look.file,
                "weight": look.weight,
            }));
        }
        layers.insert("looks".into(), Value::Array(look_layers));
    }
    if let Some(cover) = &build.cover
        && cover.exists()
        && cover.is_file()
    {
        copy_cover(cover, &pack_dir.join("cover.jpg"))?;
    }

    let layers = Value::Object(layers);
    let content_hash = redlnx_catalog::hash_style_layers(&pack_dir, &layers)?;
    let manifest = json!({
        "format_version": 1,
        "id": build.id,
        "name": build.name,
        "slug": build.slug,
        "kind": build.kind,
        "provenance": build.provenance,
        "license": "proprietary-user",
        "version": 1,
        "content_hash": content_hash,
        "layers": layers,
        "compat": {"min_app_version": env!("CARGO_PKG_VERSION")},
    });
    write_json(&pack_dir.join("style.json"), &manifest)?;

    let archive = dest_dir.join(format!("{}.redlnxstyle", build.slug));
    write_zip(&pack_dir, &archive)?;
    cleanup.disarm();
    Ok((archive, pack_dir))
}

// Pack artifacts are user-authored canonicals (`.redlnxstyle` family): built in
// memory (packs are small) and written via `atomic_write_canonical`.
fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    redlnx_common::canonical_io::atomic_write_json(path, value)
        .map_err(|e| format!("write {}: {e}", path.display()))
}

fn copy_cover(source: &Path, target: &Path) -> Result<(), String> {
    let img = image::open(source).map_err(|e| format!("decode cover {}: {e}", source.display()))?;
    let img = img.thumbnail(1024, 1024);
    let mut encoded = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 85);
    encoder
        .encode_image(&img)
        .map_err(|e| format!("encode cover {}: {e}", target.display()))?;
    redlnx_common::canonical_io::atomic_write_canonical(target, &encoded)
        .map_err(|e| format!("write cover {}: {e}", target.display()))
}

fn write_zip(pack_dir: &Path, archive: &Path) -> Result<(), String> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let root = pack_dir.parent().unwrap_or_else(|| Path::new("."));
    let mut files = Vec::new();
    collect_files(pack_dir, &mut files)?;
    files.sort();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .map_err(|e| format!("zip path {}: {e}", path.display()))?;
        let name = rel.to_string_lossy().replace('\\', "/");
        zip.start_file(name, options)
            .map_err(|e| format!("zip start {}: {e}", path.display()))?;
        let mut src = File::open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mut buf = Vec::new();
        src.read_to_end(&mut buf)
            .map_err(|e| format!("read {}: {e}", path.display()))?;
        zip.write_all(&buf)
            .map_err(|e| format!("zip write {}: {e}", path.display()))?;
    }
    let cursor = zip
        .finish()
        .map_err(|e| format!("finish {}: {e}", archive.display()))?;
    redlnx_common::canonical_io::atomic_write_canonical(archive, &cursor.into_inner())
        .map_err(|e| format!("write {}: {e}", archive.display()))?;
    Ok(())
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let read = std::fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in read {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(())
}
