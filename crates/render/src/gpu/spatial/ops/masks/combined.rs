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
// A recursive fold retains only the ancestor accumulators and current child.
// Leaves refine before folding; a nonempty parent refines exactly once after it.

use super::{
    edge_refine,
    plan::MaskParameters,
    raster, sky_colour, sky_people, subject_share,
    weights::{self, Params, Place},
};
use crate::gpu::{context::GpuContext, spatial::GpuImage};
use crate::operators::{
    masks_combined::component_enabled,
    masks_edge,
    masks_semantic::{OwnedMaskRaster, SemanticMaskKind},
};
use redlnx_common::{Mask, MaskCombinationMode};
use std::collections::HashMap;
use std::sync::Arc;
type Rasters = HashMap<(String, SemanticMaskKind), Result<OwnedMaskRaster, String>>;

/// A regional selection (`place` not the whole frame) never touches the
/// plane cache, whose key is the whole frame's. Range leaves read `colours`,
/// every other selection `frame`.
pub(super) fn evaluate(
    ctx: &GpuContext,
    frame: &GpuImage,
    colours: &GpuImage,
    mask: &Mask,
    orientation: Option<u16>,
    rasters: &Rasters,
    place: Place,
) -> Result<Option<Arc<wgpu::Buffer>>, String> {
    let whole = place.is_full((frame.width, frame.height));
    if whole && let Some(cached) = super::cache::get(ctx, frame, mask, orientation, rasters)? {
        return Ok(Some(cached));
    }
    let Some(map) = evaluate_uncached(ctx, frame, colours, mask, orientation, rasters, place)?
    else {
        return Ok(None);
    };
    let map = Arc::new(map);
    if whole {
        super::cache::insert(ctx, frame, mask, orientation, rasters, map.clone())?;
    }
    Ok(Some(map))
}

fn evaluate_uncached(
    ctx: &GpuContext,
    frame: &GpuImage,
    colours: &GpuImage,
    mask: &Mask,
    orientation: Option<u16>,
    rasters: &Rasters,
    place: Place,
) -> Result<Option<wgpu::Buffer>, String> {
    let dims = (frame.width, frame.height);
    let map = match mask {
        Mask::Combined(m) => {
            if m.mode == MaskCombinationMode::Overlap {
                return weights::plane(ctx, dims).map(Some);
            }
            let mut accumulator = None;
            for child in m.components.iter().filter(|m| component_enabled(m)) {
                let next =
                    evaluate_uncached(ctx, frame, colours, child, orientation, rasters, place)?
                        .map_or_else(|| weights::plane(ctx, dims), Ok)?;
                if let Some(ref acc) = accumulator {
                    let mode = match m.mode {
                        MaskCombinationMode::Add => 0,
                        MaskCombinationMode::Intersect => 1,
                        MaskCombinationMode::Subtract => 2,
                        MaskCombinationMode::Overlap => unreachable!(),
                    };
                    weights::pass(
                        ctx,
                        1,
                        Params {
                            dims: [dims.0, dims.1, mode, 0],
                            ..Params::default()
                        },
                        &[(2, acc), (4, &next)],
                    )?;
                } else {
                    accumulator = Some(next);
                }
            }
            let Some(map) = accumulator else {
                return weights::plane(ctx, dims).map(Some);
            };
            map
        }
        Mask::Subject(m) => {
            let Some(map) = semantic(
                ctx,
                frame,
                rasters,
                (&m.id, SemanticMaskKind::Subject),
                (m.density, m.invert),
                None,
                (
                    place,
                    masks_edge::edge_stage(mask),
                    m.selection.is_subject(),
                ),
            )?
            else {
                return Ok(None);
            };
            map
        }
        Mask::Sky(m) => {
            let leaves = if m.region == redlnx_common::LandscapeRegion::Vegetation {
                vegetation(ctx, frame, rasters, &m.id, (m.density, m.invert), place)?
            } else {
                None
            };
            // The sky its edge matte drew takes the snap and the leaves'
            // band: the colour edge does not redraw what the matte drew.
            let matted = m.region == redlnx_common::LandscapeRegion::Sky
                && rasters
                    .get(&(m.id.clone(), SemanticMaskKind::SkyEdge))
                    .is_some_and(Result::is_ok);
            let (kind, stage) = if matted {
                (SemanticMaskKind::SkyEdge, masks_edge::EdgeStage::Snap)
            } else {
                (
                    SemanticMaskKind::landscape(m.region),
                    masks_edge::edge_stage(mask),
                )
            };
            match leaves {
                Some(map) => map,
                None => {
                    let Some(map) = semantic(
                        ctx,
                        frame,
                        rasters,
                        (&m.id, kind),
                        (m.density, m.invert),
                        None,
                        (place, stage, false),
                    )?
                    else {
                        return Ok(None);
                    };
                    map
                }
            }
        }
        Mask::Background(m) => {
            let Some(map) = semantic(
                ctx,
                frame,
                rasters,
                (&m.id, SemanticMaskKind::Background),
                (m.density, m.invert),
                None,
                (place, masks_edge::edge_stage(mask), false),
            )?
            else {
                return Ok(None);
            };
            map
        }
        Mask::DepthRange(m) => {
            let Some(map) = semantic(
                ctx,
                frame,
                rasters,
                (&m.depth_ref, SemanticMaskKind::Depth),
                (100.0, false),
                Some([
                    m.near.min(m.far).clamp(0.0, 1.0),
                    m.near.max(m.far).clamp(0.0, 1.0),
                    m.feather.clamp(0.0, 1.0),
                    1.0,
                ]),
                (place, masks_edge::EdgeStage::Snap, false),
            )?
            else {
                return Ok(None);
            };
            map
        }
        Mask::Range(_) => weights::geometric(ctx, colours, mask, orientation, place)?,
        _ => weights::geometric(ctx, frame, mask, orientation, place)?,
    };
    weights::refine(
        ctx,
        map,
        dims,
        place.canvas,
        &mask.adjustments().selection_refinement,
    )
    .map(Some)
}

