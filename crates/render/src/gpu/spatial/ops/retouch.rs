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
// Resident GPU Clone/Heal/Red eye with sequential spots and immutable per-spot gather.
// Perspective mapping follows GIMP perspective clone (GPL-3.0+, commit
// 00d79ace26f0cea2c3b4f12cbbcb637383efe392); RedLnx code remains AGPL-3.0-only.

use bytemuck::{Pod, Zeroable};
use redlnx_common::{RetouchMode, RetouchSpot, TransformSettings};

use crate::frame_context::FrameRegion;
use crate::gpu::context::GpuContext;
use crate::operators::detail::DetailScale;
use crate::operators::geometry::transform::{
    display_to_pre_geometry_normalized_oriented_unclamped, spot_on_display,
};
use crate::operators::retouch::source_transform::SourceTransform;
use crate::operators::retouch::{brush, membrane};
use crate::pipeline::LinearImage;
use crate::retouch_fills::{self, FillMap, NO_COPY, RetouchFills};

use super::super::plumbing::{self, CanvasWindow, GpuImage};

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    spots: Vec<RetouchSpot>,
    transform: TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
    /// The canvas window of a regional run: spots resolve on the canvas and
    /// read and write the buffer at its origin.
    window: CanvasWindow,
    /// The photo's kept Remove fills; `None` searches every fill.
    fills: Option<RetouchFills>,
}

/// One spot resolved on its canvas: the target patch `x0..x1` x `y0..y1`,
/// its dabs, and the map from a target pixel to the source position.
struct ResolvedSpot {
    target: (f32, f32),
    dabs: Vec<brush::Dab>,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    matrix: [[f32; 3]; 3],
    translation: [f32; 2],
    /// The window a Remove spot's fill samples.
    fill: Option<FrameRegion>,
}

impl ResolvedSpot {
    fn patch(&self) -> FrameRegion {
        FrameRegion::new(self.x0, self.y0, self.x1 - self.x0, self.y1 - self.y0)
    }

    /// The source rectangle the patch gathers from (bilinear taps, clamped to
    /// the canvas the gather clamps to), from the shader's projective map:
    /// with its denominator of one sign over the patch the corners bound it.
    /// `None` = the map has no bounded source over the patch.
    fn source_region(&self, canvas: (u32, u32)) -> Option<FrameRegion> {
        const MARGIN: f64 = 2.0;
        if let Some(window) = self.fill {
            return Some(window);
        }
        let h = self.matrix.map(|row| row.map(f64::from));
        let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut sign = 0.0;
        for (x, y) in [
            (self.x0, self.y0),
            (self.x1 - 1, self.y0),
            (self.x0, self.y1 - 1),
            (self.x1 - 1, self.y1 - 1),
        ] {
            let (x, y) = (f64::from(x), f64::from(y));
            let w = h[2][0] * x + h[2][1] * y + h[2][2];
            if w.is_nan() || w.abs() <= 1.0e-6 || w.signum() * sign < 0.0 {
                return None;
            }
            sign = w.signum();
            let sx = (h[0][0] * x + h[0][1] * y + h[0][2]) / w;
            let sy = (h[1][0] * x + h[1][1] * y + h[1][2]) / w;
            low = [low[0].min(sx), low[1].min(sy)];
            high = [high[0].max(sx), high[1].max(sy)];
        }
        let span = |low: f64, high: f64, extent: u32| {
            let last = f64::from(extent - 1);
            let lo = (low.floor() - MARGIN).clamp(0.0, last);
            let hi = (high.floor() + 1.0 + MARGIN).clamp(lo, last);
            (low.is_finite() && high.is_finite()).then_some((lo as u32, hi as u32))
        };
        let (x0, x1) = span(low[0], high[0], canvas.0)?;
        let (y0, y1) = span(low[1], high[1], canvas.1)?;
        Some(FrameRegion::new(x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }
}

/// The long side of the canvas on which it is told what a removal's window reads,
/// the same whatever canvas is rendered, and the pixels by which it must read it:
/// more than any canvas's rounding moves a window or a patch.
const REFERENCE_SIDE: u32 = 2048;
const REFERENCE_MARGIN: u32 = 4;

fn reference_canvas((width, height): (u32, u32)) -> (u32, u32) {
    let long = u64::from(width.max(height).max(1));
    let scaled =
        |side: u32| ((u64::from(side) * u64::from(REFERENCE_SIDE) + long / 2) / long).max(2) as u32;
    (scaled(width), scaled(height))
}

/// `window` without its outer [`REFERENCE_MARGIN`].
fn read_surely(window: FrameRegion) -> FrameRegion {
    let margin = REFERENCE_MARGIN.min((window.width.min(window.height) - 1) / 2);
    FrameRegion::new(
        window.x0 + margin,
        window.y0 + margin,
        window.width - 2 * margin,
        window.height - 2 * margin,
    )
}

fn bounding(a: FrameRegion, b: FrameRegion) -> FrameRegion {
    let x0 = a.x0.min(b.x0);
    let y0 = a.y0.min(b.y0);
    let x1 = (a.x0 + a.width).max(b.x0 + b.width);
    let y1 = (a.y0 + a.height).max(b.y0 + b.height);
    FrameRegion::new(x0, y0, x1 - x0, y1 - y0)
}

fn intersects(a: FrameRegion, b: FrameRegion) -> bool {
    a.x0 < b.x0 + b.width
        && b.x0 < a.x0 + a.width
        && a.y0 < b.y0 + b.height
        && b.y0 < a.y0 + a.height
}

impl Payload {
    /// The run on `region` of the `canvas` (see [`Payload::window`]).
    pub(crate) fn in_window(&self, canvas: (u32, u32), region: FrameRegion) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self.clone()
        }
    }

