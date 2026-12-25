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

use std::path::{Path, PathBuf};

use chrono::Utc;
use redlnx_catalog::{Store, StyleManifest};
use redlnx_common::DevelopSettings;
use redlnx_engine::settings_paste::{FILM_CONTROL, merge_settings, paste_controls};
use redlnx_xmp::xmp_parser::LrPreset;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// The group of a preset that names none.
const UNGROUPED: &str = "User Presets";

/// Import outcome for the UI door: the manifest plus whether the index already
/// held this content hash (upsert returned an existing id — a duplicate).
#[derive(Serialize)]
pub struct LrPresetImportOutcome {
    pub manifest: StyleManifest,
    pub duplicate: bool,
}

/// One preset of a folder import: imported, already present or refused, with
/// what RedLnx approximates or why it refused.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LrPresetRow {
    pub file: String,
    pub name: Option<String>,
    pub status: &'static str,
    pub approximations: Vec<Value>,
    pub reason: Option<String>,
}

#[tauri::command]
pub async fn import_lr_preset(path: String) -> Result<LrPresetImportOutcome, String> {
    let source = PathBuf::from(path);
    let preset = read_preset(&source)?;
    let group = preset.group.clone();
    store(write_lr_preset_style(
        &preset,
        &source,
        group,
        &styles_root(),
    )?)
    .await
}

/// Every `crs:` preset under `path`, kept in the group its file names or, when
/// it names none, in the folder it sits in (User Presets at the top).
/// The user's files are only read.
#[tauri::command]
pub async fn import_lr_preset_folder(path: String) -> Result<Vec<LrPresetRow>, String> {
    let root = PathBuf::from(path);
    let mut files = Vec::new();
    collect_presets(&root, &mut files)?;
    files.sort();
    let mut rows = Vec::with_capacity(files.len());
    for file in files {
        let folder = file
            .parent()
            .filter(|parent| *parent != root)
            .and_then(|parent| parent.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let written = read_preset(&file).and_then(|preset| {
            // A preset that names no group belongs to User Presets.
            let group = preset
                .group
                .clone()
                .or(folder)
                .or_else(|| Some(UNGROUPED.to_string()));
            write_lr_preset_style(&preset, &file, group, &styles_root())
        });
        let file_name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        rows.push(match written {
            Ok(manifest) => {
                let approximations = manifest.provenance["approximations"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let stored = store(manifest).await?;
                LrPresetRow {
                    file: file_name,
                    name: Some(stored.manifest.name),
                    status: if stored.duplicate {
                        "duplicate"
                    } else {
                        "imported"
                    },
                    approximations,
                    reason: None,
                }
            }
            Err(reason) => LrPresetRow {
                file: file_name,
                name: None,
                status: "rejected",
                approximations: Vec::new(),
                reason: Some(reason),
            },
        });
    }
    Ok(rows)
}

/// Save the paste controls `selection` names of `adjustments`, the develop of
/// the open photo, as a preset beside the imported ones. The film look goes with
/// [`FILM_CONTROL`], and what belongs to the photo never does
/// (`PasteControl::photo_own`); without a group it joins the presets that name
/// none.
#[tauri::command]
pub async fn save_develop_preset(
    name: String,
    group: Option<String>,
    adjustments: DevelopSettings,
    selection: Vec<String>,
) -> Result<LrPresetImportOutcome, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a preset needs a name".into());
    }
    let group = group
        .map(|group| group.trim().to_string())
        .filter(|group| !group.is_empty())
        .unwrap_or_else(|| UNGROUPED.to_string());
    let controls: Vec<String> = paste_controls()
        .into_iter()
        .filter(|control| !control.photo_own && selection.contains(&control.key))
        .map(|control| control.key)
        .collect();
    if controls.is_empty() {
        return Err("a preset needs at least one setting".into());
    }
    let mut preset = merge_settings(&DevelopSettings::default(), &adjustments, &controls)?;
    if controls.iter().any(|key| key == FILM_CONTROL) {
        preset.look_pack = adjustments.look_pack;
        preset.look_pack_amount = adjustments.look_pack_amount;
    }
    let provenance = json!({
        "kind": "saved-preset",
        "saved_at": Utc::now(),
        "group": group,
        "controls": controls,
    });
    store(write_preset_style(
        name,
        "authored",
        // The controls count in the content hash: the same values under another
        // selection are another preset.
        &json!({"fixed_adjustments": preset, "controls": controls}),
        &provenance,
        &styles_root(),
    )?)
    .await
}

fn styles_root() -> PathBuf {
    redlnx_app::catalog_dir::styles_dir()
}

fn read_preset(source: &Path) -> Result<LrPreset, String> {
    let is_lrtemplate = source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrtemplate"));
    if is_lrtemplate {
        return redlnx_interop::parse_lrtemplate_file(source);
    }
    let content = std::fs::read_to_string(source)
        .map_err(|error| format!("read {}: {error}", source.display()))?;
    // A profile file is a look to render under, not a set of develop settings.
    if content.contains("crs:PresetType=\"Look\"") || content.contains("<crs:PresetType>Look<") {
        return Err("profile, not a develop preset".into());
    }
    redlnx_xmp::parse_lr_preset_file(source).map_err(|error| error.to_string())
}

fn collect_presets(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|error| format!("read {}: {error}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_presets(&path, out)?;
        } else if path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("xmp") || ext.eq_ignore_ascii_case("lrtemplate")
        }) {
            out.push(path);
        }
    }
    Ok(())
}

