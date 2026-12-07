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

use super::super::admission::{MaskJob, admit_mask_memory, estimated_subject_new_bytes};
use super::super::commit::is_subject_draft;
use super::super::input::SubjectInput;
use super::super::models::{AutoMaskPlan, release_subject_models_for_tier, resolve_auto_mask_plan};
use redlnx_engine::mask_producer::SUBJECT_PRODUCER_CANCELLED;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;

/// `frame`, the scene-linear base `rgb` was drawn from, places a single
/// BiRefNet's edge on the photo's own edges; the matting keeps its own.
pub(super) fn run_auto_subject_producer(
    plan: &AutoMaskPlan,
    rgb: &image::RgbImage,
    orientation: u16,
    frame: Option<&redlnx_render::LinearImage>,
    store: &RasterStore,
    is_cancelled: impl Fn() -> bool,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    if is_cancelled() {
        return Err(SUBJECT_PRODUCER_CANCELLED.to_string());
    }
    let (width, height) = (rgb.width(), rgb.height());
    match (&plan.coarse, &plan.refinement) {
        (Some(coarse), Some(matting)) => {
            redlnx_engine::mask_producer::produce_subject_refined_with_cancel(
                coarse,
                matting,
                rgb.as_raw(),
                width,
                height,
                orientation,
                store,
                is_cancelled,
            )
        }
        (None, Some(matting)) => redlnx_engine::mask_producer::produce_subject_background(
            matting,
            rgb.as_raw(),
            width,
            height,
            orientation,
            store,
        ),
        (Some(coarse), None) => redlnx_engine::mask_producer::produce_subject_placed(
            coarse,
            rgb.as_raw(),
            width,
            height,
            orientation,
            frame,
            store,
        ),
        (None, None) => Err("no coarse model in auto plan".to_string()),
    }
}

/// The Subject's matting of `base_image` (sensor frame), for the hair a
/// face-part selection continues past its face crop: the one `session`
/// already holds, else the Auto plan's producer run once into `staging`
/// (Subject and Background bound there for the caller to commit). `None`
/// when it draws nothing.
pub(crate) fn subject_matting(
    session: &RasterStore,
    staging: &RasterStore,
    base_image: &SubjectInput,
    orientation: u16,
    job: &MaskJob<'_>,
    is_cancelled: impl Fn() -> bool,
) -> Result<Option<std::sync::Arc<redlnx_engine::raster_store::RasterEntry>>, String> {
    if let Some((_, entry)) = session
        .kind_binding(SemanticMaskKind::Subject)
        .filter(|_| !is_subject_draft(session))
    {
        return Ok(Some(entry));
    }
    let tier = redlnx_app::runtime_setup::MaskEngineTier::Auto;
    let _memory = job.admit(
        || estimated_subject_new_bytes(base_image.width, base_image.height, tier),
        &is_cancelled,
        SUBJECT_PRODUCER_CANCELLED,
    )?;
    let threads = redlnx_ml::current_cpu_thread_limit().unwrap_or(1);
    let plan = resolve_auto_mask_plan(threads)?;
    run_auto_subject_producer(
        &plan.model,
        base_image.model_rgb(),
        orientation,
        Some(base_image),
        staging,
        is_cancelled,
    )?;
    Ok(staging
        .kind_binding(SemanticMaskKind::Subject)
        .map(|(_, entry)| entry))
}

/// The kinds a selection draw left in `staging` beside its exact raster: the
/// Subject and Background its hair produced, committed with it so the next
/// draw and the Subject mask reuse them.
pub(crate) fn produced_subject_kinds(staging: &RasterStore) -> Vec<SemanticMaskKind> {
    [SemanticMaskKind::Subject, SemanticMaskKind::Background]
        .into_iter()
        .filter(|kind| staging.kind_binding(*kind).is_some())
        .collect()
}

/// The headless smoke exercises the same probed plan and production compositor.
/// Its exported JPEG is already display-referred sRGB8; Develop instead passes
/// its linear base through `neutral_model_input_srgb8` before this runner.
pub fn smoke_auto_subject_mask(
    rgb: &image::RgbImage,
    store: &RasterStore,
) -> Result<(redlnx_engine::mask_producer::ProducedSubjectMasks, String), String> {
    let estimate = estimated_subject_new_bytes(
        rgb.width(),
        rgb.height(),
        redlnx_app::runtime_setup::MaskEngineTier::Auto,
    );
    release_subject_models_for_tier(redlnx_app::runtime_setup::MaskEngineTier::Auto);
    let _memory = admit_mask_memory(estimate, || false).ok_or("mask smoke admission cancelled")?;
    let plan = resolve_auto_mask_plan(redlnx_ml::physical_cpu_threads())?;
    let produced = run_auto_subject_producer(&plan.model, rgb, 1, None, store, || false)?;
    let coarse = plan
        .model
        .coarse
        .as_ref()
        .map(|model| model.execution_provider());
    let refinement = plan
        .model
        .refinement
        .as_ref()
        .map(|model| model.execution_provider());
    let registry: Vec<String> = redlnx_ml::provider_registry_snapshot()
        .into_iter()
        .filter(|(consumer, _)| consumer.starts_with("mask_"))
        .map(|(consumer, provider)| format!("{consumer}={provider}"))
        .collect();
    Ok((
        produced,
        format!(
            "{} (coarse: {}; refinement: {}; registry: {})",
            plan.model.tier,
            coarse.as_deref().unwrap_or("none"),
            refinement.as_deref().unwrap_or("none"),
            registry.join(",")
        ),
    ))
}

/// The model was validated on display-referred RGB: run the neutral develop
/// tail (`preview::neutral_model_input_srgb8` — no user grade, no monitor CM)
/// and hand the model its sRGB8. A bare OETF on the scene-linear Rec.2020 base
/// would be neither the right primaries nor the tonal response the model was
/// qualified on. The base is un-oriented, and so is the raster — masks apply
/// before orientation in the render chain; the model alone sees it upright.
/// `place_edge` places a single BiRefNet's edge on the base's own edges; the
/// matting keeps its own.
pub(super) fn run_foreground_producer<S: redlnx_ml::ForegroundSegmenter>(
    segmenter: &S,
    base_image: &SubjectInput,
    orientation: u16,
    place_edge: bool,
    store: &RasterStore,
) -> Result<redlnx_engine::mask_producer::ProducedSubjectMasks, String> {
    let rgb = base_image.model_rgb();
    let (width, height) = (rgb.width(), rgb.height());
    redlnx_engine::mask_producer::produce_subject_placed(
        segmenter,
        rgb.as_raw(),
        width,
        height,
        orientation,
        place_edge.then_some(base_image),
        store,
    )
}
