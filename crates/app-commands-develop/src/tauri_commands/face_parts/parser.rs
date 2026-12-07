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

use redlnx_engine::face_parts::FaceParseCache;

use super::FacePartSelection;
use super::geometry::with_person_reference;
use super::models::{PARSED_FACES, PARSER, detector, face_parts_cache};
use redlnx_common::PeopleMaskOptions;
use redlnx_engine::raster_store::RasterStore;
use redlnx_ml::FaceParser;

/// Detect faces, and with a request parse the chosen ones and bind the
/// selection to the request's mask id in `staging`. A device lost under the
/// models reopens their sessions on the new device and runs once more.
pub(crate) fn detect_and_parse_faces(
    rgb: &image::RgbImage,
    request: Option<(&PeopleMaskOptions, String)>,
    edges: redlnx_engine::face_parts::FacePartEdges<'_>,
    device: &str,
    exif_orientation: u16,
    staging: &RasterStore,
    is_cancelled: &impl Fn() -> bool,
) -> Result<FacePartSelection, String> {
    redlnx_common::resource_budget::retry_after_device_loss(|| {
        detect_and_parse_faces_once(
            rgb,
            request.clone(),
            edges,
            device,
            exif_orientation,
            staging,
            is_cancelled,
        )
    })
}

fn detect_and_parse_faces_once(
    rgb: &image::RgbImage,
    request: Option<(&PeopleMaskOptions, String)>,
    edges: redlnx_engine::face_parts::FacePartEdges<'_>,
    device: &str,
    exif_orientation: u16,
    staging: &RasterStore,
    is_cancelled: &impl Fn() -> bool,
) -> Result<FacePartSelection, String> {
    let detector = detector()?;
    let oriented = redlnx_render::operators::orientation::display_dimensions(
        rgb.width(),
        rgb.height(),
        exif_orientation,
    );
    let mut response = FacePartSelection {
        mask_id: None,
        options: None,
        raster_id: None,
        photo_path: String::new(),
        session_id: 0,
        mask_owner: None,
        // The upright frame the boxes are measured in.
        width: oriented.0,
        height: oriented.1,
        coverage: 0.0,
        candidates: Vec::new(),
        display_boxes: Vec::new(),
        provider: detector.model.execution_provider().to_string(),
        inference_ms: 0,
    };
    if let Some((options, id)) = request {
        let path = redlnx_app::runtime_setup::resolve_face_parser_model_path()
            .ok_or("face parser model is missing; install Face parts in Settings")?;
        let key = (path.clone(), device.to_string());
        let parser = PARSER.get_or_init(face_parts_cache).get_or_load(key, || {
            FaceParser::load(&path).map_err(|error| error.to_string())
        })?;
        // The published parser's global pools come out wrong on WebGPU.
        if path.file_name().and_then(|name| name.to_str())
            == Some(redlnx_app::runtime_setup::LEGACY_FACE_PARSER_MODEL_FILE)
            && parser.model.provider() == "Vulkan"
        {
            return Err(
                "this face parser draws wrong parts on Vulkan; download Face parts again in Settings"
                    .into(),
            );
        }
        let source = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::hash::DefaultHasher::new();
            rgb.as_raw().hash(&mut hasher);
            format!(
                "{device}|{}x{}|{exif_orientation}|{:016x}",
                rgb.width(),
                rgb.height(),
                hasher.finish()
            )
        };
        let mut parsed = PARSED_FACES
            .lock()
            .map_err(|_| "face parse cache lock poisoned")?;
        let cache = parsed.get_or_insert_with(FaceParseCache::default);
        cache.bind(&source);
        let produced = redlnx_engine::face_parts::produce_face_parts_cached(
            &detector.model,
            &parser.model,
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            exif_orientation,
            options,
            is_cancelled,
            cache,
            edges,
        )?;
        drop(parsed);
        if is_cancelled() {
            return Err("mask request belongs to a closed edit session".into());
        }
        response.coverage = produced
            .map
            .weights
            .iter()
            .filter(|weight| **weight > 0.5)
            .count() as f32
            / produced.map.weights.len().max(1) as f32;
        response.options = Some(with_person_reference(options, &produced.candidates));
        response.candidates = produced.candidates;
        response.provider = parser.model.provider();
        response.inference_ms = produced.inference_ms;
        let raster = staging.upload(
            produced.map.width,
            produced.map.height,
            produced.map.weights,
        );
        staging.set_producer(
            &raster,
            &redlnx_app::mask_selection::producer_identity(
                redlnx_app::mask_selection::ProducerFamily::Parts,
            ),
        );
        staging.bind_mask(&id, raster.clone());
        response.raster_id = Some(raster.as_str().to_string());
        response.mask_id = Some(id);
    } else {
        let started = std::time::Instant::now();
        response.candidates = redlnx_engine::face_parts::detect_face_candidates(
            &detector.model,
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            exif_orientation,
            0.7,
        )?;
        response.inference_ms = started.elapsed().as_millis() as u64;
    }
    Ok(response)
}