    pub(crate) fn bind_fills(&mut self, fills: Option<&RetouchFills>) {
        self.fills = fills.cloned();
    }

    /// The rectangle of `canvas` the spots read to write `need` exactly. The
    /// spots run in order and each reads its patch and its source, so going
    /// back from the last one, a spot whose patch meets what is needed adds
    /// its patch and its source to it; any other spot writes nothing needed.
    /// `None` = a spot has no bounded source.
    pub(crate) fn source_region(
        &self,
        canvas: (u32, u32),
        need: FrameRegion,
    ) -> Option<FrameRegion> {
        let mut need = need;
        for spot in self.spots.iter().rev() {
            let resolved = self.resolve_spot(spot, canvas).ok()?;
            let Some(resolved) = resolved else {
                continue;
            };
            let patch = resolved.patch();
            if intersects(patch, need) {
                need = bounding(bounding(need, patch), resolved.source_region(canvas)?);
            }
        }
        Some(need)
    }

    /// `spot` resolved on `canvas`. `Ok(None)` = the spot writes nothing.
    fn resolve_spot(
        &self,
        spot: &RetouchSpot,
        (width, height): (u32, u32),
    ) -> Result<Option<ResolvedSpot>, String> {
        let transform = &self.transform;
        let (scale, exif_orientation) = (self.scale, self.exif_orientation);
        let Some(spot) = spot_on_display(spot, width, height, transform, scale, exif_orientation)
        else {
            return Ok(None);
        };
        let spot = &spot;
        // Unclamped: a spot outside the crop still sits on its own canvas pixels.
        let Some((target_x, target_y)) = display_to_pre_geometry_normalized_oriented_unclamped(
            spot.center.x,
            spot.center.y,
            width,
            height,
            transform,
            exif_orientation,
        ) else {
            return Ok(None);
        };
        let tx = target_x * (width - 1) as f32;
        let ty = target_y * (height - 1) as f32;
        let mut dabs = brush::resolve_dabs(spot, width, height, transform, scale, exif_orientation);
        if dabs.is_empty() {
            let Some(dab) =
                brush::resolve_target_dab(spot, width, height, transform, scale, exif_orientation)
            else {
                return Ok(None);
            };
            dabs.push(dab);
        }
        let (min_x, min_y, max_x, max_y) = dabs.iter().fold(
            (
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ),
            |(min_x, min_y, max_x, max_y), &dab| {
                let bounds = dab.bounds();
                (
                    min_x.min(bounds.0),
                    min_y.min(bounds.1),
                    max_x.max(bounds.2),
                    max_y.max(bounds.3),
                )
            },
        );
        // A removal's patch holds its hole, the coverage grown by two pixels, and
        // the photo's border beyond it.
        let grow = if spot.mode == RetouchMode::Remove {
            3.0
        } else {
            0.0
        };
        let x0 = (min_x - grow).floor().max(0.0) as u32;
        let y0 = (min_y - grow).floor().max(0.0) as u32;
        let x1 = (max_x + grow).ceil().min((width - 1) as f32) as u32 + 1;
        let y1 = (max_y + grow).ceil().min((height - 1) as f32) as u32 + 1;
        if x0 >= x1 || y0 >= y1 {
            return Ok(None);
        }
        let fill = (spot.mode == RetouchMode::Remove).then(|| {
            super::retouch_fill::window(FrameRegion::new(x0, y0, x1 - x0, y1 - y0), (width, height))
        });
        let source_transform =
            SourceTransform::resolve(spot, width, height, transform, scale, exif_orientation)
                .ok_or_else(|| "retouch source transform could not be resolved".to_owned())?
                .validated_for_bounds(x0 as f32, y0 as f32, (x1 - 1) as f32, (y1 - 1) as f32);
        let translation = match source_transform {
            SourceTransform::Translation { sx, sy, tx, ty } => [sx - tx, sy - ty],
            SourceTransform::Perspective { .. } => {
                let source = display_to_pre_geometry_normalized_oriented_unclamped(
                    spot.source_point.x,
                    spot.source_point.y,
                    width,
                    height,
                    transform,
                    exif_orientation,
                );
                match source {
                    Some(source) => [
                        (source.0 - target_x) * (width - 1) as f32,
                        (source.1 - target_y) * (height - 1) as f32,
                    ],
                    None => [0.0, 0.0],
                }
            }
        };
        Ok(Some(ResolvedSpot {
            target: (tx, ty),
            dabs,
            x0,
            y0,
            x1,
            y1,
            matrix: source_transform.matrix_or_translation(),
            translation,
            fill,
        }))
    }

