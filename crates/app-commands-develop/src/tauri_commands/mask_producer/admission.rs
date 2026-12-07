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
// What a mask job holds while its models run: the Governor's grant, the masks
// part of the RAM, and the one table its host needs are estimated from. The
// device need of each Run is admitted by the ONNX session itself
// (`redlnx_common::resource_budget::need`).

use redlnx_app::runtime_setup::{ClickModel, MaskEngineTier};
use redlnx_common::resource_budget::{Part, Permit, ram};

use super::models::{
    AUTO_MASK_PLAN, AutoPlanInputs, MATTING_SEGMENTER_CACHE, MODNET_SEGMENTER_CACHE,
    RVM_SEGMENTER_CACHE, SKY_SEGMENTER_CACHE, auto_candidates,
};

/// Host bytes of one model step beyond its weights: the sRGB8 it reads per
/// pixel of the base, its tensors per pixel of the model's square input, and
/// the edge placed on the base after it. On-disk weights plus these known
/// buffers are a lower bound; ORT does not expose activation and arena peaks
/// before the first Run.
struct StepNeed {
    base_bytes_per_pixel: u64,
    tensor_side: u64,
    tensor_bytes_per_pixel: u64,
    edge_placement: bool,
}

const SUBJECT: StepNeed = StepNeed {
    base_bytes_per_pixel: 3,
    tensor_side: redlnx_ml::BIREFNET_INPUT_SIZE as u64,
    tensor_bytes_per_pixel: 3 * 4 + 4 * 4,
    edge_placement: true,
};
const SKY: StepNeed = StepNeed {
    base_bytes_per_pixel: 3,
    tensor_side: 768,
    tensor_bytes_per_pixel: 3 * 4 + 4,
    edge_placement: true,
};
const CLICK: StepNeed = StepNeed {
    base_bytes_per_pixel: 3,
    tensor_side: redlnx_ml::EFFICIENT_SAM_INPUT_SIZE as u64,
    tensor_bytes_per_pixel: 3 + 3 * 4 + 3 * 4 + 3 * 4,
    edge_placement: false,
};
/// Depth: the sRGB8 and the raster per pixel of its input, the patch-aligned
/// tensors per pixel of the model's square edge.
const DEPTH: StepNeed = StepNeed {
    base_bytes_per_pixel: 6,
    tensor_side: redlnx_ml::DEPTH_DEFAULT_MAX_DIMENSION as u64,
    tensor_bytes_per_pixel: 3 + 3 * 4 + 3 * 4,
    edge_placement: false,
};
/// A model input read from a base: the frame, the neutral tail's copy and the
/// sRGB8.
const INPUT_BYTES_PER_PIXEL: u64 = 27;
/// The export's second reference base can own camera RGB, working RGB and
/// corrected RGB of the source while its decoded frame and develop grant
/// remain live.
const EXPORT_SOURCE_BYTES_PER_PIXEL: u64 = 24;
/// The face detector's load, in the ONNX part, per byte of its file.
const FACE_DETECTOR_LOAD_PER_FILE_BYTE: u64 = 8;
/// The sky's edge matte per pixel of the sky raster: its solid set, the
/// summed-area table and the two window counts, the trimap, the tiles'
/// accumulated alpha and weight, and the matte.
const SKY_EDGE_BYTES_PER_PIXEL: u64 = 1 + 4 + 2 * 4 + 4 + 2 * 4 + 4;

impl StepNeed {
    fn bytes(&self, width: u32, height: u32) -> u64 {
        let base_pixels = u64::from(width).saturating_mul(u64::from(height));
        let edge = if self.edge_placement {
            redlnx_engine::mask_producer::edge_placement_peak_bytes(width, height)
        } else {
            0
        };
        base_pixels
            .saturating_mul(self.base_bytes_per_pixel)
            .saturating_add(
                self.tensor_side
                    .pow(2)
                    .saturating_mul(self.tensor_bytes_per_pixel),
            )
            .saturating_add(edge)
    }
}

pub(crate) fn model_file_bytes(path: Option<&std::path::Path>) -> u64 {
    path.and_then(|path| std::fs::metadata(path).ok())
        .map_or(0, |metadata| metadata.len())
}

fn model_pair_bytes(coarse: Option<&std::path::Path>, refinement: Option<&std::path::Path>) -> u64 {
    model_file_bytes(coarse).saturating_add(if coarse == refinement {
        0
    } else {
        model_file_bytes(refinement)
    })
}

/// Host bytes a model input read at `long_side` from a `width` x `height` base
/// holds at most.
pub(crate) fn model_input_bytes(width: u32, height: u32, long_side: u32) -> u64 {
    let scale = (f64::from(long_side) / f64::from(width.max(height).max(1))).min(1.0);
    let pixels = (f64::from(width) * scale).round() * (f64::from(height) * scale).round();
    (pixels as u64).saturating_mul(INPUT_BYTES_PER_PIXEL)
}

