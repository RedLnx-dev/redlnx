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

//! A producer's probability planes placed on the edges of the frame the model
//! saw (`redlnx_render::operators::masks_edge`, the placement stage): the
//! model decides in cells a few dozen pixels wide on a full-size photo, so its
//! edge is rounded and off the ridge until the frame's own edges place it.
//!
//! The device runs it (`redlnx_render::gpu::spatial::ops::masks::edge_refine`);
//! the CPU twin is the fallback without a device or after a device error.

use redlnx_render::LinearImage;
use redlnx_render::gpu::spatial::ops::masks::edge_refine::EdgeRefiner;
use redlnx_render::operators::masks_edge::{
    self, PLACEMENT_GUIDE_SIGMA, PLACEMENT_LONG_SIDE, Placement,
};
use redlnx_render::operators::masks_semantic::{RasterRef, semantic_weight_map};

/// The frame the planes are placed against, at the guide's size and blurred.
pub(crate) struct EdgeGuide {
    width: u32,
    height: u32,
    image: Vec<[f32; 3]>,
}

impl EdgeGuide {
    /// The guide of a scene-linear frame, scaled to [`PLACEMENT_LONG_SIDE`]
    /// at most.
    pub(crate) fn new(frame: &LinearImage) -> Option<Self> {
        if frame.width == 0 || frame.height == 0 {
            return None;
        }
        let scaled = redlnx_render::pipeline::resized_max_dim(frame, PLACEMENT_LONG_SIDE);
        let (gw, gh) = (scaled.width, scaled.height);
        let channels: [Vec<f32>; 3] = std::array::from_fn(|c| {
            let plane = scaled
                .pixels
                .iter()
                .map(|pixel| masks_edge::guide_log(pixel[c]))
                .collect::<Vec<_>>();
            redlnx_render::filters::gaussian_blur(
                &plane,
                gw as usize,
                gh as usize,
                PLACEMENT_GUIDE_SIGMA,
            )
        });
        let image = (0..channels[0].len())
            .map(|n| [channels[0][n], channels[1][n], channels[2][n]])
            .collect();
        Some(Self {
            width: gw,
            height: gh,
            image,
        })
    }

    /// The placed planes' size.
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Each raster resampled to the guide and placed on its edges.
    pub(crate) fn refine(&self, rasters: &[RasterRef<'_>]) -> Vec<Vec<f32>> {
        let guide_long = self.width.max(self.height);
        let jobs = rasters
            .iter()
            .map(|raster| {
                (
                    Placement::new(guide_long, raster.width.max(raster.height)),
                    semantic_weight_map(self.width, self.height, *raster, 100.0, false),
                )
            })
            .collect::<Vec<_>>();
        match redlnx_render::gpu::context::current() {
            Some(lease) => match self.refine_on_device(&lease, &jobs) {
                Ok(refined) => return refined,
                Err(error) => tracing::warn!(
                    %error,
                    "mask edge placement failed on the GPU; placing on the CPU"
                ),
            },
            None => tracing::warn!("mask edge placement has no GPU; placing on the CPU"),
        }
        jobs.iter()
            .map(|(placement, plane)| {
                masks_edge::place(&self.image, self.size(), plane, *placement)
            })
            .collect()
    }

    fn refine_on_device(
        &self,
        ctx: &redlnx_render::gpu::GpuContext,
        jobs: &[(Placement, Vec<f32>)],
    ) -> Result<Vec<Vec<f32>>, String> {
        let mut refiner: Option<EdgeRefiner<'_>> = None;
        let mut placed = Vec::with_capacity(jobs.len());
        for (placement, plane) in jobs {
            if refiner
                .as_ref()
                .is_none_or(|held| held.placement() != *placement)
            {
                refiner = Some(EdgeRefiner::new(
                    ctx,
                    &self.image,
                    self.width,
                    self.height,
                    *placement,
                )?);
            }
            placed.push(
                refiner
                    .as_ref()
                    .expect("refiner was just built")
                    .place(plane)?,
            );
        }
        Ok(placed)
    }

    /// Host bytes the guide and one CPU placement hold at most, for a frame
    /// of `width` x `height`: the guide and the placement's whole-image
    /// planes, and the tiles the rayon pool develops at once.
    pub(crate) fn peak_bytes(width: u32, height: u32) -> u64 {
        let scale = (PLACEMENT_LONG_SIDE as f64 / f64::from(width.max(height).max(1))).min(1.0);
        let pixels = (f64::from(width) * scale) as u64 * (f64::from(height) * scale) as u64;
        // Guide (12 bytes), model and result planes, filtered (2), band and
        // decisions (4), reach distances (8).
        let image = pixels.saturating_mul(12 + 4 + 4 + 2 + 4 + 8);
        // A tile window holds about thirty f32 planes while it is filtered.
        let side = u64::from(masks_edge::TILE + 2 * 64);
        let tile = side * side * 4 * 30;
        image.saturating_add(tile.saturating_mul(rayon::current_num_threads() as u64))
    }
}
