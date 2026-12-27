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

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use redlnx_catalog::StyleManifest;
use redlnx_common::{
    CameraProfile, ColorNoiseReduction, DevelopSettings, NoiseReduction, SharpeningSettings,
    StyleAdjustmentPreview,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::types::{ShootingSignatureSummary, StyleFacts, StyleInfo, TrainingInfo};

pub fn scan(style_library_path: &Path) -> Vec<StyleManifest> {
    redlnx_catalog::scan_styles_dirs(&[styles_root(style_library_path)])
}

pub fn merge(mut profiles: Vec<StyleInfo>, manifests: Vec<StyleManifest>) -> Vec<StyleInfo> {
    let mut ids: HashSet<String> = profiles.iter().map(|style| style.id.clone()).collect();
    let mut hashes = HashSet::new();

    for manifest in manifests {
        let id = manifest.id.to_string();
        let hash = manifest
            .content_hash
            .as_deref()
            .filter(|hash| !hash.is_empty());
        if ids.contains(&id) || hash.is_some_and(|hash| hashes.contains(hash)) {
            continue;
        }
        ids.insert(id);
        if let Some(hash) = hash {
            hashes.insert(hash.to_string());
        }
        profiles.push(style_info(&manifest));
    }

    profiles.sort_by(|a, b| {
        b.is_builtin
            .cmp(&a.is_builtin)
            .then_with(|| a.name.cmp(&b.name))
    });
    profiles
}

pub fn detail(style_library_path: &Path, id: Uuid) -> Result<Value, String> {
    let manifest = find(style_library_path, id).ok_or_else(|| format!("Style '{id}' not found"))?;
    fixed_adjustments(&manifest)?;
    let mut value =
        serde_json::to_value(&manifest).map_err(|error| format!("Serialization error: {error}"))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| "Imported style detail is not an object".to_string())?;
    object.insert("is_imported".to_string(), Value::Bool(true));
    object.insert(
        "look_count".to_string(),
        Value::from(look_count(&manifest) as u64),
    );
    object.insert(
        "dominant_look".to_string(),
        dominant_look(&manifest)
            .map(|look| json!({"key": look.key, "file": look.file, "weight": look.weight}))
            .unwrap_or(Value::Null),
    );
    Ok(value)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedStyleActivation {
    pub key: Option<String>,
    pub label: String,
    pub adjustments: Option<DevelopSettings>,
}

#[tauri::command(async)]
pub fn activate_imported_style_look(
    style_id: String,
    intensity: Option<f32>,
    current_adjustments: Option<DevelopSettings>,
    state: tauri::State<'_, crate::state::AppState>,
) -> Result<ImportedStyleActivation, String> {
    let id = Uuid::parse_str(&style_id).map_err(|error| format!("Invalid style ID: {error}"))?;
    let manifest = find(&state.style_library_path, id)
        .ok_or_else(|| format!("Imported style '{style_id}' not found"))?;
    let mut slot = state
        .active_pack_look
        .lock()
        .map_err(|_| "active-look-pack lock poisoned")?;
    if dominant_look(&manifest).is_some() {
        let active = active_look_from_manifest(&manifest, intensity)?;
        let key = active.key.clone();
        *slot = Some(active);
        return Ok(ImportedStyleActivation {
            key: Some(key),
            label: manifest.name,
            adjustments: None,
        });
    }
    if let Some(adjustments) = fixed_adjustments(&manifest)? {
        *slot = None;
        return Ok(ImportedStyleActivation {
            key: None,
            label: manifest.name.clone(),
            adjustments: Some(preset_onto(
                &manifest,
                adjustments,
                current_adjustments,
                intensity,
            )?),
        });
    }
    Err(format!(
        "Imported style '{}' has neither a LUT look nor fixed adjustments",
        manifest.name
    ))
}

/// The fixed settings of the imported style `id` with its manifest, for a plan to
/// put on each photo ([`preset_onto`]); `None` when no imported style has that
/// id. A colour table lives in the Develop's session and not in a develop: a
/// style made of one is refused, as is one without settings.
pub fn fixed_preset(
    style_library_path: &Path,
    id: Uuid,
) -> Result<Option<(StyleManifest, DevelopSettings)>, String> {
    let Some(manifest) = find(style_library_path, id) else {
        return Ok(None);
    };
    match fixed_adjustments(&manifest)? {
        Some(adjustments) if dominant_look(&manifest).is_none() => {
            Ok(Some((manifest, adjustments)))
        }
        _ => Err(format!(
            "Imported style '{}' carries no develop settings to write: apply it from the styles in Develop",
            manifest.name
        )),
    }
}

/// An imported `crs:` preset changes the settings it carries and leaves the rest of
/// the photo's develop as it was; styles without that record replace it whole but
/// for the inversion of a film negative. A preset imported before its fields were
/// recorded reads them again from its `.xmp` source; one whose fields cannot be
/// read falls back to its controls, and one with neither is refused rather than
/// replacing the develop. The film look becomes the preset's, off for one without
/// unless it was saved leaving the film out, and the capture's own facts stay,
/// whichever way the preset lands. `intensity` (`0..=100`) is how much of the
/// way from the photo's develop it goes, a film's amount included.
pub fn preset_onto(
    manifest: &StyleManifest,
    preset: DevelopSettings,
    current: Option<DevelopSettings>,
    intensity: Option<f32>,
) -> Result<DevelopSettings, String> {
    use redlnx_engine::settings_paste::{
        FILM_CONTROL, controls_for_crs_fields, merge_paths, merge_settings, preset_paths,
    };
    let Some(current) = current else {
        return Ok(preset);
    };
    let recorded = |key: &str| -> Option<Vec<String>> {
        serde_json::from_value(manifest.provenance.get(key)?.clone()).ok()
    };
    let is_lr_preset = manifest.kind == "lr_preset";
    let fields = recorded("fields").or_else(|| {
        let source = manifest.provenance.get("source_file")?.as_str()?;
        let source = Path::new(source);
        let is_xmp = source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("xmp"));
        (is_lr_preset && is_xmp)
            .then(|| redlnx_xmp::parse_lr_preset_file(source).ok())
            .flatten()
            .map(|source| source.fields)
    });
    let film = preset.look_pack.clone();
    let film_amount = preset.look_pack_amount;
    let leaves_film = manifest.provenance.get("kind").and_then(Value::as_str)
        == Some("saved-preset")
        && recorded("controls").is_some_and(|keys| !keys.iter().any(|key| key == FILM_CONTROL));
    let strength = strength_of(intensity);
    let merged = match (fields, recorded("controls")) {
        (Some(fields), controls) => {
            // Without its record, the controls the import keeps: masks only when
            // the preset carries some, a camera profile only when it renders.
            let controls = controls.unwrap_or_else(|| {
                let mut controls = controls_for_crs_fields(&fields);
                controls.retain(|key| {
                    (key != "masks" || !preset.masks.is_empty())
                        && (key != "calibration/camera_profile"
                            || !matches!(preset.camera_profile, CameraProfile::Custom(_)))
                });
                controls
            });
            merge_paths(&current, &preset, &preset_paths(&fields, &controls)?)
        }
        (None, Some(controls)) => merge_settings(&current, &preset, &controls),
        (None, None) if is_lr_preset => Err(format!(
            "Imported preset '{}' does not record which settings it carries: import it again",
            manifest.name
        )),
        (None, None) => Ok(DevelopSettings {
            film_negative: current.film_negative,
            ..preset
        }),
    }?;
    let mut merged = redlnx_engine::pipeline::preset_at_strength(&current, merged, strength)?;
    // A preset's levers are a paste's on the develop's record.
    redlnx_engine::develop_record::stamp_moved(&current, &mut merged, redlnx_common::Writer::Paste);
    if strength > 0.0 && !leaves_film {
        merged.look_pack_amount = (film.is_some() && (film_amount.is_some() || strength < 1.0))
            .then(|| film_amount.unwrap_or(1.0) * strength);
        merged.look_pack = film;
    }
    merged.iso = merged.iso.or(current.iso);
    merged.focal_length = merged.focal_length.or(current.focal_length);
    merged.aperture = merged.aperture.or(current.aperture);
    merged.exposure_time = merged.exposure_time.or(current.exposure_time);
    merged.flash_used = merged.flash_used.or(current.flash_used);
    Ok(merged)
}

