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

//! Resident lens blur: relative defocus shares the mask raster upload/resampler
//! and mirrors operators/lens_blur/depth.rs pass for pass (cells, far gather,
//! near gather). Imported uniform blur uses the shared Gaussian kernel. Missing
//! depth defers the operation; device errors propagate through atomic chain
//! recovery.

use super::super::plumbing::{self, GpuImage};
use crate::{
    gpu::context::GpuContext,
    operators::{
        lens_blur::{Aperture, MAX_BLADES, blur_radius, reduction, uniform_sigma},
        masks_semantic::{MaskRasterSource, OwnedMaskRaster, SemanticMaskKind},
    },
};
use bytemuck::{Pod, Zeroable};
use redlnx_common::LensBlurSettings;

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    settings: LensBlurSettings,
    scale: f32,
    depth: Option<OwnedMaskRaster>,
    /// The canvas window of a regional run: the depth raster maps onto the
    /// canvas.
    window: plumbing::CanvasWindow,
}

impl Payload {
    /// The run on `region` of the `canvas`.
    pub(crate) fn in_window(
        &self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self.clone()
        }
    }

    /// The regional support on `canvas`: relative defocus gathers an aperture
    /// no wider than the largest radius around each pixel, from a depth plane
    /// sampled pointwise, and starts on a far-field cell so the cells are the
    /// whole canvas's; the uniform blur is the shared Gaussian of its sigma.
    pub(crate) fn region_support(&self, canvas: (u32, u32)) -> (u32, u32) {
        if self.settings.depth_focus.is_some() {
            let long = canvas.0.max(canvas.1);
            (
                crate::operators::lens_blur::region_support(&self.settings, long),
                reduction(blur_radius(&self.settings, long)),
            )
        } else {
            plumbing::gaussian_support(uniform_sigma(&self.settings, self.scale))
        }
    }

    pub(crate) fn peak_bytes(&self, width: u32, height: u32) -> u64 {
        // Frame copy, depth weights and planes, plus the far-field cells.
        u64::from(width) * u64::from(height) * 52 + self.raster_bytes()
    }
    /// The depth raster's upload, at its own size.
    pub(crate) fn raster_bytes(&self) -> u64 {
        self.depth.as_ref().map_or(0, |depth| {
            let view = depth.data.view();
            u64::from(view.width) * u64::from(view.height) * 4
        })
    }
    pub(crate) fn bind(&mut self, source: &dyn MaskRasterSource) {
        self.depth = source.owned_raster("", SemanticMaskKind::Depth);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    /// Width, height, aperture blades (0 = circle), far-field cell size.
    dims: [u32; 4],
    /// Far-field cells across and down, the frame's origin on the canvas.
    grid: [u32; 4],
    controls: [f32; 4],
    /// Half focus width, aperture inradius and reach per unit radius.
    focus_range: [f32; 4],
    /// Two aperture edge normals per row.
    normals: [[f32; 4]; MAX_BLADES / 2],
}
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 5]> =
    crate::gpu::context::DeviceCell::new();
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 5] {
    PIPELINES.get_or_init(ctx, || {
        let shader = plumbing::module(
            &ctx.device,
            "lens-blur",
            include_str!("../shaders/lens_blur.wgsl"),
        );
        ["gather", "prepare", "compose", "reduce", "far_gather"]
            .map(|entry| plumbing::pipeline(&ctx.device, &shader, entry))
    })
}
pub(crate) fn resolve(settings: Option<&LensBlurSettings>, scale: f32) -> Option<Payload> {
    let settings = settings?;
    (settings.enabled && settings.blur_amount >= 0.5).then(|| Payload {
        settings: settings.clone(),
        scale,
        depth: None,
        window: None,
    })
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    let settings = &payload.settings;
    let dims = (frame.width, frame.height);
    if dims.0 == 0 || dims.1 == 0 {
        return Ok(());
    }
    let (canvas, origin) = plumbing::window_of(payload.window, frame);
    let max_radius = blur_radius(settings, canvas.0.max(canvas.1));
    let cell = reduction(max_radius);
    let grid = (
        (origin.0 + dims.0 - 1) / cell - origin.0 / cell + 1,
        (origin.1 + dims.1 - 1) / cell - origin.1 / cell + 1,
    );
    let aperture = Aperture::of(settings);
    let mut normals = [[0.0; 4]; MAX_BLADES / 2];
    for (k, normal) in aperture.iter().flat_map(Aperture::normals).enumerate() {
        normals[k / 2][(k % 2) * 2..(k % 2) * 2 + 2].copy_from_slice(normal);
    }
    let params = Params {
        focus_range: [
            settings.depth_focus_width.clamp(0.0, 1.0) * 0.5,
            aperture.as_ref().map_or(1.0, Aperture::inradius),
            Aperture::reach(aperture.as_ref()),
            0.0,
        ],
        dims: [
            dims.0,
            dims.1,
            aperture.as_ref().map_or(0, Aperture::blades),
            cell,
        ],
        grid: [grid.0, grid.1, origin.0, origin.1],
        normals,
        controls: [
            max_radius,
            settings.depth_focus.unwrap_or(0.0).clamp(0.0, 1.0),
            (settings.highlights_threshold / 100.0).clamp(0.0, 1.0),
            (settings.highlights_boost / 100.0).clamp(0.0, 1.0),
        ],
    };
    let shaders = pipelines(ctx);
    if settings.depth_focus.is_some() {
        let Some(depth) = &payload.depth else {
            return Ok(());
        };
        let weights = super::masks::depth_weights(ctx, frame, depth, payload.window)?;
        let source = frame.copy_checked(ctx, dims.0, dims.1)?;
        let cells = grid.0 as usize * grid.1 as usize;
        // Colour/coverage, radius and gathered colour of each cell; one
        // placeholder texel binds the near pass when there is no far field.
        let [cell_rgb, cell_radius, far] = plumbing::planes::<3>(
            &ctx.device,
            if cell > 1 { cells * 4 } else { 4 },
            "lens-blur-far",
        )?;
        let mut steps = Vec::with_capacity(3);
        if cell > 1 {
            steps.push(plumbing::make_step_params(
                &ctx.device,
                &shaders[3],
                &params,
                &[
                    (1, &source.buf),
                    (3, &weights),
                    (5, &cell_rgb),
                    (6, &cell_radius),
                ],
                grid,
            )?);
            steps.push(plumbing::make_step_params(
                &ctx.device,
                &shaders[4],
                &params,
                &[(5, &cell_rgb), (6, &cell_radius), (7, &far)],
                grid,
            )?);
        }
        steps.push(plumbing::make_step_params(
            &ctx.device,
            &shaders[0],
            &params,
            &[
                (1, &source.buf),
                (2, &frame.buf),
                (3, &weights),
                (6, &cell_radius),
                (7, &far),
            ],
            dims,
        )?);
        plumbing::submit_steps(ctx, &steps)
    } else {
        let planes = plumbing::planes::<2>(
            &ctx.device,
            dims.0 as usize * dims.1 as usize * 3,
            "lens-blur-planes",
        )?;
        let mut steps = vec![plumbing::make_step_params(
            &ctx.device,
            &shaders[1],
            &params,
            &[(1, &frame.buf), (4, &planes[0])],
            dims,
        )?];
        plumbing::push_gaussian_blur_layers(
            &mut steps,
            &ctx.device,
            plumbing::pipelines(ctx),
            &planes[0],
            &planes[1],
            dims,
            3,
            uniform_sigma(settings, payload.scale),
        )?;
        steps.push(plumbing::make_step_params(
            &ctx.device,
            &shaders[2],
            &params,
            &[(2, &frame.buf), (4, &planes[0])],
            dims,
        )?);
        plumbing::submit_steps(ctx, &steps)
    }
}