pub(super) fn estimated_subject_new_bytes(width: u32, height: u32, tier: MaskEngineTier) -> u64 {
    let model_bytes = match tier {
        MaskEngineTier::Auto => {
            let inputs = AutoPlanInputs::resolve();
            if AUTO_MASK_PLAN
                .get()
                .is_some_and(|cache| cache.is_loaded_for(&inputs))
            {
                0
            } else {
                auto_candidates(&inputs.chain, inputs.general, inputs.lite, inputs.quality)
                    .iter()
                    .map(|candidate| {
                        model_pair_bytes(
                            candidate.coarse.as_deref(),
                            candidate.refinement.as_deref(),
                        )
                    })
                    .max()
                    .unwrap_or(0)
            }
        }
        MaskEngineTier::Light => {
            let coarse = estimated_explicit_coarse_bytes();
            if let Some(light) = redlnx_app::runtime_setup::resolve_light_matting_model() {
                let loaded = match light.model {
                    redlnx_app::runtime_setup::LightMattingModel::Rvm => RVM_SEGMENTER_CACHE
                        .get()
                        .is_some_and(|cache| cache.is_loaded_for(&light.path)),
                    redlnx_app::runtime_setup::LightMattingModel::Modnet => MODNET_SEGMENTER_CACHE
                        .get()
                        .is_some_and(|cache| cache.is_loaded_for(&light.path)),
                };
                coarse.saturating_add(if loaded {
                    0
                } else {
                    model_file_bytes(Some(&light.path))
                })
            } else {
                coarse.saturating_add(estimated_quality_refinement_bytes())
            }
        }
        MaskEngineTier::Quality => {
            estimated_explicit_coarse_bytes().saturating_add(estimated_quality_refinement_bytes())
        }
    };
    model_bytes.saturating_add(SUBJECT.bytes(width, height))
}

fn estimated_explicit_coarse_bytes() -> u64 {
    let Some(path) = redlnx_app::runtime_setup::resolve_birefnet_model_path() else {
        return 0;
    };
    if redlnx_app::auto_crop::subject_model_is_loaded_for(&path) {
        0
    } else {
        model_file_bytes(Some(&path))
    }
}

fn estimated_quality_refinement_bytes() -> u64 {
    let Some(resolved) = redlnx_app::runtime_setup::resolve_matting_model_path() else {
        return 0;
    };
    let key = (resolved.path.clone(), resolved.apply_sigmoid);
    if MATTING_SEGMENTER_CACHE
        .get()
        .is_some_and(|cache| cache.is_loaded_for(&key))
    {
        0
    } else {
        model_file_bytes(Some(&resolved.path))
    }
}

pub(super) fn estimated_sky_new_bytes(
    width: u32,
    height: u32,
    model_path: &std::path::Path,
) -> u64 {
    let model_bytes = if SKY_SEGMENTER_CACHE
        .get()
        .is_some_and(redlnx_ml::ModelLoadCache::is_loaded)
    {
        0
    } else {
        model_file_bytes(Some(model_path))
    };
    model_bytes.saturating_add(SKY.bytes(width, height))
}

/// Host bytes of the sky's edge matte over a `width` x `height` sky: its
/// buffers and the model it loads for the pass.
pub(super) fn estimated_sky_edge_bytes(width: u32, height: u32, model: &std::path::Path) -> u64 {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(SKY_EDGE_BYTES_PER_PIXEL)
        .saturating_add(model_file_bytes(Some(model)))
}

pub(crate) fn estimated_click_new_bytes(width: u32, height: u32, model: &ClickModel) -> u64 {
    let model_bytes = if crate::tauri_commands::sam_select::click_model_loaded(model) {
        0
    } else {
        match model {
            ClickModel::Zim { encoder, decoder } => {
                model_file_bytes(Some(encoder)).saturating_add(model_file_bytes(Some(decoder)))
            }
            ClickModel::EfficientSam(path) => model_file_bytes(Some(path)),
        }
    };
    model_bytes.saturating_add(CLICK.bytes(width, height))
}

fn estimated_depth_new_bytes(width: u32, height: u32, model_path: &std::path::Path) -> u64 {
    let model_bytes = if crate::tauri_commands::depth_map::estimator_loaded() {
        0
    } else {
        model_file_bytes(Some(model_path))
    };
    model_bytes.saturating_add(DEPTH.bytes(width, height))
}

/// The face detector's need while it loads, in the ONNX part.
pub(crate) fn face_detector_load_bytes(path: &std::path::Path) -> Result<u64, String> {
    std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len()
        .checked_mul(FACE_DETECTOR_LOAD_PER_FILE_BYTE)
        .ok_or_else(|| "face detector memory forecast overflow".to_string())
}

