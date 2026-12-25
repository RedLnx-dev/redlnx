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
// Per-photo develop resolution + master cache, shared by both export executors:
// one develop per group of targets with identical pre-encoder pixels, N encodes
// downstream. Only what changes develop pixels belongs in
// `DevelopCompatibilityKey` — a post-develop field in there costs a render.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use redlnx_render::{
    LinearImage, OutputFormat, PreparedRender, RenderOptions, prepare_render,
    prepare_render_with_denoise, prepare_render_with_mask_resolver,
};

/// `None` renders the sidecar as written, `V1Calibrated` translates it through
/// the calibrated sidecar seam (`redlnx_engine::lr_seam`): same input,
/// different pixels, so the caller asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SeamVersion {
    None,
    V1Calibrated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum RenderTailCompatibility {
    DisplayReferred,
    SceneLinear,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PostLutCompatibility {
    identity: usize,
    weight_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct DevelopCompatibilityKey {
    photo_contract: usize,
    max_dimension: Option<u32>,
    output_profile: &'static str,
    post_luts: Vec<PostLutCompatibility>,
    tail: RenderTailCompatibility,
    denoise_enabled: bool,
    denoise_strength_bits: Option<u32>,
    mask_rasters: Option<usize>,
}

pub(super) struct CachedDevelopMaster {
    prepared: PreparedRender,
}

#[derive(Default)]
pub(super) struct DevelopMasterCache {
    pub(super) values: HashMap<DevelopCompatibilityKey, Result<CachedDevelopMaster, String>>,
    pub(super) prepare_count: usize,
}

pub(super) struct ResolvedPhotoRender {
    contract_id: usize,
    pub(super) adjustments: redlnx_common::DevelopSettings,
    /// The render version `adjustments` were saved under; `None` when unknown.
    pub(super) saved_render_version: Option<u32>,
    pub(super) options: RenderOptions,
    denoise_strength: Option<f32>,
    mask_context: Option<(
        redlnx_catalog::CollateralPlacement,
        std::sync::Arc<redlnx_engine::raster_store::RasterStore>,
    )>,
    mask_quota: Mutex<Option<redlnx_app::governor::Quota>>,
    mask_source: std::sync::OnceLock<Result<super::mask_producer::MaskSourceFingerprint, String>>,
}

pub(super) fn uses_raster_masks(adjustments: &redlnx_common::DevelopSettings) -> bool {
    fn enabled_raster_mask(masks: &[redlnx_common::Mask]) -> bool {
        masks.iter().any(|mask| match mask {
            redlnx_common::Mask::Subject(mask) => mask.enabled,
            redlnx_common::Mask::Background(mask) => mask.enabled,
            redlnx_common::Mask::Sky(mask) => mask.enabled,
            redlnx_common::Mask::DepthRange(mask) => mask.enabled,
            redlnx_common::Mask::Combined(mask) => {
                mask.enabled && enabled_raster_mask(&mask.components)
            }
            _ => false,
        })
    }
    enabled_raster_mask(&adjustments.masks)
        || super::mask_producer::wants_depth_export_raster(adjustments)
        || adjustments
            .subject_masks
            .iter()
            .any(redlnx_common::SubjectMask::owns_raster)
}

impl ResolvedPhotoRender {
    pub(super) fn new(
        adjustments: redlnx_common::DevelopSettings,
        saved_render_version: Option<u32>,
        options: RenderOptions,
        denoise_strength: Option<f32>,
    ) -> Self {
        static NEXT_CONTRACT_ID: AtomicUsize = AtomicUsize::new(1);

        Self {
            contract_id: NEXT_CONTRACT_ID.fetch_add(1, Ordering::Relaxed),
            adjustments,
            saved_render_version,
            options,
            denoise_strength,
            mask_context: None,
            mask_quota: Mutex::new(None),
            mask_source: std::sync::OnceLock::new(),
        }
    }

    pub(super) fn with_mask_placement(
        mut self,
        placement: redlnx_catalog::CollateralPlacement,
    ) -> Self {
        self.mask_context = Some((
            placement,
            std::sync::Arc::new(redlnx_engine::raster_store::RasterStore::new()),
        ));
        self
    }

    pub(super) fn compatibility_key(&self, options: &RenderOptions) -> DevelopCompatibilityKey {
        DevelopCompatibilityKey {
            // This identity binds the immutable DCP/lens/mask/denoise inputs resolved per photo.
            photo_contract: self.contract_id,
            max_dimension: options.max_dimension,
            output_profile: options.output_profile.token(),
            post_luts: options
                .post_luts
                .iter()
                .map(|post_lut| PostLutCompatibility {
                    identity: std::sync::Arc::as_ptr(&post_lut.lut) as usize,
                    weight_bits: post_lut.weight.to_bits(),
                })
                .collect(),
            tail: if options.format == OutputFormat::Tiff32Float {
                RenderTailCompatibility::SceneLinear
            } else {
                RenderTailCompatibility::DisplayReferred
            },
            denoise_enabled: options.denoise,
            denoise_strength_bits: self.denoise_strength.map(f32::to_bits),
            mask_rasters: options
                .mask_rasters
                .as_ref()
                .map(|handle| std::sync::Arc::as_ptr(&handle.0) as *const () as usize),
        }
    }
}

pub(super) async fn catalog_develops_for_paths(
    paths: &[String],
) -> Result<HashMap<String, redlnx_catalog::ImportedDevelop>, String> {
    let canonical_paths: Vec<String> = paths
        .iter()
        .map(|path| redlnx_catalog::canonical_path_text(path))
        .collect();
    let pool = super::library::library_pool().await?;
    let catalog_develops = redlnx_catalog::Store::new(pool)
        .imported_master_develop_for_paths(&canonical_paths)
        .await
        .map_err(|error| format!("failed to resolve catalog develop for export: {error}"))?;
    Ok(paths
        .iter()
        .zip(canonical_paths)
        .filter_map(|(path, canonical)| {
            catalog_develops
                .get(&canonical)
                .cloned()
                .map(|develop| (path.clone(), develop))
        })
        .collect())
}

/// The develop a photo renders with: its sidecar's or its catalog record's, and
/// for one nobody developed the state Develop opens it in.
pub(super) fn resolve_photo_render(
    raw: &Path,
    xmp_arg: Option<&Path>,
    catalog_develop: Option<&redlnx_catalog::ImportedDevelop>,
    photo_seed: &RenderOptions,
    seam: SeamVersion,
) -> Result<ResolvedPhotoRender, String> {
    let loaded = xmp_arg.map(|xmp| {
        let state = redlnx_catalog::ImportedDevelop::load_sidecar(catalog_develop, xmp);
        let version =
            redlnx_catalog::ImportedDevelop::saved_render_version(catalog_develop, &state, xmp);
        (state, version)
    });
    let (sidecar, saved_render_version) = match loaded {
        Some((redlnx_xmp::XmpLoadState::Parsed(adjustments), version)) => {
            (Some(*adjustments), version)
        }
        Some((redlnx_xmp::XmpLoadState::Invalid(error), _)) => return Err(error.to_string()),
        Some((redlnx_xmp::XmpLoadState::Absent, version)) => (None, version),
        None => (
            None,
            catalog_develop.and_then(|develop| develop.render_version),
        ),
    };
    let parsed = sidecar
        .or_else(|| catalog_develop.map(|develop| develop.adjustments.clone()))
        .unwrap_or_else(|| {
            let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(raw);
            super::manual_edit::cold_start_develop(raw, &exif)
        });
    let mut adjustments = match seam {
        SeamVersion::None => parsed,
        SeamVersion::V1Calibrated => {
            redlnx_engine::lr_seam::translate_for_render(
                &parsed,
                redlnx_engine::lr_seam::SeamVersion::V1Calibrated,
            )
            .0
        }
    };
    let mut options = photo_seed.clone();
    let (camera_look, dcp_path) =
        redlnx_app::camera_looks::prepare_render_sources(&mut adjustments);
    options.post_luts.extend(camera_look);
    if adjustments.look_pack.is_some()
        && let Some(pack) =
            super::look_packs::resolve_photo_pack(&super::look_packs::load_registry(), &adjustments)
    {
        options.post_luts.push(pack.post_lut());
    }
    options.dcp_path = dcp_path;
    Ok(ResolvedPhotoRender::new(
        adjustments,
        saved_render_version,
        options,
        None,
    ))
}

pub(super) fn resolved_photo<'a>(
    slot: &'a mut Option<Result<ResolvedPhotoRender, String>>,
    raw: &Path,
    xmp_arg: Option<&Path>,
    catalog_develop: Option<&redlnx_catalog::ImportedDevelop>,
    photo_seed: &RenderOptions,
    seam: SeamVersion,
    placement: Option<redlnx_catalog::CollateralPlacement>,
) -> Result<&'a ResolvedPhotoRender, String> {
    if slot.is_none() {
        *slot = Some(
            resolve_photo_render(raw, xmp_arg, catalog_develop, photo_seed, seam).and_then(
                |photo| {
                    if uses_raster_masks(&photo.adjustments) {
                        placement
                            .map(|placement| photo.with_mask_placement(placement))
                            .ok_or_else(|| {
                                "mask collateral placement unavailable for export".into()
                            })
                    } else {
                        Ok(photo)
                    }
                },
            ),
        );
    }
    match slot.as_ref().expect("resolved photo slot initialized") {
        Ok(photo) => Ok(photo),
        Err(error) => Err(error.clone()),
    }
}