    pub(crate) fn peak_bytes(&self, width: u32, height: u32) -> u64 {
        let frame_bytes = u64::from(width) * u64::from(height) * 16;
        let tile_ranges = u64::from(width.div_ceil(16))
            * u64::from(height.div_ceil(16))
            * std::mem::size_of::<[u32; 2]>() as u64;
        self.spots
            .iter()
            .map(|spot| {
                let mut dabs = brush::resolve_dabs(
                    spot,
                    width,
                    height,
                    &self.transform,
                    self.scale,
                    self.exif_orientation,
                );
                if dabs.is_empty()
                    && let Some(dab) = brush::resolve_target_dab(
                        spot,
                        width,
                        height,
                        &self.transform,
                        self.scale,
                        self.exif_orientation,
                    )
                {
                    dabs.push(dab);
                }
                let index_count = dabs
                    .iter()
                    .map(|&dab| {
                        let bounds = dab.bounds();
                        let columns = ((bounds.2 - bounds.0).max(0.0) / 16.0).ceil() as u64 + 2;
                        let rows = ((bounds.3 - bounds.1).max(0.0) / 16.0).ceil() as u64 + 2;
                        columns.saturating_mul(rows)
                    })
                    .sum::<u64>();
                // A removal's fill over its window.
                let fill_bytes = (spot.mode == RetouchMode::Remove)
                    .then(|| self.resolve_spot(spot, (width, height)).ok().flatten())
                    .flatten()
                    .and_then(|resolved| Some((resolved.fill?, resolved.patch())))
                    .map_or(0, |(window, patch)| {
                        super::retouch_fill::bytes(window, patch)
                    });
                // Source RGBA + field RGBA + mask f32 are live beside the
                // resident frame, with the heal's coarser levels (a third more
                // field and mask). Dab and tile metadata are uploaded once and
                // never mapped during the solve.
                frame_bytes
                    .saturating_add(u64::from(width) * u64::from(height) * 43)
                    .saturating_add(fill_bytes)
                    .saturating_add(tile_ranges)
                    .saturating_add(dabs.len() as u64 * std::mem::size_of::<GpuDab>() as u64)
                    .saturating_add(index_count * std::mem::size_of::<u32>() as u64)
            })
            .max()
            .unwrap_or(frame_bytes)
    }
}

