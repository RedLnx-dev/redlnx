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
// Weight kernels use scalar planes; refinement never leaves the device.
// Gaussian filtering reuses the same shared kernels as the spatial operators.
// Brush tile filtering follows Krita's ordered per-patch dab lists
// (`kis_paintop_utils.cpp`, commit 4169dfcdc699, GPL-2.0-or-later): only
// non-intersecting dabs are skipped, while every tile retains stroke order.

use crate::gpu::{
    context::GpuContext,
    spatial::{GpuImage, plumbing},
};
use bytemuck::{Pod, Zeroable};
use redlnx_common::{Mask, MaskSelectionRefinement};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Params {
    pub dims: [u32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub d: [f32; 4],
    /// Where a regional buffer sits: xy = its canvas origin, zw = the canvas.
    /// All zero = the buffer is its own canvas.
    pub place: [u32; 4],
}

/// Where the mask row's buffer sits in its canvas.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    pub canvas: (u32, u32),
    pub origin: (u32, u32),
}

impl Place {
    pub(super) fn full(dims: (u32, u32)) -> Self {
        Self {
            canvas: dims,
            origin: (0, 0),
        }
    }

    pub(super) fn is_full(&self, dims: (u32, u32)) -> bool {
        self.canvas == dims
    }

    fn params(&self) -> [u32; 4] {
        [self.origin.0, self.origin.1, self.canvas.0, self.canvas.1]
    }
}
const WORKGROUP_EDGE: u32 = 16;
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 6]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 6] {
    PIPELINES.get_or_init(ctx, || {
        let source = [
            include_str!("../../shaders/colour_common.wgsl"),
            "\n",
            include_str!("../../shaders/masks_weights.wgsl"),
        ]
        .concat()
        .replace("MASK_WORKGROUP_EDGE", &WORKGROUP_EDGE.to_string());
        let module = plumbing::module(&ctx.device, "mask-weights", &source);
        [
            "generate",
            "fold",
            "extreme",
            "subtract",
            "sample_raster",
            "clamp_weights",
        ]
        .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
pub(super) fn pass(
    ctx: &GpuContext,
    entry: usize,
    params: Params,
    bindings: &[(u32, &wgpu::Buffer)],
) -> Result<(), String> {
    plumbing::submit_steps(
        ctx,
        &[plumbing::make_step_params(
            &ctx.device,
            &pipelines(ctx)[entry],
            &params,
            bindings,
            (params.dims[0], params.dims[1]),
        )?],
    )
}
/// `weights` less `target` (the Subtract fold), in a plane of its own.
pub(super) fn exclude(
    ctx: &GpuContext,
    weights: &wgpu::Buffer,
    target: &wgpu::Buffer,
    dims: (u32, u32),
) -> Result<wgpu::Buffer, String> {
    let out = plane(ctx, dims)?;
    plumbing::copy_buffer(
        ctx,
        weights,
        &out,
        u64::from(dims.0) * u64::from(dims.1) * 4,
    );
    pass(
        ctx,
        1,
        Params {
            dims: [dims.0, dims.1, 2, 0],
            ..Params::default()
        },
        &[(2, &out), (4, target)],
    )?;
    Ok(out)
}

pub(super) fn plane(ctx: &GpuContext, dims: (u32, u32)) -> Result<wgpu::Buffer, String> {
    plumbing::plane(
        &ctx.device,
        dims.0 as usize * dims.1 as usize,
        "mask-weight-plane",
    )
    .map(plumbing::Plane::into_buffer)
}
pub(super) fn blur(
    ctx: &GpuContext,
    source: &wgpu::Buffer,
    dims: (u32, u32),
    sigma: f32,
) -> Result<wgpu::Buffer, String> {
    let temp = plane(ctx, dims)?;
    let out = plane(ctx, dims)?;
    let mut steps = Vec::new();
    plumbing::push_gaussian_blur(
        &mut steps,
        &ctx.device,
        plumbing::pipelines(ctx),
        source,
        &temp,
        &out,
        dims,
        sigma,
    )?;
    plumbing::submit_steps(ctx, &steps)?;
    Ok(out)
}
pub(super) fn geometric(
    ctx: &GpuContext,
    frame: &GpuImage,
    mask: &Mask,
    orientation: Option<u16>,
    place: Place,
) -> Result<wgpu::Buffer, String> {
    let dims = (frame.width, frame.height);
    // Shapes and dabs resolve on the canvas; the kernel evaluates them at
    // each buffer pixel's canvas position.
    let canvas = place.canvas;
    let mut p = Params {
        dims: [dims.0, dims.1, 0, 0],
        place: place.params(),
        ..Params::default()
    };
    let mut dabs = Vec::<[f32; 8]>::new();
    let mut dab_bins = None;
    match mask {
        Mask::Radial(m) => {
            p.dims[2] = 1;
            p.dims[3] = u32::from(m.invert);
            let [x, y, radius, aspect, inner, angle] =
                crate::operators::masks_geometry::radial(canvas.0, canvas.1, m, orientation);
            p.a = [x, y, radius, aspect];
            p.b = [inner, angle.cos(), angle.sin(), 0.0];
        }
        Mask::Linear(m) => {
            p.dims[2] = 2;
            p.dims[3] = u32::from(m.invert);
            let [x, y, dx, dy, band] =
                crate::operators::masks_geometry::linear(canvas.0, canvas.1, m, orientation);
            p.a = [x, y, dx, dy];
            p.b[0] = band;
        }
        Mask::Range(m) => {
            p.dims[2] = 3;
            let l = &m.luminance_range;
            let c = &m.color_range;
            p.dims[3] = u32::from(l.enabled)
                | (u32::from(l.invert) << 1)
                | (u32::from(c.enabled) << 2)
                | (u32::from(c.invert) << 3);
            p.a = [l.min, l.max, l.feather, 0.0];
            p.b = [c.hue_center, c.hue_width, c.hue_feather, 0.0];
            p.c = [c.sat_min, c.sat_max, c.sat_feather, 0.0];
        }
        Mask::Brush(m) => {
            p.dims[2] = 4;
            p.a[0] = (m.density / 100.0).clamp(0.0, 1.0);
            p.a[1] = if m.auto_mask { 1.0 } else { 0.0 };
            p.b[2] = crate::operators::masks_brush::AUTO_MASK_FULL_DISTANCE;
            p.b[3] = crate::operators::masks_brush::AUTO_MASK_ZERO_DISTANCE;
            for stroke in &m.strokes {
                dabs.extend(crate::operators::masks_brush::resolve_dabs(
                    canvas.0,
                    canvas.1,
                    stroke,
                    orientation,
                ));
            }
            p.dims[3] = u32::try_from(dabs.len())
                .map_err(|_| "mask dab count exceeds device address range")?;
            dab_bins = Some(tile_bins(&dabs, dims, place.origin)?);
        }
        _ => {}
    }
    if dabs.is_empty() {
        dabs.push([0.0; 8]);
    }
    let (ranges, indices) = dab_bins.unwrap_or_else(|| (vec![[0, 0]], vec![0]));
    let dab_buffer = plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("mask-dabs"),
            contents: bytemuck::cast_slice(&dabs),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let range_buffer = plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("mask-dab-tile-ranges"),
            contents: bytemuck::cast_slice(&ranges),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let index_buffer = plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("mask-dab-tile-indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let out = plane(ctx, dims)?;
    pass(
        ctx,
        0,
        p,
        &[
            (1, &frame.buf),
            (2, &out),
            (3, &dab_buffer),
            (6, &range_buffer),
            (7, &index_buffer),
        ],
    )?;
    Ok(out)
}

/// Build one ordered dab list per 16x16 workgroup. Bounds use ceil on both
/// sides, deliberately admitting zero-profile boundary pixels rather than
/// risking the loss of a positive-profile pixel through rounding.
/// `origin` is the buffer's canvas position: dabs are canvas coordinates,
/// tiles the buffer's.
fn tile_bins(
    dabs: &[[f32; 8]],
    dims: (u32, u32),
    origin: (u32, u32),
) -> Result<(Vec<[u32; 2]>, Vec<u32>), String> {
    let columns = dims.0.div_ceil(WORKGROUP_EDGE);
    let rows = dims.1.div_ceil(WORKGROUP_EDGE);
    let tile_count = columns
        .checked_mul(rows)
        .ok_or("mask brush tile count exceeds address range")?;
    let mut counts = vec![0_u32; tile_count as usize];
    for dab in dabs {
        let Some((min_x, max_x, min_y, max_y)) = dab_tile_bounds(dab, dims, origin) else {
            continue;
        };
        for tile_y in min_y..=max_y {
            for tile_x in min_x..=max_x {
                let count = &mut counts[(tile_y * columns + tile_x) as usize];
                *count = count
                    .checked_add(1)
                    .ok_or("mask dab bin count exceeds address range")?;
            }
        }
    }
    let mut ranges = Vec::with_capacity(counts.len());
    let mut total = 0_u32;
    for count in counts {
        ranges.push([total, count]);
        total = total
            .checked_add(count)
            .ok_or("mask dab bin index exceeds address range")?;
    }
    let mut indices = vec![0_u32; total.max(1) as usize];
    let mut cursors = ranges.iter().map(|range| range[0]).collect::<Vec<_>>();
    for (index, dab) in dabs.iter().enumerate() {
        let Some((min_x, max_x, min_y, max_y)) = dab_tile_bounds(dab, dims, origin) else {
            continue;
        };
        let index = u32::try_from(index).map_err(|_| "mask dab count exceeds address range")?;
        for tile_y in min_y..=max_y {
            for tile_x in min_x..=max_x {
                let tile = (tile_y * columns + tile_x) as usize;
                indices[cursors[tile] as usize] = index;
                cursors[tile] += 1;
            }
        }
    }
    Ok((ranges, indices))
}

fn dab_tile_bounds(
    dab: &[f32; 8],
    dims: (u32, u32),
    origin: (u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let radius = dab[3];
    let min_x = (dab[0] - radius).ceil() as i64 - i64::from(origin.0);
    let max_x = (dab[0] + radius).ceil() as i64 - i64::from(origin.0);
    let min_y = (dab[1] - radius).ceil() as i64 - i64::from(origin.1);
    let max_y = (dab[1] + radius).ceil() as i64 - i64::from(origin.1);
    if max_x < 0 || max_y < 0 || min_x >= i64::from(dims.0) || min_y >= i64::from(dims.1) {
        return None;
    }
    Some((
        min_x.max(0) as u32 / WORKGROUP_EDGE,
        (max_x.max(0) as u32).min(dims.0 - 1) / WORKGROUP_EDGE,
        min_y.max(0) as u32 / WORKGROUP_EDGE,
        (max_y.max(0) as u32).min(dims.1 - 1) / WORKGROUP_EDGE,
    ))
}

pub(super) fn brush_aux_bytes(
    mask: &redlnx_common::BrushMask,
    dims: (u32, u32),
    orientation: Option<u16>,
) -> u64 {
    let dabs = mask
        .strokes
        .iter()
        .flat_map(|stroke| {
            crate::operators::masks_brush::resolve_dabs(dims.0, dims.1, stroke, orientation)
        })
        .collect::<Vec<_>>();
    let tiles =
        u64::from(dims.0.div_ceil(WORKGROUP_EDGE)) * u64::from(dims.1.div_ceil(WORKGROUP_EDGE));
    let indices = dabs
        .iter()
        .filter_map(|dab| dab_tile_bounds(dab, dims, (0, 0)))
        .map(|(min_x, max_x, min_y, max_y)| {
            u64::from(max_x - min_x + 1).saturating_mul(u64::from(max_y - min_y + 1))
        })
        .fold(0_u64, u64::saturating_add)
        .max(1);
    (dabs.len().max(1) as u64)
        .saturating_mul(32)
        .saturating_add(tiles.saturating_mul(8))
        .saturating_add(indices.saturating_mul(4))
}
/// Refinement radii scale with the canvas's short side, `canvas`.
pub(super) fn refine(
    ctx: &GpuContext,
    mut map: wgpu::Buffer,
    dims: (u32, u32),
    canvas: (u32, u32),
    refinement: &MaskSelectionRefinement,
) -> Result<wgpu::Buffer, String> {
    let plan =
        crate::operators::masks_refinement::resolve(refinement, canvas.0.min(canvas.1) as usize);
    let er = plan.expand as u32;
    let br = plan.border as u32;
    let fr = plan.feather as u32;
    if er > 0 {
        map = extreme(ctx, &map, dims, er, plan.dilate)?;
    }
    if br > 0 {
        let hi = extreme(ctx, &map, dims, br, true)?;
        let lo = extreme(ctx, &map, dims, br, false)?;
        pass(
            ctx,
            3,
            Params {
                dims: [dims.0, dims.1, 0, 0],
                ..Params::default()
            },
            &[(2, &map), (4, &hi), (5, &lo)],
        )?;
    }
    if fr > 0 {
        map = blur(ctx, &map, dims, fr as f32 / 3.0)?;
    }
    if er > 0 || br > 0 || fr > 0 {
        pass(
            ctx,
            5,
            Params {
                dims: [dims.0, dims.1, 0, 0],
                ..Params::default()
            },
            &[(2, &map)],
        )?;
    }
    Ok(map)
}
fn extreme(
    ctx: &GpuContext,
    src: &wgpu::Buffer,
    dims: (u32, u32),
    radius: u32,
    maximum: bool,
) -> Result<wgpu::Buffer, String> {
    let tmp = plane(ctx, dims)?;
    let out = plane(ctx, dims)?;
    for (axis, input, output) in [(0, src, &tmp), (1, &tmp, &out)] {
        pass(
            ctx,
            2,
            Params {
                dims: [dims.0, dims.1, radius, axis],
                a: [if maximum { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                ..Params::default()
            },
            &[(2, output), (4, input)],
        )?;
    }
    Ok(out)
}
