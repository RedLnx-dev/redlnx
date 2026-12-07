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
// Semantic-mask raster resolution: the seam that turns a Subject / Sky /
// Background mask into a per-pixel weight map, same grammar as the geometric
// and content-based sources (one consumer — `apply_masked` — N producers).
//
// The render pipeline never runs a segmentation model: producers (the
// editorial batch, ZIM/SAM click-to-select, depth) rasterize per-photo weight
// maps once and register them with a [`MaskRasterSource`]; this module only
// looks up the raster (by mask id first, semantic kind as the fallback) and
// resamples it bilinearly to the render resolution. A mask whose raster is
// absent is skipped, so a photo without cached segmentation renders unmasked.
//
// Weight semantics: raster values are the model's soft membership in 0..1;
// user feather is applied at the raster's native resolution before resampling,
// then `density` scales the ceiling and `invert` flips the selection.

use rayon::prelude::*;

/// Semantic family of an AI-selected mask, the lookup key when a producer
/// caches one raster per family (the common per-photo editorial layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SemanticMaskKind {
    Subject,
    Sky,
    Background,
    Depth,
    Mountains,
    Water,
    Vegetation,
    NaturalGround,
    ArtificialGround,
    Architecture,
    /// The people the hair matting draws within reach of the sky, at the
    /// photo's own size: the Sky's edge against them.
    People,
    /// The sky with its edge and the crowns near it matted (ViTMatte-B), at
    /// the producer's size: where bound, the Sky mask's selection, with the
    /// snap alone.
    SkyEdge,
}

impl SemanticMaskKind {
    pub const ALL: [Self; 12] = [
        Self::Subject,
        Self::Background,
        Self::Depth,
        Self::Sky,
        Self::Mountains,
        Self::Water,
        Self::Vegetation,
        Self::NaturalGround,
        Self::ArtificialGround,
        Self::Architecture,
        Self::People,
        Self::SkyEdge,
    ];

    /// The raster a landscape-region mask reads; the sky is one of them.
    pub fn landscape(region: redlnx_common::LandscapeRegion) -> Self {
        use redlnx_common::LandscapeRegion as Region;
        match region {
            Region::Sky => Self::Sky,
            Region::Mountains => Self::Mountains,
            Region::Water => Self::Water,
            Region::Vegetation => Self::Vegetation,
            Region::NaturalGround => Self::NaturalGround,
            Region::ArtificialGround => Self::ArtificialGround,
            Region::Architecture => Self::Architecture,
        }
    }

    /// Produced together by the UperNet landscape pass.
    pub fn is_landscape(self) -> bool {
        !matches!(
            self,
            Self::Subject | Self::Background | Self::Depth | Self::People | Self::SkyEdge
        )
    }
}

/// Borrowed view of one cached raster: a `width x height` weight map in 0..1,
/// row-major, resolution-independent from the render size.
#[derive(Debug, Clone, Copy)]
pub struct RasterRef<'a> {
    pub width: u32,
    pub height: u32,
    pub weights: &'a [f32],
}

/// Every view must preserve dimensions and pixel bits for this owner's lifetime.
pub trait ImmutableMaskRaster: std::fmt::Debug + Send + Sync {
    fn view(&self) -> RasterRef<'_>;
}

/// Equal content IDs must denote equal dimensions and pixel bits across snapshots.
#[derive(Clone, Debug)]
pub struct OwnedMaskRaster {
    pub content_id: String,
    pub data: std::sync::Arc<dyn ImmutableMaskRaster>,
}

/// Producer-side registry of per-photo semantic rasters. Implemented by the
/// engine's content-addressed raster store; tests inject synthetic
/// rasters. Lookup order is the caller's contract: a raster bound to the
/// exact mask id (a refined selection) wins over the per-kind raster (the
/// batch editorial layer).
pub trait MaskRasterSource: Sync {
    fn requires_exact_id(&self, _mask_id: &str) -> bool {
        false
    }

    fn owned_raster(&self, _mask_id: &str, _kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
        None
    }

    /// The per-kind raster alone, past any exact-id binding: a plane another
    /// mask reads beside its own (the vegetation beside the sky).
    fn kind_raster(&self, _kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
        None
    }

    fn raster(&self, mask_id: &str, kind: SemanticMaskKind) -> Option<RasterRef<'_>>;

    /// The photo's Remove fills, which reach the render through the same
    /// per-photo seam as its rasters.
    fn retouch_fills(&self) -> Option<&crate::retouch_fills::RetouchFills> {
        None
    }
}

/// The empty source: every semantic mask keeps the pre-existing skip. This is
/// what `masks::apply` uses so every caller without a producer is unchanged.
pub struct NoRasterSource;