pub(crate) fn resolve(
    spots: &[RetouchSpot],
    transform: &TransformSettings,
    scale: DetailScale,
    exif_orientation: Option<u16>,
) -> Option<Payload> {
    let spots = spots
        .iter()
        .filter(|spot| spot.enabled && spot.opacity > 0.0)
        .map(RetouchSpot::sanitized)
        .collect::<Vec<_>>();
    (!spots.is_empty()).then_some(Payload {
        spots,
        transform: *transform,
        scale,
        exif_orientation,
        window: None,
        fills: None,
    })
}

struct Pipelines {
    gather: wgpu::ComputePipeline,
    level_sor: wgpu::ComputePipeline,
    restrict_level: wgpu::ComputePipeline,
    prolong_level: wgpu::ComputePipeline,
    blend: wgpu::ComputePipeline,
}

fn pipelines(ctx: &GpuContext) -> Result<&'static Pipelines, String> {
    static PIPELINES: crate::gpu::context::DeviceCell<Result<Pipelines, String>> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES
        .get_or_init(ctx, || {
            let validation = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module = plumbing::module(
                &ctx.device,
                "redlnx-gpu-retouch",
                include_str!("../shaders/retouch.wgsl"),
            );
            let pipelines = Pipelines {
                gather: plumbing::pipeline(&ctx.device, &module, "gather"),
                level_sor: plumbing::pipeline(&ctx.device, &module, "level_sor"),
                restrict_level: plumbing::pipeline(&ctx.device, &module, "restrict_level"),
                prolong_level: plumbing::pipeline(&ctx.device, &module, "prolong_level"),
                blend: plumbing::pipeline(&ctx.device, &module, "blend"),
            };
            match pollster::block_on(validation.pop()) {
                Some(error) => Err(format!("retouch GPU pipeline validation error: {error}")),
                None => Ok(pipelines),
            }
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    roi: [u32; 4],
    geometry: [f32; 4],
    controls: [f32; 4],
    h0: [f32; 4],
    h1: [f32; 4],
    h2: [f32; 4],
    translation: [f32; 4],
    info: [u32; 4],
    origin: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuDab {
    geometry: [f32; 4],
    inverse0: [f32; 4],
    inverse1: [f32; 4],
    inverse2: [f32; 4],
}

fn storage_buffer(
    device: &wgpu::Device,
    label: &str,
    bytes: u64,
    usage: wgpu::BufferUsages,
) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | usage,
            mapped_at_creation: false,
        },
    )
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    entries: &[(u32, &wgpu::Buffer)],
    label: &str,
) -> wgpu::BindGroup {
    let entries = entries
        .iter()
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: buffer.as_entire_binding(),
        })
        .collect::<Vec<_>>();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

/// The gains on the edge of a removal's dabs, on each dab before its flow: narrow
/// where the fill differs from the photo, and as soft as it may be where it does
/// not. A wider edge would show threads of what is removed.
const NARROW_EDGE_GAIN: f32 = 4.0;
const SOFT_EDGE_GAIN: f32 = 2.0;
/// Dispatches a submission holds at most: a driver ends one that runs too long.
const STEPS_PER_SUBMISSION: usize = 64;

