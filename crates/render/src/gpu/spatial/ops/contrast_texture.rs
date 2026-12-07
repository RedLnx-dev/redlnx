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
// GPU arm of the contrast & texture pyramid (`operators::basic::contrast_texture`,
// the reference). The level plan is the CPU's own; every level is the CPU EIGF
// on the device — box downsample, the shared three-pass box means of the plane
// and of its square, then one fit that accumulates the level's EV detail — and
// a last pass multiplies RGB. Nothing reads back. The gated variant weighs each
// level by its edge gate inside the fit, from the same box mean and variance.
//
// The levels run one after another on one set of low-resolution planes sized
// for the largest level, and a level at factor 1 box-filters the lowpass
// itself: the device holds two full planes and the largest level's.
//
// The gated variant also runs on a region of the canvas (`region_support`):
// its plan is the canvas's, its column sums are direct, and its blocks and
// bilinear taps sit on the canvas grid once the region starts on a multiple of
// every level's factor. A region may take its coarsest levels' box means from
// a whole lower-tier frame of the same canvas and edit instead
// (`Coarse::Mapped`): those levels then read no pixel beyond the region.

use crate::filters;
use crate::operators::basic::contrast_texture::{
    ContrastTextureParams, LevelPlan, Variant, eigf_scale,
};
use crate::operators::detail::DetailScale;

use super::super::super::context::GpuContext;
use super::super::plumbing::{
    self, ColumnSum, GpuImage, PassParams, PassStep, make_step, plane, planes,
};

struct Pipelines {
    luma: wgpu::ComputePipeline,
    level: wgpu::ComputePipeline,
    level_gated: wgpu::ComputePipeline,
    apply: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-contrast-texture",
            include_str!("../shaders/contrast_texture.wgsl"),
        );
        Pipelines {
            luma: plumbing::pipeline(&ctx.device, &module, "ct_luma"),
            level: plumbing::pipeline(&ctx.device, &module, "ct_level"),
            level_gated: plumbing::pipeline(&ctx.device, &module, "ct_level_gated"),
            apply: plumbing::pipeline(&ctx.device, &module, "ct_apply"),
        }
    })
}

/// The sigma, in grid samples, of the box mean of a level a whole frame keeps
/// for the regions of its canvas (`Coarse::Keep`). A region reads that grid
/// bilinearly, its samples at most a quarter of the sigma apart: across a step
/// edge the interpolated mean is off by under 0.2% of the step (h²/8 times the
/// blurred step's peak curvature, 0.24 of the step over sigma²).
const MAPPED_MIN_CELLS: f32 = 4.0;

/// The non-zero box radii of one level's low-resolution box means.
fn level_radii(ds_sigma: f32) -> Vec<usize> {
    filters::compute_box_radii_for_sigma(ds_sigma, 3)
        .into_iter()
        .filter(|&radius| radius > 0)
        .collect()
}

/// One level of a plan on a buffer of its canvas: the subsample factor, the
/// radii of its box means, its grid, and the sigma of those means in grid
/// samples.
struct Level {
    factor: usize,
    radii: Vec<usize>,
    grid: (u32, u32),
    cells: f32,
}

impl Level {
    fn len(&self) -> usize {
        self.grid.0 as usize * self.grid.1 as usize
    }

    /// Every box pass has radius 0: the grid is its own mean, variance 0.
    fn flat(&self) -> bool {
        self.radii.is_empty()
    }

    /// At factor 1 the box downsample is a copy of the lowpass: the box
    /// passes read the lowpass itself. A flat level binds its grid as the
    /// mean beside the lowpass the fit writes, so it keeps the copy.
    fn reads_lowpass(&self) -> bool {
        self.factor == 1 && !self.flat()
    }
}

/// The levels of `plan`, coarsest first, on a `dims` buffer of `canvas`.
fn plan_levels(plan: &LevelPlan, canvas: (u32, u32), dims: (u32, u32)) -> Vec<Level> {
    plan.radius
        .iter()
        .map(|&radius| {
            let (factor, cells) = eigf_scale(radius, canvas.0 as usize, canvas.1 as usize);
            Level {
                factor,
                radii: level_radii(cells),
                grid: (
                    (dims.0 as usize).div_ceil(factor) as u32,
                    (dims.1 as usize).div_ceil(factor) as u32,
                ),
                cells,
            }
        })
        .collect()
}