pub(super) fn prepare_develop_master<'a>(
    cache: &'a mut DevelopMasterCache,
    key: DevelopCompatibilityKey,
    raw: &Path,
    photo: &ResolvedPhotoRender,
    options: &RenderOptions,
) -> Result<&'a PreparedRender, String> {
    if !cache.values.contains_key(&key) {
        cache.prepare_count += 1;
        let adjustments = &photo.adjustments;
        let mut develop_options = options.clone();
        develop_options.metadata = None;
        let started = Instant::now();
        let prepared = if let Some((placement, store)) = &photo.mask_context {
            let fingerprint = photo
                .mask_source
                .get_or_init(|| super::mask_producer::MaskSourceIdentity::for_decoded(raw))
                .as_ref()
                .map_err(Clone::clone)?;
            prepare_render_with_mask_resolver(
                raw,
                adjustments,
                &develop_options,
                photo.denoise_strength,
                &mut |frame, ctx, adjustments, strength| {
                    let mut quota = photo.mask_quota.lock().map_err(|_| {
                        redlnx_render::RenderError::Pipeline(
                            "mask export GPU quota lock poisoned".into(),
                        )
                    })?;
                    super::mask_producer::resolve_export_masks(
                        super::mask_producer::ExportMaskSource {
                            photo: raw,
                            placement,
                            store,
                            restore_collateral: true,
                            owner: None,
                            fingerprint_cache: Some(fingerprint),
                        },
                        frame,
                        ctx,
                        adjustments,
                        strength,
                        &mut quota,
                        redlnx_app::plugins::cancelled,
                    )
                    .map_err(redlnx_render::RenderError::Pipeline)
                },
            )
        } else {
            match photo.denoise_strength {
                Some(strength) => {
                    prepare_render_with_denoise(raw, adjustments, &develop_options, strength)
                }
                None => prepare_render(raw, adjustments, &develop_options),
            }
        }
        .map(|prepared| CachedDevelopMaster { prepared })
        .map_err(|error| error.to_string());
        if let Ok(master) = &prepared {
            redlnx_common::trace_event!(
                "export_master",
                "raw={} decode_us={} develop_us={} prepare_ms={}",
                raw.display(),
                master.prepared.decode_us,
                master.prepared.develop_us,
                started.elapsed().as_millis()
            );
        }
        cache.values.insert(key.clone(), prepared);
    }
    match cache.values.get(&key).expect("develop master cached") {
        Ok(master) => Ok(&master.prepared),
        Err(error) => Err(error.clone()),
    }
}

pub(super) fn target_encode_options(
    prepared: &PreparedRender,
    requested: &RenderOptions,
) -> RenderOptions {
    let mut options = requested.clone();
    if options.metadata.is_none() {
        options.metadata = prepared.options.metadata.clone();
    }
    options
}

pub(super) fn encode_master_branch_with_plugins(
    master: &LinearImage,
    output: &Path,
    options: &RenderOptions,
    plugins: &[redlnx_common::plugins::PluginSelection],
    progress: &(dyn Fn(redlnx_engine::plugins::PluginProgress) + Send + Sync),
) -> Result<(), String> {
    if plugins.is_empty() {
        redlnx_render::encode_watermarked(master, output, options)
            .map_err(|error| error.to_string())?;
    } else {
        redlnx_app::plugins::export::encode(master, output, options, plugins, progress)?;
    }
    Ok(())
}