/// The Develop's intensity slider (`0..=100`, all of it when absent) as a share.
fn strength_of(intensity: Option<f32>) -> f32 {
    intensity.unwrap_or(100.0).clamp(0.0, 100.0) / 100.0
}

fn styles_root(style_library_path: &Path) -> PathBuf {
    style_library_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("styles")
}

pub fn find(style_library_path: &Path, id: Uuid) -> Option<StyleManifest> {
    scan(style_library_path)
        .into_iter()
        .find(|manifest| manifest.id == id)
}

/// Write another name in the style's own file, whose other fields stay as read.
pub fn rename(manifest: &mut StyleManifest, name: String) -> Result<(), String> {
    let path = manifest.path.join("style.json");
    let bytes =
        std::fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut file: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse {}: {error}", path.display()))?;
    file["name"] = Value::from(name.as_str());
    redlnx_common::canonical_io::atomic_write_json(&path, &file)
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    manifest.name = name;
    Ok(())
}

pub fn style_info(manifest: &StyleManifest) -> StyleInfo {
    let look_count = look_count(manifest);
    let adjustment_preview = match fixed_adjustment_preview(manifest) {
        Ok(preview) => preview,
        Err(error) => {
            tracing::warn!(
                style_id = %manifest.id,
                path = %manifest.path.display(),
                %error,
                "failed to load imported style adjustments"
            );
            None
        }
    };
    let provenance_label = provenance_label(manifest);
    let tags = provenance_tags(manifest);
    StyleInfo {
        id: manifest.id.to_string(),
        name: manifest.name.clone(),
        icon: "general".to_string(),
        genre: provenance_label
            .clone()
            .unwrap_or_else(|| "Imported".to_string()),
        is_builtin: false,
        is_imported: true,
        can_apply_in_develop: look_count > 0 || adjustment_preview.is_some(),
        provenance_label,
        confidence: 0.0,
        description: None,
        model_path: String::new(),
        model_exists: false,
        pack_id: Some(manifest_preset_group(manifest).map_or_else(
            || manifest.id.to_string(),
            |group| format!("lightroom:{group}"),
        )),
        pack_name: Some(manifest_preset_group(manifest).unwrap_or_else(|| manifest.name.clone())),
        is_pack_default: manifest_preset_group(manifest).is_none(),
        facts: StyleFacts::default(),
        training_info: TrainingInfo { photo_count: 0 },
        adjustment_preview,
        mask_behavior: None,
        mask_reliance_score: None,
        collection_variant_count: look_count,
        pack_substyle_count: 0,
        pack_has_signature: true,
        tags,
        shooting_summary: None::<ShootingSignatureSummary>,
        dominant_camera_profile: None,
        dominant_film_simulation: None,
        created_at: manifest_created_at(manifest),
        preview_image_path: cover_path(manifest),
        photographer_edit: None,
    }
}