/// The lengths of the planes the levels share: the reduced lowpass of the
/// largest level that downsamples, and the ping, mean and mean of squares of
/// the largest level. The levels under `mapped` resample into the last two.
fn shared_lengths(levels: &[Level], mapped: usize) -> (usize, usize) {
    let reduced = levels
        .iter()
        .skip(mapped)
        .filter(|level| !level.reads_lowpass())
        .map(Level::len)
        .max()
        .unwrap_or(0);
    let grid = levels.iter().map(Level::len).max().unwrap_or(0);
    (reduced.max(1), grid.max(1))
}

/// The coarsest levels whose box mean spans `MAPPED_MIN_CELLS` grid samples.
fn kept_levels(levels: &[Level]) -> usize {
    levels
        .iter()
        .take_while(|level| !level.flat() && level.cells >= MAPPED_MIN_CELLS)
        .count()
}

/// One kept level: the box mean and mean of squares of its lowpass on its
/// `factor` grid of `extent` samples.
#[derive(Clone)]
struct LevelGrid {
    mean: wgpu::Buffer,
    correlation: wgpu::Buffer,
    extent: (u32, u32),
    factor: u32,
}

/// The coarsest levels of the gated pyramid a whole `extent` frame kept,
/// coarsest first, and the plan they were measured for.
#[derive(Clone)]
pub(crate) struct CoarseGrids {
    levels: Vec<LevelGrid>,
    extent: (u32, u32),
    params: ContrastTextureParams,
}

impl CoarseGrids {
    /// The levels a region of the same canvas and edit maps.
    pub(crate) fn levels(&self) -> usize {
        self.levels.len()
    }

    pub(crate) fn kept_for(&self, params: &ContrastTextureParams) -> bool {
        self.params == *params
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.levels
            .iter()
            .map(|level| level.mean.size() + level.correlation.size())
            .sum()
    }
}

/// Where the coarse levels of the gated pyramid take their box means.
#[derive(Clone, Copy)]
pub(crate) enum Coarse<'a> {
    /// Every level measures its own.
    Own,
    /// A whole frame measures its own and keeps its coarsest levels'.
    Keep,
    /// A region at `origin` of its canvas resamples the levels a whole
    /// lower-tier frame of the same canvas and edit kept onto its own grids.
    Mapped(&'a CoarseGrids, (u32, u32)),
}

/// The regional support `(halo, alignment)` of the gated pyramid on a
/// `canvas`. A level's output reads the two bilinear taps around its block,
/// each tap the box means `reach` low-resolution samples away, each sample one
/// `s`-pixel block: `s · (reach + 2)` canvas pixels. Every level reads the
/// previous one's plane, so the halos add up; the blocks fall on the canvas
/// grid when the region starts on a multiple of every factor.
pub(crate) fn region_support(
    params: &ContrastTextureParams,
    scale: DetailScale,
    canvas: (u32, u32),
) -> (u32, u32) {
    region_support_mapped(params, scale, canvas, 0)
}

/// [`region_support`] of a region whose `mapped` coarsest levels resample the
/// grids a whole frame kept (`Coarse::Mapped`): they read no pixel beyond the
/// region. Their factors stay in the alignment, so the resampled grids sit on
/// the canvas's and two regions map the same value at a pixel.
pub(crate) fn region_support_mapped(
    params: &ContrastTextureParams,
    scale: DetailScale,
    canvas: (u32, u32),
    mapped: usize,
) -> (u32, u32) {
    let (width, height) = (canvas.0 as usize, canvas.1 as usize);
    if params.is_identity() || width < 2 || height < 2 {
        return (0, 1);
    }
    let plan = LevelPlan::new(params, width.max(height), scale);
    plan.radius
        .iter()
        .enumerate()
        .fold((0, 1), |(halo, align), (level, &radius)| {
            let (factor, ds_sigma) = eigf_scale(radius, width, height);
            let reach: usize = level_radii(ds_sigma).iter().sum();
            let own = if level < mapped {
                0
            } else {
                (factor * (reach + 2)) as u32
            };
            (halo + own, plumbing::lcm(align, factor as u32))
        })
}

