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

use crate::state::AppState;
use crate::types::{
    AppStorageInfo, RecentEdits, SceneShare, ShootingSignatureSummary, StyleExportBundle,
    StyleExportResult, StyleFacts, StyleInfo, StyleVersionInfo, TrainingInfo,
};
use redlnx_app::app_paths::{
    resolve_style_cover_path, resolve_style_model_path, style_cover_relative,
};
use redlnx_app::profiling_core::pack::learned::{self, Learning, PackLearning};
use redlnx_app::profiling_core::pack::personal::{self, PERSONAL_PACK_ID};
use redlnx_app::profiling_core::pack::versions::{self, Version};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use tauri::State;

#[path = "style_variant.rs"]
mod style_variant;

/// What the fields of the styles' packs are read from beside the library,
/// read outside its lock: every style command waits on it.
struct PackReads {
    /// The packs trained on this machine (`personal::Stored::own_packs`).
    own_packs: Vec<String>,
    /// Photos each pack developed at the photographer's own choice
    /// (`Store::style_hand_uses`); none while no catalog store is open.
    hand_uses: HashMap<String, i64>,
    /// What each pack learned (`learned::load`).
    learned: BTreeMap<String, PackLearning>,
    /// The versions of the packs read for, oldest first.
    versions: HashMap<String, Vec<Version>>,
    /// What could not be read, every pack's fields: the catalog's error or
    /// `<path>: <reason>`. The fields it feeds keep their default.
    errors: Vec<String>,
    /// The versions of a pack that could not be read, by pack.
    version_errors: HashMap<String, String>,
}

impl PackReads {
    /// With the versions of the packs `pack_ids`. A piece that cannot be
    /// read hides no style: the styles of the packs it feeds name it
    /// (`StyleFacts::read_errors`).
    async fn of(state: &AppState, pack_ids: impl IntoIterator<Item = String>) -> Self {
        let mut errors = Vec::new();
        let hand_uses = match super::library::library_pool_if_open() {
            Some(pool) => redlnx_catalog::Store::new(pool)
                .style_hand_uses()
                .await
                .unwrap_or_else(|error| {
                    errors.push(error.to_string());
                    HashMap::new()
                }),
            None => HashMap::new(),
        };
        let mut versions = HashMap::new();
        let mut version_errors = HashMap::new();
        for pack_id in pack_ids {
            match versions::load(&state.style_library_path, &pack_id) {
                Ok(kept) => {
                    versions.insert(pack_id, kept);
                }
                Err(error) => {
                    version_errors.insert(pack_id, error);
                }
            }
        }
        let own_packs = personal::stored(&state.style_library_path)
            .map(|stored| stored.own_packs)
            .unwrap_or_else(|error| {
                errors.push(error);
                Vec::new()
            });
        let learned = learned::load(&state.style_library_path).unwrap_or_else(|error| {
            errors.push(error);
            BTreeMap::new()
        });
        for error in errors.iter().chain(version_errors.values()) {
            tracing::warn!("style fields not read: {error}");
        }
        Self {
            own_packs,
            hand_uses,
            learned,
            versions,
            errors,
            version_errors,
        }
    }

    /// What the fields of the pack `pack_id` could not be read from.
    fn errors_of(&self, pack_id: &str) -> Vec<String> {
        self.errors
            .iter()
            .chain(self.version_errors.get(pack_id))
            .cloned()
            .collect()
    }
}

/// The packs of the library's styles.
fn library_packs(state: &AppState) -> Result<BTreeSet<String>, String> {
    Ok(state
        .style_library
        .lock()
        .map_err(|e| e.to_string())?
        .all_profiles()
        .into_iter()
        .filter_map(|profile| profile.pack_id.clone())
        .collect())
}

/// The pack of the library's style `id`; none for a style in no pack or not
/// in the library.
fn pack_of(state: &AppState, id: uuid::Uuid) -> Result<Option<String>, String> {
    Ok(state
        .style_library
        .lock()
        .map_err(|e| e.to_string())?
        .get_profile(id)
        .and_then(|profile| profile.pack_id.clone()))
}

