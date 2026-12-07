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

use super::ProducedSubjectMasks;
use super::binding::bind_subject_from_map;
use super::people::{PEOPLE_EDGE, PEOPLE_REACH, PEOPLE_SUBJECT_REACH, SUBJECT_INSIDE};
use super::planes::{resampled_to, within};
use crate::raster_store::RasterStore;
use redlnx_ml::ForegroundMap;

/// The subject's edge matted at the photo's own size by BiRefNet HR-matting
/// on 1024 tiles over its band, bound as Subject and Background in `store`
/// at that size, on the 16-bit grid of their collateral asset. `subject` is
/// the bound subject raster (any size) and `rgb` the base at the photo's
/// size, both in the sensor frame. `None` for a frame smaller than one tile.
pub fn produce_subject_hr_band(
    segmenter: &redlnx_ml::BirefnetSegmenter,
    rgb: &[u8],
    (width, height): (u32, u32),
    subject: &crate::raster_store::RasterEntry,
    store: &RasterStore,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<ProducedSubjectMasks>, String> {
    use redlnx_render::operators::masks_semantic::SemanticMaskKind;

    let started = std::time::Instant::now();
    let Some(band) = hr_band(segmenter, rgb, (width, height), subject, between_tiles)? else {
        return Ok(None);
    };
    let inference_ms = started.elapsed().as_millis() as u64;
    redlnx_common::trace_event!(
        "subject_edge_band_matted",
        "tiles={} unrecognized={} inference_ms={} width={} height={} provider={}",
        band.tiles,
        band.unrecognized,
        inference_ms,
        width,
        height,
        redlnx_common::trace::quoted(&(segmenter.execution_provider()).to_string())
    );
    // On the 16-bit grid, Background included, so the collateral keeps both
    // as 16-bit PNG and reopens them bit for bit.
    let weights = crate::mask_asset::quantize_u16(band.matted);
    let background = crate::mask_asset::quantize_u16(weights.iter().map(|w| 1.0 - w).collect());
    let over_half = weights.iter().filter(|w| **w > 0.5).count();
    let subject_coverage = over_half as f32 / weights.len().max(1) as f32;
    let started = std::time::Instant::now();
    let subject = store.upload(width, height, weights);
    let background = store.upload(width, height, background);
    store.bind_kind(SemanticMaskKind::Subject, subject.clone());
    store.bind_kind(SemanticMaskKind::Background, background.clone());
    Ok(Some(ProducedSubjectMasks {
        subject,
        background,
        raster_width: width,
        raster_height: height,
        subject_coverage,
        inference_ms,
        upload_ms: started.elapsed().as_millis() as u64,
    }))
}

/// BiRefNet HR-matting on 1024 tiles at 1:1 over the band of `subject` (any
/// size) on `rgb` at the photo's size.
fn hr_band(
    segmenter: &redlnx_ml::BirefnetSegmenter,
    rgb: &[u8],
    (width, height): (u32, u32),
    subject: &crate::raster_store::RasterEntry,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<crate::mask_matte::BandMatte>, String> {
    crate::mask_matte::matte_band_tiles(
        &mut |tile, side| {
            segmenter
                .predict_foreground(tile, side, side)
                .map(|map| map.weights)
                .map_err(|error| format!("HR matting inference failed: {error}"))
        },
        rgb,
        (width as usize, height as usize),
        &resampled_to(subject, width, height),
        1024,
        between_tiles,
    )
}

/// The people the hair matting draws by the `sky`, at the photo's own size,
/// bound as People in `store`: BiRefNet HR-matting over the band of
/// `subject`, the tiles that recognized it alone, within reach of the light
/// matting's `people` ([`super::people::PEOPLE_SUBJECT_REACH`], as [`crate::mask_producer::sky_without_people`]:
/// the matting alone also takes buildings and trees) and of the
/// sky ([`super::people::PEOPLE_REACH`]). `subject`, `people` and `sky` are bound rasters of
/// any size, `rgb` the base at the photo's size, all in the sensor frame.
/// `None` where the matting draws none of them.
#[allow(clippy::too_many_arguments)]
pub fn produce_people_by_sky(
    segmenter: &redlnx_ml::BirefnetSegmenter,
    rgb: &[u8],
    (width, height): (u32, u32),
    subject: &crate::raster_store::RasterEntry,
    people: &crate::raster_store::RasterEntry,
    sky: &crate::raster_store::RasterEntry,
    store: &RasterStore,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<usize>, String> {
    let started = std::time::Instant::now();
    let Some(band) = hr_band(segmenter, rgb, (width, height), subject, between_tiles)? else {
        return Ok(None);
    };
    bind_people_by_sky(
        &band.recognized,
        (width, height),
        (subject, people, sky),
        store,
        PeopleMatte {
            started,
            tiles: band.tiles,
            unrecognized: band.unrecognized,
            provider: &segmenter.execution_provider(),
        },
    )
}

/// [`produce_people_by_sky`] where the hair matting does not fit and ViTMatte
/// draws the subject's edge (ViTMatte-S on a Radeon 780M): the edge by the sky
/// is ViTMatte's on the subject's band at the photo's own size, 512 tiles.
#[allow(clippy::too_many_arguments)]
pub fn produce_people_by_sky_matted(
    refiner: &redlnx_ml::VitMatteRefiner,
    rgb: &[u8],
    (width, height): (u32, u32),
    subject: &crate::raster_store::RasterEntry,
    people: &crate::raster_store::RasterEntry,
    sky: &crate::raster_store::RasterEntry,
    store: &RasterStore,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<usize>, String> {
    let started = std::time::Instant::now();
    let Some((matted, tiles)) = crate::mask_matte::matte_band(
        refiner,
        rgb,
        width as usize,
        height as usize,
        &resampled_to(subject, width, height),
        between_tiles,
    )?
    else {
        return Ok(None);
    };
    bind_people_by_sky(
        &matted,
        (width, height),
        (subject, people, sky),
        store,
        PeopleMatte {
            started,
            tiles,
            unrecognized: 0,
            provider: &refiner.execution_provider(),
        },
    )
}

/// How the edge of the people by the sky was matted, for the log.
struct PeopleMatte<'a> {
    started: std::time::Instant,
    tiles: usize,
    unrecognized: usize,
    provider: &'a str,
}

/// The people by the sky drawn from `edge`, the matte of the subject's band
/// at the photo's size, and bound as People in `store`.
fn bind_people_by_sky(
    edge: &[f32],
    (width, height): (u32, u32),
    (subject, people, sky): (
        &crate::raster_store::RasterEntry,
        &crate::raster_store::RasterEntry,
        &crate::raster_store::RasterEntry,
    ),
    store: &RasterStore,
    matte: PeopleMatte<'_>,
) -> Result<Option<usize>, String> {
    use redlnx_render::operators::masks_semantic::SemanticMaskKind;

    // Where the people the light matting found stand by the sky, on the
    // sky's grid.
    let (sw, sh) = (sky.width as usize, sky.height as usize);
    let near_sky = within(&sky.weights, sw, sh, PEOPLE_REACH * sw.max(sh) as f32);
    let near_people = within(
        &resampled_to(people, sky.width, sky.height),
        sw,
        sh,
        PEOPLE_SUBJECT_REACH * sw.max(sh) as f32,
    );
    let (w, h) = (width as usize, height as usize);
    let (bw, bh) = (subject.width as usize, subject.height as usize);
    // The whole subject the people are, the matting's band only refining its
    // edge by the sky: the band alone leaves the person's inside out, and the
    // sky's edge then steps where the band ends, inside the head.
    let people: Vec<f32> = (0..w * h)
        .map(|index| {
            let (x, y) = (index % w, index / w);
            let cell = (y * sh / h).min(sh - 1) * sw + (x * sw / w).min(sw - 1);
            if !near_people[cell] {
                return 0.0;
            }
            // Bilinear: the subject is coarser than the photo, and the
            // nearest cell would draw its edge as steps.
            let fx = ((x as f32 + 0.5) * bw as f32 / w as f32 - 0.5).clamp(0.0, (bw - 1) as f32);
            let fy = ((y as f32 + 0.5) * bh as f32 / h as f32 - 0.5).clamp(0.0, (bh - 1) as f32);
            let (x0, y0) = (fx as usize, fy as usize);
            let (x1, y1) = ((x0 + 1).min(bw - 1), (y0 + 1).min(bh - 1));
            let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
            let at = |xx: usize, yy: usize| subject.weights[yy * bw + xx];
            let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
            let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
            let whole = top + (bottom - top) * ty;
            if !near_sky[cell] {
                // Away from the sky the subject's own soft edge: the render
                // keeps the hair rule where the background is sky, and a
                // hard edge here would draw the person in steps.
                whole
            } else if whole >= SUBJECT_INSIDE {
                // Inside the subject the band does not reach: all person.
                1.0
            } else {
                // By the sky the edge is the matting's, at the photo's size.
                edge[index]
            }
        })
        .collect();
    let found = people.iter().any(|weight| *weight > PEOPLE_EDGE);
    redlnx_common::trace_event!(
        "sky_people_matted",
        "tiles={} unrecognized={} found={} elapsed_ms={} provider={}",
        matte.tiles,
        matte.unrecognized,
        found,
        matte.started.elapsed().as_millis() as u64,
        matte.provider
    );
    if !found {
        return Ok(None);
    }
    let people = store.upload(width, height, crate::mask_asset::quantize_u16(people));
    store.bind_kind(SemanticMaskKind::People, people);
    Ok(Some(matte.tiles))
}

/// The subject's edge matted by ViTMatte on its uncertain band, bound as
/// Subject and Background in `store`. `subject` is the bound subject raster
/// and `rgb` the base it was drawn from, both in the sensor frame at its
/// size. `None` for a frame smaller than one tile.
pub fn produce_subject_matted(
    refiner: &redlnx_ml::VitMatteRefiner,
    rgb: &[u8],
    width: u32,
    height: u32,
    subject: &[f32],
    store: &RasterStore,
    between_tiles: &mut dyn FnMut() -> bool,
) -> Result<Option<ProducedSubjectMasks>, String> {
    let started = std::time::Instant::now();
    let Some((weights, tiles)) = crate::mask_matte::matte_band(
        refiner,
        rgb,
        width as usize,
        height as usize,
        subject,
        between_tiles,
    )?
    else {
        return Ok(None);
    };
    let inference_ms = started.elapsed().as_millis() as u64;
    redlnx_common::trace_event!(
        "subject_edge_matted",
        "tiles={} inference_ms={} provider={}",
        tiles,
        inference_ms,
        redlnx_common::trace::quoted(&(refiner.execution_provider()).to_string())
    );
    Ok(Some(bind_subject_from_map(
        ForegroundMap {
            width,
            height,
            weights,
        },
        1,
        inference_ms,
        None,
        store,
    )))
}