/// Device bytes [`push_steps_with`] holds at its peak on a `dims` buffer of
/// `canvas`: the full-resolution lowpass and corrections, the planes the
/// levels share (`shared_lengths`), and with `keep` the grids a whole frame
/// keeps. A mapped region holds no more.
pub(crate) fn peak_bytes(
    params: &ContrastTextureParams,
    scale: DetailScale,
    canvas: (u32, u32),
    dims: (u32, u32),
    keep: bool,
) -> u64 {
    if params.is_identity() || dims.0 < 2 || dims.1 < 2 {
        return 0;
    }
    let plan = LevelPlan::new(params, canvas.0.max(canvas.1) as usize, scale);
    let levels = plan_levels(&plan, canvas, dims);
    let (reduced, grid) = shared_lengths(&levels, 0);
    let kept: usize = if keep && canvas == dims {
        levels[..kept_levels(&levels)]
            .iter()
            .map(|level| 2 * level.len())
            .sum()
    } else {
        0
    };
    let pixels = dims.0 as usize * dims.1 as usize;
    (4 * (2 * pixels + reduced + 3 * grid + kept)) as u64
}

/// Record the pyramid on `img` in place. `canvas` is the frame `img` is a
/// region of (its own size for a whole frame): the level plan and the
/// subsample factors are the canvas's. An identity plan records nothing.
pub(crate) fn push_steps(
    ctx: &GpuContext,
    img: &GpuImage,
    params: &ContrastTextureParams,
    variant: Variant,
    scale: DetailScale,
    canvas: (u32, u32),
    steps: &mut Vec<PassStep>,
) -> Result<(), String> {
    push_steps_with(ctx, img, params, variant, scale, canvas, Coarse::Own, steps).map(drop)
}