/// A spot's fill seed: its id hashed (FNV-1a), so each removal keeps its
/// own fill across renders; kept as the bits of a float in [1, 2), which the
/// shader reads back exactly.
fn seed_of(id: &str) -> u32 {
    let hash = id.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    hash & 0x007f_ffff | 0x3f80_0000
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LevelParams {
    fine: [u32; 4],
    coarse: [u32; 4],
    relax: [f32; 4],
}

struct MembraneStep {
    pipeline: &'static wgpu::ComputePipeline,
    bind: usize,
    groups: (u32, u32),
}

/// The heal's multigrid over level 0 (`field`, `mask`, `size`), as
/// [`membrane::solve`] runs it: the coarser levels' buffers, their bind groups
/// and the dispatches in order.
struct Membrane {
    _levels: Vec<(wgpu::Buffer, wgpu::Buffer)>,
    binds: Vec<wgpu::BindGroup>,
    steps: Vec<MembraneStep>,
}

fn membrane_steps(
    ctx: &GpuContext,
    pl: &'static Pipelines,
    field: &wgpu::Buffer,
    mask: &wgpu::Buffer,
    size: (u32, u32),
) -> Result<Membrane, String> {
    let device = &ctx.device;
    let sizes = membrane::levels(size.0, size.1);
    let mut levels = Vec::with_capacity(sizes.len() - 1);
    for &(w, h) in &sizes[1..] {
        let pixels = u64::from(w) * u64::from(h);
        levels.push((
            storage_buffer(
                device,
                "retouch-level-field",
                pixels * 16,
                wgpu::BufferUsages::empty(),
            )?,
            storage_buffer(
                device,
                "retouch-level-mask",
                pixels * 4,
                wgpu::BufferUsages::empty(),
            )?,
        ));
    }
    let buffers = |level: usize| {
        if level == 0 {
            (field, mask)
        } else {
            (&levels[level - 1].0, &levels[level - 1].1)
        }
    };
    let groups = |(w, h): (u32, u32)| (w.div_ceil(16), h.div_ceil(16));
    let (mut binds, mut steps) = (Vec::new(), Vec::new());
    let uniform = |level: usize, parity: u32, omega: f32| {
        let coarse = sizes.get(level + 1).copied().unwrap_or((0, 0));
        plumbing::create_buffer_init_checked(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("retouch-level-params"),
                contents: bytemuck::bytes_of(&LevelParams {
                    fine: [sizes[level].0, sizes[level].1, parity, 0],
                    coarse: [coarse.0, coarse.1, 0, 0],
                    relax: [omega, 0.0, 0.0, 0.0],
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        )
    };
    let sweeps = |binds: &mut Vec<wgpu::BindGroup>,
                  steps: &mut Vec<MembraneStep>,
                  level: usize,
                  omega: f32,
                  count: u32|
     -> Result<(), String> {
        let (f, m) = buffers(level);
        let first = binds.len();
        for parity in 0..2 {
            let params = uniform(level, parity, omega)?;
            binds.push(bind(
                device,
                &pl.level_sor,
                &[(16, &params), (17, f), (18, m)],
                "retouch-level-sor-bind",
            ));
        }
        for _ in 0..count {
            for parity in 0..2 {
                steps.push(MembraneStep {
                    pipeline: &pl.level_sor,
                    bind: first + parity,
                    groups: groups(sizes[level]),
                });
            }
        }
        Ok(())
    };
    let last = sizes.len() - 1;
    for level in 0..last {
        let params = uniform(level, 0, 0.0)?;
        let ((f, m), (cf, cm)) = (buffers(level), buffers(level + 1));
        binds.push(bind(
            device,
            &pl.restrict_level,
            &[(16, &params), (19, f), (20, m), (21, cf), (22, cm)],
            "retouch-restrict-bind",
        ));
        steps.push(MembraneStep {
            pipeline: &pl.restrict_level,
            bind: binds.len() - 1,
            groups: groups(sizes[level + 1]),
        });
    }
    let (cw, ch) = sizes[last];
    sweeps(
        &mut binds,
        &mut steps,
        last,
        membrane::COARSE_OMEGA,
        membrane::coarse_sweeps(cw, ch),
    )?;
    for level in (0..last).rev() {
        let params = uniform(level, 0, 0.0)?;
        let ((f, m), (cf, _)) = (buffers(level), buffers(level + 1));
        binds.push(bind(
            device,
            &pl.prolong_level,
            &[(16, &params), (20, m), (21, cf), (23, f)],
            "retouch-prolong-bind",
        ));
        steps.push(MembraneStep {
            pipeline: &pl.prolong_level,
            bind: binds.len() - 1,
            groups: groups(sizes[level]),
        });
        sweeps(
            &mut binds,
            &mut steps,
            level,
            membrane::FINE_OMEGA,
            membrane::FINE_SWEEPS,
        )?;
    }
    Ok(Membrane {
        _levels: levels,
        binds,
        steps,
    })
}

fn tile_bins(
    dabs: &[brush::Dab],
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
) -> (Vec<[u32; 2]>, Vec<u32>) {
    let columns = width.div_ceil(16);
    let rows = height.div_ceil(16);
    let mut bins = vec![Vec::<u32>::new(); (columns * rows) as usize];
    for (index, &dab) in dabs.iter().enumerate() {
        let bounds = dab.bounds();
        let min_tile_x = (((bounds.0 - x0 as f32).max(0.0) as u32) / 16).min(columns - 1);
        let max_tile_x = (((bounds.2 - x0 as f32).max(0.0) as u32) / 16).min(columns - 1);
        let min_tile_y = (((bounds.1 - y0 as f32).max(0.0) as u32) / 16).min(rows - 1);
        let max_tile_y = (((bounds.3 - y0 as f32).max(0.0) as u32) / 16).min(rows - 1);
        for tile_y in min_tile_y..=max_tile_y {
            for tile_x in min_tile_x..=max_tile_x {
                bins[(tile_y * columns + tile_x) as usize].push(index as u32);
            }
        }
    }
    let mut ranges = Vec::with_capacity(bins.len());
    let mut indices = Vec::new();
    for bin in bins {
        let start = indices.len() as u32;
        indices.extend(bin);
        ranges.push([start, indices.len() as u32 - start]);
    }
    if indices.is_empty() {
        indices.push(0);
    }
    (ranges, indices)
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: &Payload,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let (canvas, buffer) = payload.window.unwrap_or((
        (frame.width, frame.height),
        FrameRegion::full((frame.width, frame.height)),
    ));
    if buffer.extent() != (frame.width, frame.height) {
        return Err("retouch region changed after planning".to_owned());
    }
    // The corrections applied so far, as a later removal depends on them: where
    // each wrote on the reference canvas, and what it did there.
    let removal = |spot: &RetouchSpot| spot.mode == RetouchMode::Remove;
    let fills = payload
        .fills
        .as_ref()
        .filter(|_| payload.spots.iter().any(removal));
    let mut done: Vec<(FrameRegion, [u8; 32])> = Vec::new();
    for spot in &payload.spots {
        let Some(resolved) = payload.resolve_spot(spot, canvas)? else {
            continue;
        };
        let reference = match fills {
            Some(_) => payload.resolve_spot(spot, reference_canvas(canvas))?,
            None => None,
        };
        // What it depends on: the corrections that wrote where it reads, through
        // which it depends on theirs.
        let read = reference.as_ref().and_then(|spot| {
            let source = spot.source_region(reference_canvas(canvas))?;
            Some([source, spot.patch()].map(read_surely))
        });
        let upstream = done
            .iter()
            .filter(|(patch, _)| {
                read.is_none_or(|read| read.into_iter().any(|read| intersects(read, *patch)))
            })
            .map(|(_, mark)| *mark)
            .collect::<Vec<_>>();
        let kept = fills.filter(|_| removal(spot)).map(|fills| {
            let key = retouch_fills::fill_key(
                spot,
                &payload.transform,
                payload.exif_orientation,
                &upstream,
            );
            (fills, key)
        });
        // A regional run writes only patches its buffer holds whole, with what
        // they read: any other spot writes nothing the region needs
        // (`source_region`).
        let held = buffer.contains(&resolved.patch())
            && resolved.fill.is_none_or(|window| buffer.contains(&window));
        let followed = if held {
            apply_spot(ctx, frame, spot, &resolved, canvas, buffer.origin(), kept)?
        } else {
            kept.and_then(|(fills, key)| fills.kept(&spot.id, &key, canvas))
                .map(|map| map.mark)
        };
        if let Some(reference) = reference {
            let mut mark = blake3::Hasher::new();
            mark.update(format!("{spot:?}").as_bytes());
            mark.update(bytemuck::cast_slice(&upstream));
            mark.update(followed.as_ref().map_or(&[], |map| map.as_slice()));
            done.push((reference.patch(), *mark.finalize().as_bytes()));
        }
    }
    Ok(())
}

/// A copy-map offset pair as kept; `NO_COPY` for none, or for an offset the
/// kept form cannot hold.
fn narrow(&[dx, dy]: &[u32; 2]) -> [i16; 2] {
    match (i16::try_from(dx as i32), i16::try_from(dy as i32)) {
        (Ok(dx), Ok(dy)) if dx != NO_COPY => [dx, dy],
        _ => [NO_COPY; 2],
    }
}

pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    spots: &[RetouchSpot],
    transform: &TransformSettings,
) -> Result<(), String> {
    let Some(payload) = resolve(spots, transform, DetailScale::NATIVE, None) else {
        return Ok(());
    };
    let frame = GpuImage::upload(ctx, image)?;
    apply_resident(ctx, &frame, &payload)?;
    frame.download_into(ctx, image)?;
    Ok(())
}

/// Applies one spot; the mark of the map a removal followed.
fn apply_spot(
    ctx: &GpuContext,
    frame: &GpuImage,
    spot: &RetouchSpot,
    resolved: &ResolvedSpot,
    canvas: (u32, u32),
    origin: (u32, u32),
    kept: Option<(&RetouchFills, [u8; 32])>,
) -> Result<Option<[u8; 32]>, String> {
    let ResolvedSpot {
        target: (tx, ty),
        ref dabs,
        x0,
        y0,
        x1,
        y1,
        matrix: h,
        translation,
        fill,
    } = *resolved;
    let (pw, ph) = (x1 - x0, y1 - y0);
    let tile_cols = pw.div_ceil(16);
    let tile_rows = ph.div_ceil(16);
    let (ranges, indices) = tile_bins(dabs, x0, y0, pw, ph);
    let params = Params {
        dims: [frame.width, frame.height, canvas.0, canvas.1],
        roi: [x0, y0, pw, ph],
        geometry: [
            tx,
            ty,
            (spot.mode == RetouchMode::RedEye) as u8 as f32,
            spot.feather,
        ],
        controls: [
            spot.opacity,
            matches!(spot.mode, RetouchMode::Heal | RetouchMode::Remove) as u8 as f32,
            1.0,
            0.0,
        ],
        h0: [h[0][0], h[0][1], h[0][2], 0.0],
        h1: [h[1][0], h[1][1], h[1][2], 0.0],
        h2: [h[2][0], h[2][1], h[2][2], 0.0],
        translation: [translation[0], translation[1], 0.0, 0.0],
        info: [dabs.len() as u32, tile_cols, tile_rows, 0],
        origin: [origin.0, origin.1, 0, 0],
    };
    let device = &ctx.device;
    let pl = pipelines(ctx)?;
    let uniform_of = |params: &Params| {
        plumbing::create_buffer_init_checked(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("retouch-params"),
                contents: bytemuck::bytes_of(params),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        )
    };
    let uniform = uniform_of(&params)?;
    let patch_bytes = u64::from(pw) * u64::from(ph) * 16;
    let source = storage_buffer(
        device,
        "retouch-source",
        patch_bytes,
        wgpu::BufferUsages::empty(),
    )?;
    let field_a = storage_buffer(
        device,
        "retouch-field-a",
        patch_bytes,
        wgpu::BufferUsages::empty(),
    )?;
    let mask = storage_buffer(
        device,
        "retouch-mask",
        patch_bytes / 4,
        wgpu::BufferUsages::empty(),
    )?;
    let gpu_dabs = dabs
        .iter()
        .map(|dab| GpuDab {
            geometry: [dab.x, dab.y, dab.alpha, 0.0],
            inverse0: [
                dab.pre_to_local[0][0],
                dab.pre_to_local[0][1],
                dab.pre_to_local[0][2],
                0.0,
            ],
            inverse1: [
                dab.pre_to_local[1][0],
                dab.pre_to_local[1][1],
                dab.pre_to_local[1][2],
                0.0,
            ],
            inverse2: [
                dab.pre_to_local[2][0],
                dab.pre_to_local[2][1],
                dab.pre_to_local[2][2],
                0.0,
            ],
        })
        .collect::<Vec<_>>();
    let dab_buffer = plumbing::create_buffer_init_checked(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("retouch-dabs"),
            contents: bytemuck::cast_slice(&gpu_dabs),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let range_buffer = plumbing::create_buffer_init_checked(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("retouch-tile-ranges"),
            contents: bytemuck::cast_slice(&ranges),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let index_buffer = plumbing::create_buffer_init_checked(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("retouch-tile-indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )?;
    let groups = [pw.div_ceil(16), ph.div_ceil(16), 1_u32, 0, 0, 0];
    let gather_into = |uniform: &wgpu::Buffer, mask: &wgpu::Buffer| {
        bind(
            device,
            &pl.gather,
            &[
                (0, uniform),
                (1, &frame.buf),
                (2, &source),
                (3, &field_a),
                (4, mask),
                (5, &dab_buffer),
                (6, &range_buffer),
                (7, &index_buffer),
            ],
            "retouch-gather-bind",
        )
    };
    // A removal gathers its coverage twice: as soft as asked, then with its edge
    // kept narrow.
    let soft = fill
        .map(|_| {
            storage_buffer(
                device,
                "retouch-soft-mask",
                patch_bytes / 4,
                wgpu::BufferUsages::empty(),
            )
        })
        .transpose()?;
    let mut gathers = Vec::with_capacity(2);
    if let Some(soft) = &soft {
        for (gain, mask) in [(SOFT_EDGE_GAIN, soft), (NARROW_EDGE_GAIN, &mask)] {
            let mut params = params;
            params.controls[2] = gain;
            gathers.push(gather_into(&uniform_of(&params)?, mask));
        }
    } else {
        gathers.push(gather_into(&uniform, &mask));
    }
    // A removal fills its hole into the source; a heal solves its field on the
    // coverage.
    let map = kept.and_then(|(fills, key)| fills.kept(&spot.id, &key, canvas));
    let filled = fill
        .zip(soft.as_ref())
        .map(|(window, soft)| {
            super::retouch_fill::record(
                ctx,
                &super::retouch_fill::Spot {
                    frame: &frame.buf,
                    frame_size: (frame.width, frame.height),
                    frame_origin: origin,
                    canvas,
                    patch: FrameRegion::new(x0, y0, pw, ph),
                    window,
                    mask: &mask,
                    soft,
                    source: &source,
                    field: &field_a,
                    thickness: brush::half_thickness(dabs, [x0, y0, x1, y1]),
                    seed: seed_of(&spot.id),
                    kept: map.as_deref(),
                },
            )
        })
        .transpose()?;
    let membrane = (spot.mode == RetouchMode::Heal)
        .then(|| membrane_steps(ctx, pl, &field_a, &mask, (pw, ph)))
        .transpose()?;
    let blend = bind(
        device,
        &pl.blend,
        &[
            (0, &uniform),
            (12, &frame.buf),
            (13, &source),
            (14, &field_a),
            (15, &mask),
        ],
        "retouch-blend-bind",
    );

    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let mut steps = gathers
        .iter()
        .map(|gather| (&pl.gather, gather, (groups[0], groups[1])))
        .collect::<Vec<_>>();
    if let Some(filled) = &filled {
        let fill = filled.steps.iter();
        steps.extend(fill.map(|step| (step.pipeline, &filled.binds[step.bind], step.groups)));
    }
    if let Some(membrane) = &membrane {
        let heal = membrane.steps.iter();
        steps.extend(heal.map(|step| (step.pipeline, &membrane.binds[step.bind], step.groups)));
    }
    steps.push((&pl.blend, &blend, (groups[0], groups[1])));
    // Spots stay sequential through queue order: the next spot is recorded
    // while this one runs.
    for steps in steps.chunks(STEPS_PER_SUBMISSION) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("retouch-encoder"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("retouch-pass"),
                timestamp_writes: None,
            });
            for (pipeline, bind, groups) in steps {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, *bind, &[]);
                pass.dispatch_workgroups(groups.0, groups.1, 1);
            }
        }
        ctx.queue.submit(std::iter::once(encoder.finish()));
    }
    let oom = pollster::block_on(oom.pop());
    let validation = pollster::block_on(validation.pop());
    if let Some(error) = oom {
        return Err(format!("retouch GPU out of memory: {error}"));
    }
    if let Some(error) = validation {
        return Err(format!("retouch GPU validation error: {error}"));
    }
    // A search's map is kept: every later render follows it.
    let found = filled.as_ref().and_then(|fill| fill.found.as_ref());
    let (Some(found), Some((fills, key))) = (found, kept) else {
        return Ok(map.map(|map| map.mark));
    };
    let cells = found.patch[2] as usize * found.patch[3] as usize;
    match plumbing::download_u32(ctx, &found.offsets, cells * 2) {
        Ok(values) => {
            let offsets = values.as_chunks::<2>().0.iter().map(narrow).collect();
            let map = FillMap::new(canvas, found.step, found.patch, offsets);
            let mark = map.mark;
            fills.record(&spot.id, key, map);
            Ok(Some(mark))
        }
        Err(error) => {
            redlnx_common::trace_event!(
                "retouch_fill_not_kept",
                "error={}",
                redlnx_common::trace::quoted(&error.to_string())
            );
            Ok(None)
        }
    }
}

#[cfg(test)]
#[path = "retouch_tests.rs"]
mod tests;