/// What the list and the detail show beside `profile`; its pack's fields are
/// read off `signature`, the pack's signature with how the pack learns
/// (`None` for a style that does not learn), and off `packs`.
fn style_facts(
    profile: &redlnx_common::StyleProfile,
    signature: Option<(&redlnx_common::StyleProfile, Learning)>,
    packs: &PackReads,
) -> StyleFacts {
    let pack_id = profile.pack_id.as_deref();
    // What the pack learned over the fit its signature has now.
    let learned = signature
        .zip(pack_id)
        .and_then(|((signature, _), pack_id)| {
            packs.learned.get(pack_id).filter(|pack| {
                pack.fitted_at.as_deref() == Some(signature.training_info.training_date.as_str())
            })
        });
    let mut genre_summary: Vec<SceneShare> = profile
        .scene_signature
        .iter()
        .flat_map(|signature| &signature.scenes)
        .map(|(scene, share)| SceneShare {
            scene: scene.clone(),
            share: *share,
        })
        .collect();
    // A stable sort: a tie keeps the scenes' alphabetical order.
    genre_summary.sort_by(|a, b| b.share.total_cmp(&a.share));
    let mut adaptive_levers: Vec<String> = profile
        .adaptive_model
        .as_ref()
        .map(redlnx_engine::adaptive_model::photo_levers)
        .unwrap_or_default()
        .into_iter()
        .map(str::to_string)
        .collect();
    let following_light = learned
        .and_then(|pack| pack.styles.get(&profile.id.to_string()))
        .into_iter()
        .flat_map(|correction| {
            correction
                .colour
                .levers
                .iter()
                .chain(&correction.black_white.levers)
        })
        .filter(|lever| lever.light.is_some());
    for lever in following_light {
        if !adaptive_levers.contains(&lever.key) {
            adaptive_levers.push(lever.key.clone());
        }
    }
    StyleFacts {
        manual_apply_count: pack_id
            .and_then(|pack_id| packs.hand_uses.get(pack_id))
            .copied()
            .unwrap_or(0),
        in_smart_auto: signature.is_some_and(|(signature, _)| !signature.smart_auto_off),
        learning: signature.map(|(_, learning)| learning),
        genre_summary,
        light_distribution: profile.light_distribution,
        lever_ranges: profile
            .adaptive_model
            .as_ref()
            .map(|model| model.slider_support.clone())
            .unwrap_or_default(),
        adaptive_levers,
        recent: learned
            .map(|pack| RecentEdits {
                photos: pack.photos,
                sets: pack.jobs,
                updated_at: pack.updated_at.map(|at| at.to_rfc3339()),
            })
            .unwrap_or_default(),
        versions: pack_id
            .and_then(|pack_id| packs.versions.get(pack_id))
            .map(|kept| style_versions(kept, profile.id))
            .unwrap_or_default(),
        read_errors: pack_id
            .map(|pack_id| packs.errors_of(pack_id))
            .unwrap_or_default(),
    }
}

/// The style as the list shows it; its pack's fields are read off the pack's
/// signature in `library` and off `packs`.
fn style_info_from_profile(
    profile: &redlnx_common::StyleProfile,
    state: &AppState,
    library: &redlnx_common::StyleLibrary,
    packs: &PackReads,
) -> StyleInfo {
    let signature = profile
        .pack_id
        .as_deref()
        .and_then(|pack_id| learned::pack_learning(library, &packs.own_packs, pack_id));
    let resolved_model = resolve_style_model_path(&profile.model_path, &state.style_library_path);
    let model_exists = resolved_model.is_some_and(|path| path.is_file());
    let adj = &profile.sample_adjustments;
    let sig = &profile.shooting_signature;

    StyleInfo {
        id: profile.id.to_string(),
        name: profile.name.clone(),
        icon: profile.genre.icon().to_string(),
        genre: profile.genre.display_name().to_string(),
        is_builtin: profile.is_builtin,
        is_imported: false,
        can_apply_in_develop: true,
        provenance_label: None,
        confidence: profile.confidence,
        description: profile.description.clone(),
        model_path: profile.model_path.to_string_lossy().to_string(),
        model_exists,
        pack_id: profile.pack_id.clone(),
        pack_name: profile.pack_name.clone(),
        is_pack_default: profile.is_pack_default,
        facts: style_facts(profile, signature, packs),
        training_info: TrainingInfo {
            photo_count: profile.training_info.photo_count,
        },
        adjustment_preview: Some(super::imported_styles::adjustment_preview(adj)),
        mask_behavior: Some(format!("{:?}", profile.mask_editing_behavior)),
        mask_reliance_score: Some(profile.mask_reliance_score),
        // Counts imported LUT looks; a trained profile has none.
        collection_variant_count: 0,
        // Filled by `apply_pack_counts` once the whole list is known.
        pack_substyle_count: 0,
        pack_has_signature: false,
        tags: if profile.tags.is_empty() {
            redlnx_engine::style_tags::generate_style_tags(
                &profile.sample_adjustments,
                &profile.shooting_signature,
                profile.mask_editing_behavior,
                profile.mask_reliance_score,
                &profile.mask_patterns,
            )
        } else {
            profile.tags.clone()
        },
        shooting_summary: shooting_summary(sig),
        dominant_camera_profile: {
            let profile_str = format!("{:?}", adj.camera_profile);
            if profile_str == "AdobeStandard" {
                None
            } else {
                Some(profile_str)
            }
        },
        dominant_film_simulation: adj.film_simulation.as_ref().map(|f| format!("{:?}", f)),
        created_at: profile.created_at.clone(),
        photographer_edit: profile.photographer_edit.clone(),
        preview_image_path: profile.preview_image.as_ref().map(|path| {
            resolve_style_cover_path(path, &state.style_library_path)
                .to_string_lossy()
                .to_string()
        }),
    }
}