/// What the export reserves before its mask producers run on its decoded
/// `width` x `height` frame: a second base at the placement side and the
/// models the missing families need.
pub(super) fn export_forecast_bytes(
    (width, height): (usize, usize),
    subject: bool,
    sky: bool,
    depth: bool,
    objects: bool,
) -> Result<u64, String> {
    let long_side = u64::from(redlnx_render::operators::masks_edge::PLACEMENT_LONG_SIDE);
    let source_pixels = (width as u64).saturating_mul(height as u64);
    let longest = width.max(height).max(1) as u64;
    let preview_width = (width as u64)
        .saturating_mul(long_side)
        .div_ceil(longest)
        .min(width as u64) as u32;
    let preview_height = (height as u64)
        .saturating_mul(long_side)
        .div_ceil(longest)
        .min(height as u64) as u32;
    let preview_pixels = u64::from(preview_width).saturating_mul(u64::from(preview_height));
    let base_bytes = source_pixels
        .saturating_mul(EXPORT_SOURCE_BYTES_PER_PIXEL)
        .saturating_add(preview_pixels.saturating_mul(INPUT_BYTES_PER_PIXEL));
    let tier = redlnx_app::runtime_setup::resolve_mask_engine_tier();
    let mut model_bytes = 0_u64;
    if subject {
        model_bytes = model_bytes.saturating_add(estimated_subject_new_bytes(
            preview_width,
            preview_height,
            tier,
        ));
    }
    if sky {
        let path = redlnx_app::runtime_setup::resolve_sky_mask_model_path()
            .ok_or("Sky model not found for export")?;
        model_bytes = model_bytes.saturating_add(estimated_sky_new_bytes(
            preview_width,
            preview_height,
            &path,
        ));
        if let Some(edge) = redlnx_app::runtime_setup::resolve_sky_edge_model_path() {
            model_bytes = model_bytes.saturating_add(estimated_sky_edge_bytes(
                preview_width,
                preview_height,
                &edge,
            ));
        }
    }
    if depth {
        let path = redlnx_app::runtime_setup::resolve_depth_model_path()
            .ok_or("Depth model not found for export")?;
        model_bytes = model_bytes.saturating_add(estimated_depth_new_bytes(
            preview_width,
            preview_height,
            &path,
        ));
    }
    if objects && let Some(model) = redlnx_app::runtime_setup::resolve_click_model() {
        model_bytes = model_bytes.saturating_add(estimated_click_new_bytes(
            preview_width,
            preview_height,
            &model,
        ));
    }
    Ok(base_bytes.saturating_add(model_bytes))
}

/// Wait for a mask job's declared host need in the RAM masks part. `None` =
/// aborted while waiting.
pub(crate) fn admit_mask_memory(
    estimated_peak_bytes: u64,
    should_abort: impl Fn() -> bool,
) -> Option<Permit> {
    ram(Part::Masks).acquire(estimated_peak_bytes, should_abort)
}

/// The host peak of a model input read at `long_side` from a `width` x
/// `height` base ([`model_input_bytes`]), for the readers whose model need
/// does not count their input.
pub(crate) fn admit_input(
    width: u32,
    height: u32,
    long_side: u32,
    should_abort: impl Fn() -> bool,
) -> Option<Permit> {
    admit_mask_memory(model_input_bytes(width, height, long_side), should_abort)
}

/// A mask job under the Governor's grant: the device token it holds or hands
/// back, and how its model steps hold the masks part of the RAM. Each step
/// waits for its own share, unless the job reserved its whole forecast before
/// the first (the export), which a step then never waits for again.
pub(crate) struct MaskJob<'q> {
    pub(crate) quota: &'q mut redlnx_app::governor::Quota,
    reserved: bool,
    _forecast: Option<Permit>,
}

impl<'q> MaskJob<'q> {
    pub(crate) fn stepwise(quota: &'q mut redlnx_app::governor::Quota) -> Self {
        Self {
            quota,
            reserved: false,
            _forecast: None,
        }
    }

    /// The job holding `forecast` for every step it runs.
    pub(super) fn with_forecast(
        quota: &'q mut redlnx_app::governor::Quota,
        forecast: Option<Permit>,
    ) -> Self {
        Self {
            quota,
            reserved: true,
            _forecast: forecast,
        }
    }

    pub(crate) fn admits_steps(&self) -> bool {
        !self.reserved
    }

    /// The masks part's share of one model step: `None` where the job holds
    /// its forecast, else waited for; `cancelled` when the wait was aborted.
    pub(crate) fn admit(
        &self,
        estimate: impl FnOnce() -> u64,
        should_abort: impl Fn() -> bool,
        cancelled: &str,
    ) -> Result<Option<Permit>, String> {
        if self.reserved {
            return Ok(None);
        }
        admit_mask_memory(estimate(), should_abort)
            .map(Some)
            .ok_or_else(|| cancelled.to_string())
    }

    /// The masks part's estimate of a depth step on a `width` x `height`
    /// input (the [`DEPTH`] row), which the depth producer admits through its
    /// job and the export holds in its forecast.
    pub(crate) fn depth_estimate(width: u32, height: u32, model_path: &std::path::Path) -> u64 {
        estimated_depth_new_bytes(width, height, model_path)
    }
}