/// The preset group (or folder) an imported or saved preset belongs to: presets
/// of one group sit together as one pack in the browser.
fn manifest_preset_group(manifest: &StyleManifest) -> Option<String> {
    matches!(
        manifest.provenance.get("kind").and_then(Value::as_str),
        Some("imported-lr-preset" | "saved-preset")
    )
    .then(|| manifest.provenance.get("group").and_then(Value::as_str))
    .flatten()
    .map(str::to_owned)
}

fn look_count(manifest: &StyleManifest) -> usize {
    manifest
        .layers
        .get("looks")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

fn fixed_adjustment_preview(
    manifest: &StyleManifest,
) -> Result<Option<StyleAdjustmentPreview>, String> {
    fixed_adjustments(manifest)
        .map(|adjustments| adjustments.map(|value| adjustment_preview(&value)))
}

fn fixed_adjustments(manifest: &StyleManifest) -> Result<Option<DevelopSettings>, String> {
    let Some(layer) = manifest.layers.get("parametric") else {
        return Ok(None);
    };
    let relative = layer
        .as_str()
        .ok_or_else(|| "imported style parametric layer path is not a string".to_string())?;
    let path = safe_layer_path(&manifest.path, relative)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("read imported style layer {}: {error}", path.display()))?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("parse imported style layer {}: {error}", path.display()))?;
    let fixed = value.get("fixed_adjustments").ok_or_else(|| {
        format!(
            "imported style layer {} has no fixed_adjustments",
            path.display()
        )
    })?;
    serde_json::from_value(fixed.clone())
        .map(Some)
        .map_err(|error| format!("decode imported style layer {}: {error}", path.display()))
}

/// Inverse of [`adjustment_preview`]: the sliders a style card carries, back in
/// the shape the render takes. The preview is all the UI holds for a substyle,
/// so a sample rendered from it is faithful to those sliders and default
/// everywhere else — curves, HSL and grain do not survive the projection.
pub fn adjustments_from_preview(preview: &StyleAdjustmentPreview) -> DevelopSettings {
    let base = DevelopSettings::default();
    DevelopSettings {
        exposure: preview.exposure,
        contrast: preview.contrast,
        highlights: preview.highlights,
        shadows: preview.shadows,
        whites: preview.whites,
        blacks: preview.blacks,
        texture: preview.texture,
        clarity: preview.clarity,
        dehaze: preview.dehaze,
        vibrance: preview.vibrance,
        saturation: preview.saturation,
        temperature: preview.temperature,
        tint: preview.tint,
        sharpening: SharpeningSettings {
            amount: preview.sharpness,
            ..base.sharpening
        },
        noise_reduction: NoiseReduction {
            luminance: preview.luminance_noise_reduction,
            ..base.noise_reduction
        },
        color_noise_reduction: ColorNoiseReduction {
            amount: preview.color_noise_reduction,
            ..base.color_noise_reduction
        },
        ..base
    }
}

