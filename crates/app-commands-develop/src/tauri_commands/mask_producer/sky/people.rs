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

use super::super::admission::MaskJob;
use super::super::input::SubjectInput;
use super::super::models::load_rvm;
use super::super::subject;
use redlnx_engine::raster_store::RasterStore;
use redlnx_render::operators::masks_semantic::SemanticMaskKind;

/// The light matting's people and the subject model's matte that took them
/// out of the sky, both in the sensor frame.
pub(crate) struct PeopleBySky {
    pub(crate) people: std::sync::Arc<redlnx_engine::raster_store::RasterEntry>,
    pub(crate) subject: std::sync::Arc<redlnx_engine::raster_store::RasterEntry>,
}

/// The people in front of the sky bound in `store`, taken out of it: the
/// light matting (RVM) finds them, the subject model's matte draws them,
/// hair included. Nothing without RVM installed or with nobody by the sky;
/// else the two rasters it read.
pub(in super::super) fn take_people_out_of_sky(
    base_image: &SubjectInput,
    orientation: u16,
    store: &RasterStore,
    job: &mut MaskJob<'_>,
    is_cancelled: impl Fn() -> bool,
) -> Result<Option<PeopleBySky>, String> {
    let Some((_, sky)) = store.kind_binding(SemanticMaskKind::Sky) else {
        return Ok(None);
    };
    let Some(resolved) = redlnx_app::runtime_setup::resolve_light_matting_model()
        .filter(|resolved| resolved.model == redlnx_app::runtime_setup::LightMattingModel::Rvm)
    else {
        return Ok(None);
    };
    let rgb = base_image.model_rgb();
    let found = RasterStore::new();
    // A device lost under the people pass: RVM reopens on the new device and
    // the pass runs once more.
    redlnx_common::resource_budget::retry_after_device_loss(|| {
        let light = load_rvm(&resolved.path, job.quota.onnx_cpu_threads())?;
        redlnx_engine::mask_producer::produce_subject_light_with_cancel(
            None::<&redlnx_ml::BirefnetSegmenter>,
            light.model.as_ref(),
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            orientation,
            &found,
            &is_cancelled,
        )
        .map(drop)
    })?;
    let (_, people) = found
        .kind_binding(SemanticMaskKind::Subject)
        .ok_or("the people raster is unavailable")?;
    if !redlnx_engine::mask_producer::people_by_sky(&sky, &people) {
        return Ok(None);
    }
    let matted = RasterStore::new();
    subject::run_subject_producer(base_image, orientation, &matted, job, true, &is_cancelled)?;
    let (_, subject) = matted
        .kind_binding(SemanticMaskKind::Subject)
        .ok_or("the subject raster is unavailable")?;
    let weights = redlnx_engine::mask_producer::sky_without_people(&sky, &people, &subject);
    let id = store.upload(
        sky.width,
        sky.height,
        redlnx_engine::mask_asset::quantize_u16(weights),
    );
    store.bind_kind(SemanticMaskKind::Sky, id);
    tracing::info!(
        target: "redlnx_app::mask_producer",
        "people in front of the sky taken out of it"
    );
    Ok(Some(PeopleBySky { people, subject }))
}