impl MaskRasterSource for NoRasterSource {
    fn raster(&self, _mask_id: &str, _kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
        None
    }
}

/// Resolve one cached raster to a render-resolution weight map: bilinear
/// resample (identity when the sizes already match), then `density` (0..100)
/// scales the ceiling and `invert` flips the selection. The edge transition is
/// the selection feather, applied after this on the render grid.
pub fn semantic_weight_map(
    width: u32,
    height: u32,
    raster: RasterRef<'_>,
    density: f32,
    invert: bool,
) -> Vec<f32> {
    let scale = (density / 100.0).clamp(0.0, 1.0);
    let n = (width as usize) * (height as usize);
    let same_size = raster.width == width && raster.height == height;
    let resampled = (0..n)
        .into_par_iter()
        .map(|i| {
            let x = (i % width as usize) as u32;
            let y = (i / width as usize) as u32;
            let sampled = if same_size {
                raster.weights[i]
            } else {
                sample_bilinear(&raster, x, y, width, height)
            };
            sampled.clamp(0.0, 1.0)
        })
        .collect::<Vec<_>>();
    resampled
        .into_par_iter()
        .map(|sampled| {
            let mut weight = (sampled * scale).clamp(0.0, 1.0);
            if invert {
                weight = 1.0 - weight;
            }
            weight
        })
        .collect()
}

/// A semantic mask's selection on `frame`: its raster resampled to the frame,
/// snapped to the frame's own edges where the frame is finer than the raster
/// and given the colour edge for `stage` (`masks_edge`), then `density` and
/// `invert`. `None` without a raster.
pub fn semantic_selection(
    frame: &crate::pipeline::LinearImage,
    rasters: &dyn MaskRasterSource,
    (mask_id, kind): (&str, SemanticMaskKind),
    (density, invert): (f32, bool),
    stage: crate::operators::masks_edge::EdgeStage,
) -> Option<Vec<f32>> {
    use crate::operators::masks_edge;
    let raster = rasters.raster(mask_id, kind)?;
    let (width, height) = (frame.width, frame.height);
    let resampled = semantic_weight_map(width, height, raster, 100.0, false);
    let weight = |value: f32| {
        let weight = (value * (density / 100.0).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        if invert { 1.0 - weight } else { weight }
    };
    let scale = masks_edge::fine_scale((width, height), (raster.width, raster.height));
    if scale.is_none() && stage == masks_edge::EdgeStage::Snap {
        return Some(resampled.into_par_iter().map(weight).collect());
    }
    let key = rasters
        .owned_raster(mask_id, kind)
        .map(|owned| masks_edge::FineKey {
            content_id: owned.content_id,
            raster: (raster.width, raster.height),
            canvas: (width, height),
            stage,
        });
    let refined = masks_edge::fine_cached(key, frame, &resampled, raster, scale, stage);
    Some(
        refined
            .par_iter()
            .map(|value| weight(masks_edge::from_unorm16(*value)))
            .collect(),
    )
}

/// Bilinear sample of the raster at the centre of destination pixel `(x, y)`,
/// mapping pixel centres to pixel centres (the standard resize convention, so
/// a constant raster resamples to the same constant at any size).
fn sample_bilinear(raster: &RasterRef<'_>, x: u32, y: u32, dst_w: u32, dst_h: u32) -> f32 {
    raster_value_at(raster, x as f32, y as f32, dst_w, dst_h)
}

/// The raster under pixel position `(x, y)` of a `dst_w × dst_h` canvas,
/// resampled as the weight maps resample it.
pub fn raster_value_at(raster: &RasterRef<'_>, x: f32, y: f32, dst_w: u32, dst_h: u32) -> f32 {
    let sx = ((x + 0.5) * raster.width as f32 / dst_w as f32 - 0.5)
        .clamp(0.0, raster.width as f32 - 1.0);
    let sy = ((y + 0.5) * raster.height as f32 / dst_h as f32 - 0.5)
        .clamp(0.0, raster.height as f32 - 1.0);
    let x0 = sx.floor() as usize;
    let y0 = sy.floor() as usize;
    let x1 = (x0 + 1).min(raster.width as usize - 1);
    let y1 = (y0 + 1).min(raster.height as usize - 1);
    let fx = sx - x0 as f32;
    let fy = sy - y0 as f32;
    let w = raster.width as usize;
    let top = raster.weights[y0 * w + x0] * (1.0 - fx) + raster.weights[y0 * w + x1] * fx;
    let bottom = raster.weights[y1 * w + x0] * (1.0 - fx) + raster.weights[y1 * w + x1] * fx;
    top * (1.0 - fy) + bottom * fy
}