/// The capture the style's training photos share; none without one.
fn shooting_summary(
    sig: &redlnx_common::ShootingPreferenceSignature,
) -> Option<ShootingSignatureSummary> {
    (sig.sample_count > 0).then_some(ShootingSignatureSummary {
        median_iso: sig.median_iso,
        median_focal: sig.median_focal_length,
        median_aperture: sig.median_aperture,
        wide_pct: sig.wide_focal_pct,
        tele_pct: sig.tele_focal_pct,
        high_iso_pct: sig.high_iso_pct,
    })
}

#[tauri::command]
pub async fn get_available_styles(state: State<'_, AppState>) -> Result<Vec<StyleInfo>, String> {
    let packs = PackReads::of(&state, library_packs(&state)?).await;
    let profiles = {
        let library = state.style_library.lock().map_err(|e| e.to_string())?;
        library
            .all_profiles()
            .iter()
            .map(|profile| style_info_from_profile(profile, &state, &library, &packs))
            .collect()
    };
    let imported = super::imported_styles::scan(&state.style_library_path);
    Ok(apply_pack_counts(super::imported_styles::merge(
        profiles, imported,
    )))
}

/// Pack membership key. The UI groups by the same rule, so the counts below
/// describe the packs the user actually sees: built-ins are one pack, and a
/// user style with no pack lands in the legacy bucket rather than alone.
fn pack_group_key(style: &StyleInfo) -> String {
    if style.is_builtin {
        return "builtin".to_string();
    }
    style
        .pack_id
        .clone()
        .unwrap_or_else(|| "legacy-user".to_string())
}

/// Stamp each style with its pack's substyle count and whether that pack has a
/// signature. Counted here so "N substyles" cannot mean two things in two
/// screens.
fn apply_pack_counts(styles: Vec<StyleInfo>) -> Vec<StyleInfo> {
    let mut substyles: HashMap<String, usize> = HashMap::new();
    let mut signatures: HashMap<String, bool> = HashMap::new();
    for style in &styles {
        let key = pack_group_key(style);
        if style.is_pack_default {
            signatures.insert(key, true);
        } else {
            *substyles.entry(key).or_insert(0) += 1;
        }
    }
    styles
        .into_iter()
        .map(|style| {
            let key = pack_group_key(&style);
            StyleInfo {
                pack_substyle_count: substyles.get(&key).copied().unwrap_or(0),
                pack_has_signature: signatures.get(&key).copied().unwrap_or(false),
                ..style
            }
        })
        .collect()
}

/// Maximum side length (px) of the cached cover image; larger sources are
/// downscaled with Lanczos3. Covers every surface in the app and keeps each
/// cover under 300 KB.
const COVER_MAX_DIMENSION: u32 = 1024;
const COVER_IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "avif"];

