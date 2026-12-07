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

use super::super::edge_refine::{self, FineKey};
use super::super::weights::Place;
use super::analysis::measured;
use super::application::apply_band;
use super::cache::{StatsKey, kept};
use super::dispatch::words;
use crate::gpu::context::GpuContext;
use crate::gpu::spatial::{GpuImage, plumbing};
use crate::operators::masks_edge::EdgeStage;
use crate::operators::masks_semantic::OwnedMaskRaster;
use std::sync::Arc;

/// The sky's colour edge of the packed sky plane `sky` (the colour band over
/// the snap, and the snap alone) on `frame`, at `place` of its canvas, among
/// the leaves of `vegetation`, the model's edge standing on its `mountains`;
/// packed, kept with the render stage's planes so the sliders never run it
/// again. A region whose canvas no whole render measured keeps the colour
/// band.
pub(in super::super) fn edge(
    ctx: &GpuContext,
    frame: &GpuImage,
    (sky, snapped): (&Arc<wgpu::Buffer>, &wgpu::Buffer),
    vegetation: &OwnedMaskRaster,
    mountains: Option<&OwnedMaskRaster>,
    key: StatsKey,
    place: Place,
) -> Result<Arc<wgpu::Buffer>, String> {
    let dims = (frame.width, frame.height);
    let found = kept(&key, &ctx.device);
    if found.is_none() && !place.is_full(dims) {
        tracing::warn!(
            target: "redlnx_render::masks",
            "sky colour stats missing for a regional run: the snapped sky edge stands"
        );
        return Ok(sky.clone());
    }
    let view = vegetation.data.view();
    let plane = FineKey {
        content_id: format!(
            "{}+{}+{}",
            key.sky,
            key.vegetation,
            mountains.map_or("", |raster| raster.content_id.as_str())
        ),
        raster: (view.width, view.height),
        canvas: place.canvas,
        origin: place.origin,
        dims,
        stage: EdgeStage::Colour,
    };
    edge_refine::cached_plane(ctx, plane, || {
        // The matted sky has no colour band, so its snap is both planes, and
        // a dispatch cannot bind one buffer as read-only and read-write.
        let own;
        let snapped = if std::ptr::eq(sky.as_ref(), snapped) {
            own = words(ctx, sky.size() / 4, "mask-sky-colour-snapped")?;
            plumbing::copy_buffer(ctx, sky, &own, sky.size());
            &own
        } else {
            snapped
        };
        let grid_stats = |leaves: &wgpu::Buffer| match found {
            Some(found) => Ok(found),
            None => measured(ctx, frame, sky, leaves, key),
        };
        apply_band(
            ctx,
            frame,
            (sky, snapped),
            vegetation,
            mountains,
            place,
            grid_stats,
        )
    })
}