async fn store(manifest: StyleManifest) -> Result<LrPresetImportOutcome, String> {
    let pool = super::library::library_pool().await?;
    let stored_id = Store::new(pool)
        .upsert_style_by_content_hash(&manifest)
        .await
        .map_err(|error| error.to_string())?;
    let duplicate = stored_id != manifest.id;
    if duplicate {
        // The index already holds this content: drop the copy just written.
        let _ = std::fs::remove_dir_all(&manifest.path);
    }
    Ok(LrPresetImportOutcome {
        duplicate,
        manifest,
    })
}

/// What of the preset RedLnx renders differently or not at all, as
/// `{kind, detail}` rows the import report and the style detail show.
fn approximations(preset: &LrPreset, controls: &[String]) -> Vec<Value> {
    let mut rows: Vec<Value> = preset
        .skipped
        .iter()
        .filter_map(|entry| entry.strip_prefix("camera_profile:"))
        .map(|name| json!({"kind": "profile", "detail": name}))
        .collect();
    let masks_dropped = preset
        .skipped
        .iter()
        .any(|entry| entry.starts_with("adaptive_masks/"));
    // A lever is missing only where the preset moves it: one at zero is a
    // no-op.
    for field in &preset.fields {
        let mapped =
            !redlnx_engine::settings_paste::controls_for_crs_fields(std::slice::from_ref(field))
                .is_empty();
        if !mapped && !is_mask_field(field) && !preset.neutral.contains(field) {
            rows.push(json!({"kind": "noControl", "detail": field}));
        }
    }
    if masks_dropped {
        rows.push(json!({"kind": "masksDropped"}));
    } else if controls.iter().any(|key| key == "masks") {
        rows.push(json!({"kind": "masksRecomputed"}));
    }
    rows
}

fn is_mask_field(field: &str) -> bool {
    field.starts_with("Local")
        || field.starts_with("Mask")
        || field.ends_with("BasedCorrections")
        || matches!(field, "What" | "CorrectionMasks")
}

fn write_lr_preset_style(
    preset: &LrPreset,
    source_file: &Path,
    group: Option<String>,
    styles_root: &Path,
) -> Result<StyleManifest, String> {
    let mut controls = redlnx_engine::settings_paste::controls_for_crs_fields(&preset.fields);
    if preset.adjustments.masks.is_empty() {
        controls.retain(|key| key != "masks");
    }
    // A profile RedLnx cannot render stays out: the photo keeps its own, as
    // the approximation says, rather than falling back to another one.
    if preset
        .skipped
        .iter()
        .any(|entry| entry.starts_with("camera_profile:"))
    {
        controls.retain(|key| key != "calibration/camera_profile");
    }
    if controls.is_empty() {
        return Err(if preset.fields.is_empty() {
            "no develop settings".into()
        } else {
            format!("no RedLnx control for {}", preset.fields.join(", "))
        });
    }
    let provenance = json!({
        "kind": "imported-lr-preset",
        "source_file": source_file.to_string_lossy(),
        "imported_at": Utc::now(),
        "group": group,
        "skipped": preset.skipped,
        "controls": controls,
        // Which settings the preset carries, so applying it moves those and
        // no other slider of their controls.
        "fields": preset.fields,
        "approximations": approximations(preset, &controls),
    });
    write_preset_style(
        &preset.name,
        "lr_preset",
        &json!({"fixed_adjustments": preset.adjustments}),
        &provenance,
        styles_root,
    )
}

/// A style folder of fixed settings, as the styles scan reads it.
fn write_preset_style(
    name: &str,
    kind: &str,
    parametric: &Value,
    provenance: &Value,
    styles_root: &Path,
) -> Result<StyleManifest, String> {
    std::fs::create_dir_all(styles_root)
        .map_err(|error| format!("create {}: {error}", styles_root.display()))?;
    let slug = unique_slug(styles_root, name);
    let style_dir = styles_root.join(&slug);
    std::fs::create_dir_all(&style_dir)
        .map_err(|error| format!("create {}: {error}", style_dir.display()))?;

    write_json(&style_dir.join("parametric.json"), parametric)?;
    let layers = json!({"parametric": "parametric.json"});
    let content_hash = redlnx_catalog::hash_style_layers(&style_dir, &layers)?;
    let id = Uuid::now_v7();
    let manifest_json = json!({
        "format_version": 1,
        "id": id,
        "name": name,
        "slug": slug,
        "kind": kind,
        "provenance": provenance,
        "license": "proprietary-user",
        "version": 1,
        "content_hash": content_hash,
        "layers": layers,
        "compat": {"min_app_version": env!("CARGO_PKG_VERSION")},
    });
    write_json(&style_dir.join("style.json"), &manifest_json)?;

    let scanned = redlnx_catalog::scan_styles_dirs(&[styles_root.to_path_buf()]);
    scanned
        .into_iter()
        .find(|manifest| manifest.id == id)
        .ok_or_else(|| format!("imported style did not rescan: {}", style_dir.display()))
}

pub(crate) fn unique_slug(styles_root: &Path, name: &str) -> String {
    let base = redlnx_engine::profiling::slugify_filename(name);
    let base = if base.is_empty() {
        "lr-preset".to_string()
    } else {
        base
    };
    if !styles_root.join(&base).exists() {
        return base;
    }
    for suffix in 2.. {
        let candidate = format!("{base}-{suffix}");
        if !styles_root.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    redlnx_common::canonical_io::atomic_write_json(path, value)
        .map_err(|error| format!("write {}: {error}", path.display()))
}