/// The Vegetation landscape mask of `id`: the model says where the leaves
/// are, the sky's colour edge draws them where they meet the sky, holes in
/// the crowns included; against the ground and the buildings the model's
/// edge stands. None without the sky's and the vegetation's planes.
fn vegetation(
    ctx: &GpuContext,
    frame: &GpuImage,
    rasters: &Rasters,
    id: &str,
    selection: (f32, bool),
    place: Place,
) -> Result<Option<wgpu::Buffer>, String> {
    use masks_edge::EdgeStage;
    let plane = |kind, stage| {
        semantic(
            ctx,
            frame,
            rasters,
            (id, kind),
            (100.0, false),
            None,
            (place, stage, false),
        )
    };
    let (Some(leaves), Some(edge), Some(snapped)) = (
        plane(SemanticMaskKind::Vegetation, EdgeStage::Snap)?,
        plane(SemanticMaskKind::Sky, EdgeStage::Colour)?,
        plane(SemanticMaskKind::Sky, EdgeStage::Snap)?,
    ) else {
        return Ok(None);
    };
    sky_colour::vegetation(
        ctx,
        (frame.width, frame.height),
        (&leaves, &edge, &snapped),
        selection,
    )
    .map(Some)
}

fn semantic(
    ctx: &GpuContext,
    frame: &GpuImage,
    rasters: &Rasters,
    key: (&str, SemanticMaskKind),
    (density, invert): (f32, bool),
    depth: Option<[f32; 4]>,
    (place, stage, share): (Place, masks_edge::EdgeStage, bool),
) -> Result<Option<wgpu::Buffer>, String> {
    let Some(raster) = rasters.get(&(key.0.to_owned(), key.1)) else {
        return Ok(None);
    };
    let raster = raster.as_ref().map_err(Clone::clone)?;
    let source = raster::upload(ctx, raster)?;
    let view = raster.data.view();
    let dims = (frame.width, frame.height);
    // A probability raster coarser than the canvas samples as is; the render
    // stage snaps it to the frame's edges and gives it the colour edge, then
    // density and invert apply.
    let fine = depth
        .is_none()
        .then(|| masks_edge::fine_scale(place.canvas, (view.width, view.height)))
        .flatten();
    // The sky beside a vegetation plane takes the leaves' band after the
    // colour band: the colour band draws ridges and buildings, the leaves'
    // band decides among the leaves. The matted sky takes it over its snap:
    // its matte stops short of the leaves (`mask_matte::matte_sky_edge`).
    let leaves = (depth.is_none()
        && ((stage == masks_edge::EdgeStage::Colour && key.1 == SemanticMaskKind::Sky)
            || key.1 == SemanticMaskKind::SkyEdge))
        .then(|| rasters.get(&(key.0.to_owned(), SemanticMaskKind::Vegetation)))
        .flatten()
        .and_then(|vegetation| vegetation.as_ref().ok());
    // The model's edge stands on its mountains.
    let mountains = leaves
        .and_then(|_| rasters.get(&(key.0.to_owned(), SemanticMaskKind::Mountains)))
        .and_then(|mountains| mountains.as_ref().ok());
    let colour = (depth.is_none() && stage == masks_edge::EdgeStage::Colour)
        .then(|| masks_edge::ColourBand::new(place.canvas));
    // The people and animals the hair matting recognized draw the sky's edge
    // against them, at the photo's size.
    let people = (depth.is_none()
        && matches!(key.1, SemanticMaskKind::Sky | SemanticMaskKind::SkyEdge))
    .then(|| rasters.get(&(key.0.to_owned(), SemanticMaskKind::People)))
    .flatten()
    .and_then(|people| people.as_ref().ok());
    let selection = (density, invert);
    let (density, invert) =
        if fine.is_some() || colour.is_some() || leaves.is_some() || people.is_some() {
            (100.0, false)
        } else {
            selection
        };
    let out = weights::plane(ctx, dims)?;
    weights::pass(
        ctx,
        4,
        Params {
            dims: [frame.width, frame.height, view.width, view.height],
            a: [
                (density / 100.0).clamp(0.0, 1.0),
                if invert { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ],
            b: depth.unwrap_or_default(),
            place: [
                place.origin.0,
                place.origin.1,
                place.canvas.0,
                place.canvas.1,
            ],
            ..Params::default()
        },
        &[(2, &out), (4, &source)],
    )?;
    if fine.is_none() && colour.is_none() && leaves.is_none() && people.is_none() {
        return Ok(Some(out));
    }
    let key = edge_refine::FineKey {
        content_id: raster.content_id.clone(),
        raster: (view.width, view.height),
        canvas: place.canvas,
        origin: place.origin,
        dims,
        stage,
    };
    let reach = fine.map_or(0, masks_edge::fine_reach);
    let tiles = fine.map_or_else(Vec::new, |_| {
        edge_refine::fine_tiles(view, place.canvas, place.origin, dims, reach)
    });
    let colour = colour.map(|band| {
        let tiles = masks_edge::colour_tiles(view, place.canvas, place.origin, dims, band);
        (band, tiles)
    });
    let refined = edge_refine::fine_cached(
        ctx,
        frame,
        &out,
        key.clone(),
        (&tiles, reach),
        colour
            .as_ref()
            .map(|(band, tiles)| (*band, tiles.as_slice())),
    )?;
    // The Subject's last pixels take the subject's share of their light.
    let refined = match fine.filter(|_| share && stage == masks_edge::EdgeStage::Snap) {
        Some(scale) => subject_share::edge(ctx, frame, &refined, key.clone(), scale)?,
        None => refined,
    };
    let refined = match leaves {
        Some(vegetation) => sky_colour::edge(
            ctx,
            frame,
            (
                &refined,
                &*edge_refine::fine_cached(
                    ctx,
                    frame,
                    &out,
                    edge_refine::FineKey {
                        stage: masks_edge::EdgeStage::Snap,
                        ..key
                    },
                    (&tiles, reach),
                    None,
                )?,
            ),
            vegetation,
            mountains,
            sky_colour::StatsKey {
                sky: raster.content_id.clone(),
                vegetation: vegetation.content_id.clone(),
            },
            place,
        )?,
        None => refined,
    };
    let refined = match people {
        Some(people) => Arc::new(sky_people::edge(
            ctx, frame, &refined, raster, people, place,
        )?),
        None => refined,
    };
    edge_refine::unpack_selection(ctx, &refined, dims, selection.0, selection.1).map(Some)
}