/// Persist the chosen cover photo by copying (and downscaling) it to
/// `<library_dir>/covers/<style_uuid>.jpg`, so moving or deleting the original
/// does not break the cover.
///
/// The source must be a normal image file (JPG, PNG, WebP, AVIF). RAW files
/// stay out of the cover flow; training thumbnails are only previews.
///
/// Passing `None` (or an empty string) clears the cover and removes the
/// associated file from the covers directory.
#[tauri::command]
pub async fn update_style_preview_image(
    style_id: String,
    preview_image_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<StyleInfo, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    let packs = PackReads::of(&state, pack_of(&state, uuid)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let profile = library
        .get_profile_mut(uuid)
        .ok_or_else(|| format!("Style '{}' not found", style_id))?;

    let library_dir = state
        .style_library_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let covers_dir = library_dir.join("covers");
    let target_path = covers_dir.join(format!("{}.jpg", uuid));

    let source = preview_image_path
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let stored: Option<PathBuf> = match source {
        Some(src) => {
            // If the picker handed us back the same managed path we
            // already wrote (rare but possible), skip the recopy.
            if src != target_path {
                std::fs::create_dir_all(&covers_dir)
                    .map_err(|e| format!("Could not prepare covers dir: {}", e))?;
                save_cover_image(&src, &target_path)?;
            }
            Some(style_cover_relative(uuid))
        }
        None => {
            // Clearing the cover — best-effort delete of any prior file.
            if target_path.exists() {
                let _ = std::fs::remove_file(&target_path);
            }
            None
        }
    };

    profile.preview_image = stored;
    let updated = profile.clone();
    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;
    Ok(style_info_from_profile(&updated, &state, &library, &packs))
}

#[tauri::command]
pub async fn set_style_cover_from_bytes(
    style_id: String,
    bytes: Vec<u8>,
    state: State<'_, AppState>,
) -> Result<StyleInfo, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("Could not decode cover image: {}", e))?;
    if !state
        .style_library
        .lock()
        .map_err(|e| e.to_string())?
        .get_profile(uuid)
        .is_some()
    {
        return Err(format!("Style '{}' not found", style_id));
    }

    // The cover is resized and encoded before the library lock: every other
    // style command waits on it.
    let library_dir = state
        .style_library_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let covers_dir = library_dir.join("covers");
    let target_path = covers_dir.join(format!("{}.jpg", uuid));
    std::fs::create_dir_all(&covers_dir)
        .map_err(|e| format!("Could not prepare covers dir: {}", e))?;
    write_cover_image(img, &target_path)?;

    let packs = PackReads::of(&state, pack_of(&state, uuid)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let profile = library
        .get_profile_mut(uuid)
        .ok_or_else(|| format!("Style '{}' not found", style_id))?;
    profile.preview_image = Some(style_cover_relative(uuid));
    let updated = profile.clone();
    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;
    Ok(style_info_from_profile(&updated, &state, &library, &packs))
}

/// A photo a style was trained on, with its catalog asset when the catalog
/// holds it, whose stored previews the cover picker shows.
#[derive(serde::Serialize)]
pub struct StyleSetPhoto {
    path: String,
    asset_id: Option<String>,
}

/// The photos a style was trained on (`refit::trained_photos`), read from the
/// evidence archive: no photo is opened.
#[tauri::command]
pub async fn get_style_set_photos(
    style_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<StyleSetPhoto>, String> {
    use redlnx_app::profiling_core::{evidence_store, pack::refit};
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    let style = state
        .style_library
        .lock()
        .map_err(|e| e.to_string())?
        .get_profile(uuid)
        .cloned()
        .ok_or_else(|| format!("Style '{}' not found", style_id))?;
    let evidence = evidence_store::evidence_path(
        state
            .style_library_path
            .parent()
            .ok_or("style library has no parent")?,
    );
    let paths = tauri::async_runtime::spawn_blocking(move || {
        evidence_store::evidence_records_if_present(&evidence)
            .map(|records| refit::trained_photos(&records, &style))
    })
    .await
    .map_err(|error| format!("style set task failed: {error}"))??;
    let assets = redlnx_catalog::Store::new(super::library::library_pool().await?)
        .asset_ids_for_paths(&paths)
        .await
        .map_err(|error| error.to_string())?;
    Ok(paths
        .into_iter()
        .map(|path| StyleSetPhoto {
            asset_id: assets.get(&path).map(uuid::Uuid::to_string),
            path,
        })
        .collect())
}

/// Decode the source image, downscale to `COVER_MAX_DIMENSION` if needed,
/// and re-encode as JPEG at quality 85. Always writes JPEG regardless of
/// input format (JPG, PNG, WebP, AVIF via the `image` crate features) so the
/// frontend has a stable mime type to load.
fn save_cover_image(source: &Path, target: &Path) -> Result<(), String> {
    if !is_supported_cover_image(source) {
        return Err("Cover image must be JPG, PNG, WebP, or AVIF".to_string());
    }
    let img = image::open(source)
        .map_err(|e| format!("Could not open cover image '{}': {}", source.display(), e))?;
    write_cover_image(img, target)
}

fn write_cover_image(img: image::DynamicImage, target: &Path) -> Result<(), String> {
    let resized = if img.width() > COVER_MAX_DIMENSION || img.height() > COVER_MAX_DIMENSION {
        img.resize(
            COVER_MAX_DIMENSION,
            COVER_MAX_DIMENSION,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let mut buffer = std::io::Cursor::new(Vec::new());
    resized
        .to_rgb8()
        .write_to(&mut buffer, image::ImageFormat::Jpeg)
        .map_err(|e| format!("Could not encode cover JPEG: {}", e))?;
    std::fs::write(target, buffer.into_inner())
        .map_err(|e| format!("Could not write cover to '{}': {}", target.display(), e))?;
    Ok(())
}

fn is_supported_cover_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let ext = ext.to_ascii_lowercase();
            COVER_IMAGE_EXTENSIONS.contains(&ext.as_str())
        })
        .unwrap_or(false)
}