pub fn adjustment_preview(adjustments: &DevelopSettings) -> StyleAdjustmentPreview {
    StyleAdjustmentPreview {
        exposure: adjustments.exposure,
        contrast: adjustments.contrast,
        highlights: adjustments.highlights,
        shadows: adjustments.shadows,
        whites: adjustments.whites,
        blacks: adjustments.blacks,
        texture: adjustments.texture,
        clarity: adjustments.clarity,
        dehaze: adjustments.dehaze,
        vibrance: adjustments.vibrance,
        saturation: adjustments.saturation,
        temperature: adjustments.temperature,
        tint: adjustments.tint,
        sharpness: adjustments.sharpening.amount,
        luminance_noise_reduction: adjustments.noise_reduction.luminance,
        color_noise_reduction: adjustments.color_noise_reduction.amount,
    }
}

fn provenance_label(manifest: &StyleManifest) -> Option<String> {
    let grade = manifest.provenance.get("grade").and_then(Value::as_str);
    let base = manifest.provenance.get("base").and_then(Value::as_str);
    match (grade, base) {
        (Some(grade), Some(base)) => Some(format!("{grade}, {base}")),
        (Some(grade), None) => Some(grade.to_string()),
        (None, Some(base)) => Some(base.to_string()),
        (None, None) => manifest
            .provenance
            .get("kind")
            .and_then(Value::as_str)
            .map(|kind| match kind {
                redlnx_common::STYLE_PACK_KIND_LOOK_ONLY_JPG => {
                    look_only_jpg_label(manifest).unwrap_or_else(|| "Look only".to_string())
                }
                other => other.replace('-', " "),
            }),
    }
}

/// The badge of a look-only JPG pack: its material and what the user declared
/// it to be.
fn look_only_jpg_label(manifest: &StyleManifest) -> Option<String> {
    let declared = manifest
        .provenance
        .get("declared_genre")
        .and_then(Value::as_str)
        .filter(|genre| !genre.is_empty());
    Some(match declared {
        Some(genre) => format!("Look only, JPG folder, {genre}"),
        None => "Look only, JPG folder".to_string(),
    })
}

fn provenance_tags(manifest: &StyleManifest) -> Vec<String> {
    ["grade", "base", "kind"]
        .into_iter()
        .filter_map(|key| manifest.provenance.get(key).and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

fn manifest_created_at(manifest: &StyleManifest) -> String {
    manifest
        .path
        .join("style.json")
        .metadata()
        .and_then(|metadata| metadata.modified())
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|date| date.to_rfc3339())
        .unwrap_or_default()
}

fn cover_path(manifest: &StyleManifest) -> Option<String> {
    [
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
        "cover.webp",
        "cover.avif",
    ]
    .into_iter()
    .map(|name| manifest.path.join(name))
    .find(|path| path.is_file())
    .map(|path| path.to_string_lossy().to_string())
}

#[derive(Clone)]
struct ImportedLook {
    key: String,
    file: String,
    weight: f32,
}

fn dominant_look(manifest: &StyleManifest) -> Option<ImportedLook> {
    manifest
        .layers
        .get("looks")?
        .as_array()?
        .iter()
        .filter_map(|value| {
            Some(ImportedLook {
                key: value.get("key")?.as_str()?.to_string(),
                file: value.get("file")?.as_str()?.to_string(),
                weight: value.get("weight").and_then(Value::as_f64).unwrap_or(1.0) as f32,
            })
        })
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
}

fn safe_layer_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("unsafe imported style layer path '{relative}'"));
    }
    Ok(root.join(path))
}

fn active_look_from_manifest(
    manifest: &StyleManifest,
    intensity: Option<f32>,
) -> Result<crate::tauri_commands::look_packs::ActivePackLook, String> {
    let (look, lut) = load_dominant_lut(manifest)?;
    Ok(crate::tauri_commands::look_packs::ActivePackLook {
        key: format!("imported:{}:{}", manifest.id, look.key),
        lut,
        intensity: strength_of(intensity),
        label: manifest.name.clone(),
        origin: crate::tauri_commands::colour_tables::ColourTableOrigin::ImportedStyle,
        source: safe_layer_path(&manifest.path, &look.file)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| manifest.path.to_string_lossy().into_owned()),
    })
}

fn load_dominant_lut(
    manifest: &StyleManifest,
) -> Result<(ImportedLook, std::sync::Arc<redlnx_render::Lut3D>), String> {
    use std::fs::File;
    use std::io::BufReader;

    let look = dominant_look(manifest)
        .ok_or_else(|| format!("Imported style '{}' has no LUT looks", manifest.name))?;
    let path = safe_layer_path(&manifest.path, &look.file)?;
    let file = File::open(&path).map_err(|error| format!("open {}: {error}", path.display()))?;
    let lut = redlnx_render::read_cube(BufReader::new(file))
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    Ok((look, std::sync::Arc::new(lut)))
}
