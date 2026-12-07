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

use super::ProducedSkyMask;
use crate::mask_orientation::{to_sensor_frame, upright_rgb};
use crate::raster_store::RasterStore;
use redlnx_ml::UpernetSkySegmenter;

/// Run UperNet on one photo's preview RGB and bind the sky and each landscape
/// plane of `wanted` as the photo's editorial layer of that kind, its edges
/// placed on `frame`, the scene-linear frame `rgb` renders. Placing a plane
/// no mask reads is most of the producer's time, so the others are left out:
/// a mask that asks for one later runs the producer for it. `rgb` and `frame`
/// are in the sensor frame; the model sees them turned upright by
/// `orientation` (EXIF). Ground selection needs no second raster: the SkyMask
/// type owns an `invert` control the resolver applies on top of the weight
/// map.
#[allow(clippy::too_many_arguments)] // the producer seam: model, image, orientation, frame, store, kinds
pub fn produce_sky(
    segmenter: &UpernetSkySegmenter,
    rgb: &[u8],
    width: u32,
    height: u32,
    orientation: u16,
    frame: &redlnx_render::LinearImage,
    store: &RasterStore,
    wanted: &[redlnx_render::operators::masks_semantic::SemanticMaskKind],
) -> Result<ProducedSkyMask, String> {
    use redlnx_render::operators::masks_semantic::{RasterRef, SemanticMaskKind};

    let t_infer = std::time::Instant::now();
    let upright = upright_rgb(rgb, width, height, orientation);
    let mut maps = segmenter
        .predict_landscape(&upright.bytes, upright.width, upright.height)
        .map_err(|e| format!("UperNet sky inference failed: {e}"))?;
    drop(upright);
    // The sky first, as `predict_landscape` returns it, then the wanted planes.
    let mut index = 0;
    maps.retain(|(region, _)| {
        let keep = index == 0 || wanted.contains(&SemanticMaskKind::landscape(*region));
        index += 1;
        keep
    });
    for (_, map) in &mut maps {
        to_sensor_frame(
            &mut map.weights,
            &mut map.width,
            &mut map.height,
            orientation,
        );
    }
    let inference_ms = t_infer.elapsed().as_millis() as u64;

    let sky_map = &maps[0].1;
    let over_half = sky_map.weights.iter().filter(|w| **w > 0.5).count();
    let sky_coverage = over_half as f32 / sky_map.weights.len().max(1) as f32;

    let t_refine = std::time::Instant::now();
    let guide =
        crate::mask_edge_refine::EdgeGuide::new(frame).ok_or("the sky guide frame is empty")?;
    let (raster_width, raster_height) = guide.size();
    // A plane that selects nothing has no edge to place.
    let edged: Vec<bool> = maps
        .iter()
        .map(|(_, map)| map.weights.iter().any(|weight| *weight > 0.5))
        .collect();
    let mut refined = guide
        .refine(
            &maps
                .iter()
                .zip(&edged)
                .filter(|(_, edged)| **edged)
                .map(|((_, map), _)| RasterRef {
                    width: map.width,
                    height: map.height,
                    weights: &map.weights,
                })
                .collect::<Vec<_>>(),
        )
        .into_iter();
    let refine_ms = t_refine.elapsed().as_millis() as u64;
    let t_upload = std::time::Instant::now();
    let mut kinds = Vec::with_capacity(maps.len());
    let mut sky = None;
    for ((region, map), edged) in maps.into_iter().zip(edged) {
        let kind = SemanticMaskKind::landscape(region);
        // On the 16-bit grid of the collateral asset before the upload, as
        // every semantic raster (see `mask_asset`).
        let id = match edged.then(|| refined.next()).flatten() {
            Some(weights) => store.upload(
                raster_width,
                raster_height,
                crate::mask_asset::quantize_u16(weights),
            ),
            None => store.upload(
                map.width,
                map.height,
                crate::mask_asset::quantize_u16(map.weights),
            ),
        };
        store.bind_kind(kind, id.clone());
        sky.get_or_insert(id);
        kinds.push(kind);
    }
    let upload_ms = t_upload.elapsed().as_millis() as u64;

    Ok(ProducedSkyMask {
        sky: sky.expect("predict_landscape returns the sky first"),
        kinds,
        raster_width,
        raster_height,
        sky_coverage,
        inference_ms,
        refine_ms,
        upload_ms,
    })
}

/// Whether `sky` has an edge for [`produce_sky_edge`] to matte: solid sky
/// (0.5 and up) and not. Read before its model is loaded.
pub fn sky_has_edge(sky: &crate::raster_store::RasterEntry) -> bool {
    sky.weights.iter().any(|weight| *weight >= 0.5)
        && sky.weights.iter().any(|weight| *weight < 0.5)
}

/// The sky with its edge matted by ViTMatte-B away from the leaves
/// (`mask_matte::matte_sky_edge`), bound as SkyEdge in `store`: the Sky mask
/// draws it with the snap and the leaves' band. `sky` and `vegetation` are
/// the bound planes, `rgb` the base they were placed on, all in the sensor
/// frame at its size; a vegetation plane of another size (one that selected
/// nothing) keeps no band from the matte. `None` for a frame smaller than
/// one tile, a sky of another size or one with no edge to matte.
pub fn produce_sky_edge(
    refiner: &redlnx_ml::VitMatteRefiner,
    rgb: &[u8],
    (width, height): (u32, u32),
    sky: &crate::raster_store::RasterEntry,
    vegetation: Option<&crate::raster_store::RasterEntry>,
    store: &RasterStore,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<usize>, String> {
    use redlnx_render::operators::masks_semantic::SemanticMaskKind;

    if (sky.width, sky.height) != (width, height) {
        return Ok(None);
    }
    let started = std::time::Instant::now();
    let Some((weights, tiles)) = crate::mask_matte::matte_sky_edge(
        refiner,
        rgb,
        width as usize,
        height as usize,
        &sky.weights,
        vegetation
            .filter(|plane| (plane.width, plane.height) == (width, height))
            .map(|plane| plane.weights.as_slice()),
        between_tiles,
    )?
    else {
        return Ok(None);
    };
    redlnx_common::trace_event!(
        "sky_edge_matted",
        "tiles={} inference_ms={} provider={}",
        tiles,
        started.elapsed().as_millis() as u64,
        redlnx_common::trace::quoted(&(refiner.execution_provider()).to_string())
    );
    // A sky with no edge to matte keeps its own.
    if tiles == 0 {
        return Ok(None);
    }
    let id = store.upload(width, height, crate::mask_asset::quantize_u16(weights));
    store.bind_kind(SemanticMaskKind::SkyEdge, id);
    Ok(Some(tiles))
}