/// [`push_steps`] whose coarse levels `coarse` keeps or maps: with
/// `Coarse::Keep` on a whole frame, the grids it keeps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_steps_with(
    ctx: &GpuContext,
    img: &GpuImage,
    params: &ContrastTextureParams,
    variant: Variant,
    scale: DetailScale,
    canvas: (u32, u32),
    coarse: Coarse<'_>,
    steps: &mut Vec<PassStep>,
) -> Result<Option<CoarseGrids>, String> {
    let width = img.width as usize;
    let height = img.height as usize;
    if params.is_identity() || width < 2 || height < 2 {
        return Ok(None);
    }
    let plan = LevelPlan::new(params, canvas.0.max(canvas.1) as usize, scale);
    let finest = plan.levels() - 1;
    let full = (img.width, img.height);
    let levels = plan_levels(&plan, canvas, full);
    let grids = match coarse {
        Coarse::Mapped(grids, origin) => Some((grids, origin)),
        Coarse::Own | Coarse::Keep => None,
    };
    let mapped = grids.map_or(0, |(grids, _)| grids.levels.len().min(levels.len()));
    // Only a whole frame's grids lie on its canvas.
    let kept = match coarse {
        Coarse::Keep if canvas == full => kept_levels(&levels),
        _ => 0,
    };
    let device = &ctx.device;
    let shared = plumbing::pipelines(ctx);
    let own = pipelines(ctx);
    // A running column sum carries the rounding history of its 64-row block,
    // which a region would not share with the canvas.
    let column = match variant.edge_gate {
        Some(_) => ColumnSum::Direct,
        None => ColumnSum::Running,
    };
    let lowpass = plane(device, width * height, "redlnx-ct-lowpass")?;
    let corrections = plane(device, width * height, "redlnx-ct-corrections")?;
    // Every pass writes the whole grid of its level before a later pass reads
    // it, so the levels share these planes in step order.
    let (reduced_len, grid_len) = shared_lengths(&levels, mapped);
    let reduced = plane(device, reduced_len, "redlnx-ct-reduced")?;
    let [ping, level_mean, level_correlation]: [_; 3] = planes(device, grid_len, "redlnx-ct-eigf")?;
    let mut keeps = Vec::with_capacity(kept);
    steps.push(make_step(
        device,
        &own.luma,
        PassParams {
            f0: plan.noise_bias[finest],
            ..PassParams::plane(full.0, full.1)
        },
        &[(1, &img.buf), (5, &lowpass)],
        full,
    )?);
    for level in (0..=finest).rev() {
        let geometry = &levels[level];
        let low = geometry.grid;
        let down = PassParams {
            w: full.0,
            h: full.1,
            dw: low.0,
            dh: low.1,
            s: geometry.factor as u32,
            ..PassParams::default()
        };
        let kept_planes: Option<[plumbing::Plane; 2]> = if level < kept {
            Some(planes(device, geometry.len(), "redlnx-ct-kept")?)
        } else {
            None
        };
        let (mean, correlation, flat): (&plumbing::Plane, &plumbing::Plane, bool) = match grids
            .filter(|_| level < mapped)
        {
            Some((grids, origin)) => {
                // The kept grid's sample u is the centre of its block on
                // the lower tier, at canvas (u + 0.5) / k - 0.5 with
                // k = extent / (canvas · factor); this grid's sample i is
                // the centre of its block, at origin + (i + 0.5)·s - 0.5.
                // On the canvas's own grid u is whole and the copy exact.
                let grid = &grids.levels[level];
                let k = |extent: u32, side: u32| extent as f32 / (side as f32 * grid.factor as f32);
                let (kx, ky) = (k(grids.extent.0, canvas.0), k(grids.extent.1, canvas.1));
                let s = geometry.factor as f32;
                let seed = PassParams {
                    w: low.0,
                    h: low.1,
                    dw: grid.extent.0,
                    dh: grid.extent.1,
                    f0: (origin.0 as f32 + 0.5 * s) * kx - 0.5,
                    f1: (origin.1 as f32 + 0.5 * s) * ky - 0.5,
                    f2: s * kx,
                    f3: s * ky,
                    ..PassParams::default()
                };
                for (source, target) in [
                    (&grid.mean, &level_mean),
                    (&grid.correlation, &level_correlation),
                ] {
                    steps.push(make_step(
                        device,
                        &shared.ll_seed,
                        seed,
                        &[(2, source), (4, target)],
                        low,
                    )?);
                }
                (&level_mean, &level_correlation, false)
            }
            None => {
                let source = if geometry.reads_lowpass() {
                    &lowpass
                } else {
                    steps.push(make_step(
                        device,
                        &shared.downsample_box,
                        down,
                        &[(2, &lowpass), (4, &reduced)],
                        low,
                    )?);
                    &reduced
                };
                if geometry.flat() {
                    (source, source, true)
                } else {
                    let (mean, correlation) = match &kept_planes {
                        Some([mean, correlation]) => (mean, correlation),
                        None => (&level_mean, &level_correlation),
                    };
                    plumbing::push_box_passes_with(
                        steps,
                        device,
                        shared,
                        source,
                        &ping,
                        mean,
                        low,
                        &geometry.radii,
                        false,
                        column,
                    )?;
                    plumbing::push_box_passes_with(
                        steps,
                        device,
                        shared,
                        source,
                        &ping,
                        correlation,
                        low,
                        &geometry.radii,
                        true,
                        column,
                    )?;
                    (mean, correlation, false)
                }
            }
        };
        let previous_bias = if level > 0 {
            plan.noise_bias[level - 1]
        } else {
            plan.noise_bias[level]
        };
        // A flat level has variance 0 and so gate 1: the ungated pass.
        let (pipeline, radius) = match plan.gate_nu(level, variant) {
            Some(nu) if !flat => (&own.level_gated, nu.to_bits()),
            _ => (&own.level, u32::from(flat)),
        };
        steps.push(make_step(
            device,
            pipeline,
            PassParams {
                radius,
                f0: plan.gain[level],
                f1: variant.feathering,
                f2: plan.noise_bias[level],
                f3: plan.noise_bias[level] - previous_bias,
                ..down
            },
            &[
                (3, mean),
                (4, correlation),
                (5, &lowpass),
                (6, &corrections),
            ],
            full,
        )?);
        if let Some([mean, correlation]) = kept_planes {
            keeps.push(LevelGrid {
                mean: mean.into_buffer(),
                correlation: correlation.into_buffer(),
                extent: low,
                factor: geometry.factor as u32,
            });
        }
    }
    steps.push(make_step(
        device,
        &own.apply,
        PassParams::plane(full.0, full.1),
        &[(1, &img.buf), (6, &corrections)],
        full,
    )?);
    if keeps.is_empty() {
        return Ok(None);
    }
    // Kept from the finest level up: coarsest first.
    keeps.reverse();
    Ok(Some(CoarseGrids {
        levels: keeps,
        extent: full,
        params: *params,
    }))
}