/// The naming rule of the style library: non-empty, at most 80 characters, and
/// unique case-insensitively across every profile except `keep`. Shared by both
/// entry points that name a profile, so creation never accepts a name rename
/// would refuse.
fn validated_style_name(
    library: &redlnx_common::StyleLibrary,
    name: &str,
    keep: Option<uuid::Uuid>,
) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Substyle name cannot be empty".to_string());
    }
    if trimmed.chars().count() > 80 {
        return Err("Substyle name must be 80 characters or fewer".to_string());
    }
    if library
        .all_profiles()
        .iter()
        .any(|profile| Some(profile.id) != keep && profile.name.eq_ignore_ascii_case(trimmed))
    {
        return Err(format!("A substyle named '{}' already exists", trimmed));
    }
    Ok(trimmed.to_string())
}

/// Copy the variant's cover into its own managed slot under `covers/`: the
/// inherited `covers/<source-uuid>.jpg` is removed with the source by
/// `delete_style_bundle`. Best-effort: a failed copy leaves the variant
/// without a cover.
fn adopt_variant_cover(variant: &mut redlnx_common::StyleProfile, library_dir: &Path) {
    let Some(source) = variant.preview_image.clone() else {
        return;
    };
    let source = library_dir.join(source);
    let covers_dir = library_dir.join("covers");
    let target = covers_dir.join(format!("{}.jpg", variant.id));
    if source == target {
        return;
    }
    let copied = std::fs::create_dir_all(&covers_dir)
        .map_err(|e| e.to_string())
        .and_then(|()| save_cover_image(&source, &target));
    variant.preview_image = copied.is_ok().then(|| style_cover_relative(variant.id));
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_style_variant(
    style_id: String,
    variant_name: String,
    preview_image_path: Option<String>,
    exposure_delta: f32,
    contrast_delta: i32,
    saturation_delta: i32,
    // Optional extra delta sliders. The UI may omit any of these (older
    // builds, simplified flows); absent values are no-ops.
    highlights_delta: Option<i32>,
    shadows_delta: Option<i32>,
    vibrance_delta: Option<i32>,
    clarity_delta: Option<i32>,
    texture_delta: Option<i32>,
    state: State<'_, AppState>,
) -> Result<StyleInfo, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    // The variant joins its source's pack, or founds one: no version is kept
    // of a pack not trained on this machine.
    let packs = PackReads::of(&state, pack_of(&state, uuid)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let source = library
        .get_profile(uuid)
        .cloned()
        .ok_or_else(|| format!("Style '{}' not found", style_id))?;

    let trimmed_name = validated_style_name(&library, &variant_name, None)?;

    let mut variant = style_variant::derive_variant(
        &source,
        &style_variant::VariantSpec {
            name: trimmed_name,
            preview_image: preview_image_path
                .filter(|path| !path.trim().is_empty())
                .map(PathBuf::from),
            exposure: exposure_delta,
            contrast: contrast_delta,
            highlights: highlights_delta.unwrap_or(0),
            shadows: shadows_delta.unwrap_or(0),
            saturation: saturation_delta,
            vibrance: vibrance_delta.unwrap_or(0),
            clarity: clarity_delta.unwrap_or(0),
            texture: texture_delta.unwrap_or(0),
        },
        &library,
    );

    let library_dir = state
        .style_library_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    adopt_variant_cover(&mut variant, &library_dir);

    library.add_profile(variant.clone());
    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;

    Ok(style_info_from_profile(&variant, &state, &library, &packs))
}

/// The imported or saved style `id`; `None` when the library holds it instead.
fn imported_style(
    state: &AppState,
    id: uuid::Uuid,
) -> Result<Option<redlnx_catalog::StyleManifest>, String> {
    let library = state.style_library.lock().map_err(|e| e.to_string())?;
    if library.get_profile(id).is_some() {
        return Ok(None);
    }
    Ok(super::imported_styles::find(&state.style_library_path, id))
}

/// Rename a substyle the user trained, imported or saved. Built-in presets are
/// intentionally locked: they are refreshed from app assets at startup and
/// should remain stable.
#[tauri::command]
pub async fn rename_style_bundle(
    style_id: String,
    new_name: String,
    state: State<'_, AppState>,
) -> Result<StyleInfo, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    if let Some(mut manifest) = imported_style(&state, uuid)? {
        let name = {
            let library = state.style_library.lock().map_err(|e| e.to_string())?;
            validated_style_name(&library, &new_name, Some(uuid))?
        };
        super::imported_styles::rename(&mut manifest, name)?;
        redlnx_catalog::Store::new(super::library::library_pool().await?)
            .update_style_by_id(&manifest)
            .await
            .map_err(|error| error.to_string())?;
        return Ok(super::imported_styles::style_info(&manifest));
    }
    let packs = PackReads::of(&state, pack_of(&state, uuid)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let trimmed_name = validated_style_name(&library, &new_name, Some(uuid))?;

    let updated = {
        let profile = library
            .get_profile_mut(uuid)
            .ok_or_else(|| format!("Style '{}' not found", style_id))?;
        if profile.is_builtin {
            return Err("Built-in styles cannot be renamed".to_string());
        }
        profile.name = trimmed_name;
        profile.clone()
    };

    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;

    Ok(style_info_from_profile(&updated, &state, &library, &packs))
}

/// Styles → Edit: the photographer's correction saved on the style itself.
/// `None`, or a correction that changes nothing, restores the style as
/// trained. Built-ins stay locked as for rename. Answers the style as the list
/// shows it; for the Personal Base (`personal`), its detail
/// ([`get_personal_style_detail`]).
#[tauri::command]
pub async fn set_style_edit(
    style_id: String,
    edit: Option<redlnx_common::StyleEdit>,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let edit = edit.filter(|edit| *edit != redlnx_common::StyleEdit::default());
    if style_id == PERSONAL_PACK_ID {
        let style = personal::set_edit(&state.style_library_path, edit)?
            .ok_or_else(|| format!("Style '{}' not found", style_id))?;
        return personal_detail(&state, &style).await;
    }
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    let packs = PackReads::of(&state, pack_of(&state, uuid)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;
    let updated = {
        let profile = library
            .get_profile_mut(uuid)
            .ok_or_else(|| format!("Style '{}' not found", style_id))?;
        if profile.is_builtin {
            return Err("Built-in styles cannot be edited".to_string());
        }
        profile.photographer_edit = edit;
        profile.clone()
    };
    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;
    serde_json::to_value(style_info_from_profile(&updated, &state, &library, &packs))
        .map_err(|e| format!("Serialization error: {}", e))
}

/// Delete a user-trained substyle; built-in styles cannot be removed. Returns
/// the remaining styles.
///
/// Side effects, in order:
/// 1. Removes the profile from the in-memory `StyleLibrary`.
/// 2. Persists the library JSON.
/// 3. Best-effort delete of the model.onnx asset, only when no surviving
///    profile points at it; failures are logged, not returned, since the
///    library JSON is already updated.
/// 4. Once no profile of its pack is left, best-effort delete of the pack's
///    kept version and its evidence records, outside the library lock, and
///    refresh of the invisible style when that changes what it is fitted
///    from.
#[tauri::command]
pub async fn delete_style_bundle(
    style_id: String,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<Vec<StyleInfo>, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    if let Some(manifest) = imported_style(&state, uuid)? {
        // The index row first: left behind, it would refuse the same settings
        // as already there.
        redlnx_catalog::Store::new(super::library::library_pool().await?)
            .delete_style(uuid)
            .await
            .map_err(|error| error.to_string())?;
        std::fs::remove_dir_all(&manifest.path)
            .map_err(|error| format!("remove {}: {error}", manifest.path.display()))?;
        return get_available_styles(state).await;
    }
    let packs = PackReads::of(&state, library_packs(&state)?).await;
    let mut library = state.style_library.lock().map_err(|e| e.to_string())?;

    let target = library
        .get_profile(uuid)
        .cloned()
        .ok_or_else(|| format!("Style '{}' not found", style_id))?;
    if target.is_builtin {
        return Err("Built-in styles cannot be deleted".to_string());
    }

    library.remove_profile(uuid);
    library
        .save(&state.style_library_path)
        .map_err(|e| format!("Failed to save style library: {}", e))?;

    if let Some(model_path) =
        resolve_style_model_path(&target.model_path, &state.style_library_path)
        && model_path.is_file()
        && !style_variant::model_asset_is_shared(&library, &model_path, &state.style_library_path)
        && let Err(err) = std::fs::remove_file(&model_path)
    {
        tracing::warn!(
            "Failed to remove model asset for deleted style {}: {}",
            target.name,
            err
        );
    }

    // Remove the managed cover from the covers directory, not
    // `target.preview_image`, which may point at the user's original file.
    if let Some(library_dir) = state.style_library_path.parent() {
        let cover_path = library_dir.join("covers").join(format!("{}.jpg", uuid));
        if cover_path.exists()
            && let Err(err) = std::fs::remove_file(&cover_path)
        {
            tracing::warn!(
                "Failed to remove cover for deleted style {}: {}",
                target.name,
                err
            );
        }
    }

    let dimension = personal::trained_dimension(&library);
    let pack_gone = target.pack_id.clone().filter(|pack_id| {
        !library
            .all_profiles()
            .iter()
            .any(|profile| profile.pack_id.as_deref() == Some(pack_id.as_str()))
    });
    let mut remaining: Vec<StyleInfo> = library
        .all_profiles()
        .iter()
        .map(|p| style_info_from_profile(p, &state, &library, &packs))
        .collect();
    drop(library);
    if let Some(pack_id) = pack_gone {
        forget_pack(&app, &state.style_library_path, &pack_id, dimension);
    }
    remaining.sort_by(|a, b| {
        b.is_builtin
            .cmp(&a.is_builtin)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(apply_pack_counts(remaining))
}

/// Drop what was kept of a deleted pack, then refresh the invisible style
/// (`profiling::refresh_personal_in_background`) when what it is fitted from
/// changed: the archive held samples of the pack, or the style stored is not
/// at `dimension`, the decode dimension the library now gives it
/// (`personal::trained_dimension`). A record that cannot be read is written
/// again.
fn forget_pack(
    app: &tauri::AppHandle,
    style_library_path: &Path,
    pack_id: &str,
    dimension: Option<u32>,
) {
    use redlnx_app::profiling_core::evidence_store;
    if let Err(err) = versions::forget(style_library_path, pack_id) {
        tracing::warn!("Failed to remove the versions of deleted pack {pack_id}: {err}");
    }
    let evidence =
        evidence_store::evidence_path(style_library_path.parent().unwrap_or(Path::new(".")));
    let dropped = evidence_store::drop_pack(&evidence, pack_id).unwrap_or_else(|err| {
        tracing::warn!("Failed to remove the evidence of deleted pack {pack_id}: {err}");
        false
    });
    let fitted_at = personal::load(style_library_path).map(|style| {
        style
            .and_then(|style| style.adaptive_model)
            .map(|model| model.feature_max_dimension)
    });
    if dropped || fitted_at != Ok(dimension) {
        super::profiling::refresh_personal_in_background(app.clone());
    }
}

/// The Personal Base, the invisible style, as [`get_style_detail`] shows a
/// style ([`personal_detail`]); `None` when none is stored.
#[tauri::command]
pub async fn get_personal_style_detail(
    state: State<'_, AppState>,
) -> Result<Option<serde_json::Value>, String> {
    let Some(style) = personal::load(&state.style_library_path)? else {
        return Ok(None);
    };
    personal_detail(&state, &style).await.map(Some)
}

/// The stored invisible style as a style's detail under the id the commands
/// take for it, with its pack's fields: Auto smart always plans it where no
/// trained style covers the job, it always learns, keeps no version, and
/// covers no scene or light of its own: over it the Auto decides the light.
/// Its tone and capture as the list shows a style's; it has no cover.
async fn personal_detail(
    state: &AppState,
    style: &redlnx_common::StyleProfile,
) -> Result<serde_json::Value, String> {
    let packs = PackReads::of(state, std::iter::empty()).await;
    let mut facts = style_facts(style, Some((style, Learning::On)), &packs);
    facts.genre_summary = Vec::new();
    facts.light_distribution = None;
    let mut detail = with_facts(style, facts)?;
    if let Some(fields) = detail.as_object_mut() {
        fields.insert("id".to_string(), PERSONAL_PACK_ID.into());
        let serialization = |e: serde_json::Error| format!("Serialization error: {}", e);
        fields.insert(
            "adjustment_preview".to_string(),
            serde_json::to_value(super::imported_styles::adjustment_preview(
                &style.sample_adjustments,
            ))
            .map_err(serialization)?,
        );
        fields.insert(
            "shooting_summary".to_string(),
            serde_json::to_value(shooting_summary(&style.shooting_signature))
                .map_err(serialization)?,
        );
    }
    Ok(detail)
}

/// `profile` as it is saved, with `facts` beside its fields.
fn with_facts(
    profile: &redlnx_common::StyleProfile,
    facts: StyleFacts,
) -> Result<serde_json::Value, String> {
    let serialization = |e: serde_json::Error| format!("Serialization error: {}", e);
    let mut detail = serde_json::to_value(profile).map_err(serialization)?;
    if let (Some(fields), serde_json::Value::Object(facts)) = (
        detail.as_object_mut(),
        serde_json::to_value(facts).map_err(serialization)?,
    ) {
        fields.extend(facts);
    }
    Ok(detail)
}

/// A style of the library as its saved profile, with the fields the list
/// shows beside it ([`style_facts`]); an imported look as its manifest.
#[tauri::command]
pub async fn get_style_detail(
    style_id: String,
    state: State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let uuid = uuid::Uuid::parse_str(&style_id).map_err(|e| format!("Invalid style ID: {}", e))?;
    let found = state
        .style_library
        .lock()
        .map_err(|e| e.to_string())?
        .get_profile(uuid)
        .cloned();
    let Some(profile) = found else {
        return super::imported_styles::detail(&state.style_library_path, uuid);
    };
    let packs = PackReads::of(&state, profile.pack_id.clone()).await;
    let facts = {
        let library = state.style_library.lock().map_err(|e| e.to_string())?;
        let signature = profile
            .pack_id
            .as_deref()
            .and_then(|pack_id| learned::pack_learning(&library, &packs.own_packs, pack_id));
        style_facts(&profile, signature, &packs)
    };
    with_facts(&profile, facts)
}

/// The versions `kept` of a pack (`pack::versions`), newest first, each with
/// the tone of the style `style_id` in it.
fn style_versions(kept: &[Version], style_id: uuid::Uuid) -> Vec<StyleVersionInfo> {
    kept.iter()
        .rev()
        .map(|version| StyleVersionInfo {
            adjustment_preview: version
                .profiles
                .iter()
                .find(|profile| profile.id == style_id)
                .map(|profile| {
                    super::imported_styles::adjustment_preview(&profile.sample_adjustments)
                }),
            id: version.id.clone(),
            label: version.label,
            created_at: version.created_at.clone(),
        })
        .collect()
}

#[tauri::command]
pub fn get_app_storage_info(state: State<'_, AppState>) -> Result<AppStorageInfo, String> {
    let app_data_dir = redlnx_app::app_paths::default_app_data_dir();
    let models_dir = app_data_dir.join("models").join("profiles");

    let logs_dir = crate::logging::current_log_path()
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| app_data_dir.join("logs"));

    std::fs::create_dir_all(&app_data_dir)
        .map_err(|e| format!("Failed to create app data directory: {e}"))?;
    std::fs::create_dir_all(&models_dir)
        .map_err(|e| format!("Failed to create models directory: {e}"))?;
    std::fs::create_dir_all(&logs_dir)
        .map_err(|e| format!("Failed to create log directory: {e}"))?;

    Ok(AppStorageInfo {
        app_data_dir: app_data_dir.to_string_lossy().to_string(),
        style_library_path: state.style_library_path.to_string_lossy().to_string(),
        runtime_settings_path: state.runtime_settings_path.to_string_lossy().to_string(),
        models_dir: models_dir.to_string_lossy().to_string(),
        logs_dir: logs_dir.to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub async fn export_style_bundle(
    style_id: String,
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<StyleExportResult, String> {
    use tauri_plugin_dialog::DialogExt;

    let style_uuid = uuid::Uuid::parse_str(&style_id).map_err(|_| "Invalid style ID")?;
    let style = {
        let library = state.style_library.lock().map_err(|e| e.to_string())?;
        library
            .get_profile(style_uuid)
            .cloned()
            .ok_or("Style not found")?
    };

    let default_name = format!(
        "{}.psai-style.json",
        redlnx_engine::profiling::slugify_filename(&style.name)
    );
    let selected = app
        .dialog()
        .file()
        .set_file_name(&default_name)
        .add_filter("Photo Style Bundle", &["json"])
        .blocking_save_file();

    let output_path = PathBuf::from(
        selected
            .ok_or_else(|| "Export cancelled".to_string())?
            .to_string(),
    );

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create export directory: {}", e))?;
    }

    let model_source = resolve_style_model_path(&style.model_path, &state.style_library_path)
        .filter(|path| path.is_file());
    let mut model_file: Option<String> = None;
    let mut model_export_path: Option<String> = None;
    let mut model_copied = false;

    if let Some(model_source) = &model_source {
        let model_name = format!(
            "{}.onnx",
            redlnx_engine::profiling::slugify_filename(&style.name)
        );
        let model_target = output_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&model_name);

        if std::fs::copy(model_source, &model_target).is_ok() {
            model_file = Some(model_name);
            model_export_path = Some(model_target.to_string_lossy().to_string());
            model_copied = true;
        }
    }

    let bundle = StyleExportBundle {
        format_version: 1,
        exported_at: chrono::Utc::now().to_rfc3339(),
        style,
        model_file,
    };

    let json = serde_json::to_string_pretty(&bundle)
        .map_err(|e| format!("Failed to serialize style bundle: {}", e))?;
    std::fs::write(&output_path, json)
        .map_err(|e| format!("Failed to write style bundle: {}", e))?;

    Ok(StyleExportResult {
        output_path: output_path.to_string_lossy().to_string(),
        model_copied,
        model_source_path: model_source.map(|path| path.to_string_lossy().to_string()),
        model_export_path,
    })
}
