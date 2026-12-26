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
// The content-aware fill of a Remove spot (see `shaders/retouch_fill.wgsl`):
// the window it samples, its pyramid, the map it finds and how a canvas follows
// it, recorded into the spot's compute pass.

use bytemuck::{Pod, Zeroable};

use crate::frame_context::FrameRegion;
use crate::gpu::context::GpuContext;
use crate::retouch_fills::FillMap;

use super::super::plumbing;

/// Patch radius (7x7 patches), and the weight of the texture features
/// against the colour, as Newson et al. set them (λ = 50, its square root on
/// the features).
const PATCH_RADIUS: u32 = 3;
const FEATURE_WEIGHT: f32 = 7.071_068;
/// EM iterations (match, then vote) on the coarsest level and on the others.
const COARSE_ITERATIONS: u32 = 8;
const FINE_ITERATIONS: u32 = 3;
/// A level keeps at least two patches of photo beside the hole, for its sources.
const MIN_LEVEL_ROOM: u32 = 2 * (2 * PATCH_RADIUS + 1);
/// A level keeps at least three patches a side.
const MIN_LEVEL_SIDE: u32 = 3 * (2 * PATCH_RADIUS + 1);
/// The longest side of the level the search ends on, in cells: a larger window
/// is searched on its cells of 2, 4, ... canvas pixels a side.
const MAX_SEARCH_SIDE: u32 = 1024;
/// The window's side, as fractions of the canvas's long side: never under the
/// first, and not over the second unless the patch itself is.
const MIN_WINDOW: f64 = 0.08;
const MAX_WINDOW: f64 = 0.35;
/// The window's side is at least this many times the patch's.
const SURROUND: f64 = 2.5;
/// How far from the seams their correction reaches, in canvas pixels, and the
/// sweeps that settle it over that length.
const SEAM_REACH: std::ops::RangeInclusive<f32> = 4.0..=96.0;
const SWEEPS_PER_REACH: f32 = 3.5;
/// The samples along the canvas's long side at which the edge compares the fill
/// with the photo.
const EDGE_SAMPLES: u32 = 1024;
/// Most pixels of a coarsest level whose onion peel searches every source:
/// each front pixel's thread walks them all. A larger level peels with the
/// neighbours' sources and random ones.
const PEEL_EXHAUSTIVE: u64 = 64 * 64;

/// The square a fill samples: side `4·√(w·h)` on the patch's centre, slid inside
/// the canvas, never shorter than the patch and a border. It is the same share of
/// the photo on every canvas, so what one copies from every other can reach. Its
/// corner sits on the grid of [`cell`].
pub(super) fn window(patch: FrameRegion, canvas: (u32, u32)) -> FrameRegion {
    let long = f64::from(canvas.0.max(canvas.1));
    let (w, h) = (f64::from(patch.width), f64::from(patch.height));
    let side = (4.0 * (w * h).sqrt())
        .clamp(MIN_WINDOW * long, MAX_WINDOW * long)
        .max(SURROUND * w.max(h))
        .ceil() as u32;
    let span = |start: u32, extent: u32, limit: u32| {
        let length = side.min(limit);
        let centre = start + extent / 2;
        let from = centre.saturating_sub(length / 2).min(limit - length);
        (from, length)
    };
    let (x0, width) = span(patch.x0, patch.width, canvas.0);
    let (y0, height) = span(patch.y0, patch.height, canvas.1);
    let step = cell(width, height);
    let (x, y) = (x0 / step * step, y0 / step * step);
    FrameRegion::new(x, y, x0 + width - x, y0 + height - y)
}

/// The canvas pixels a side of one searched cell of a `width` x `height` window.
fn cell(width: u32, height: u32) -> u32 {
    width
        .max(height)
        .div_ceil(MAX_SEARCH_SIDE)
        .next_power_of_two()
}

/// The window's level sizes, finest first: as many as take the hole down to
/// about two patches thick (Newson's `log2(2·No/N)`, `No` its half thickness
/// in pixels), while a level keeps [`MIN_LEVEL_SIDE`].
fn levels(window: (u32, u32), room: u32, thickness: f32) -> Vec<(u32, u32)> {
    let side = (2 * PATCH_RADIUS + 1) as f32;
    let want = (2.0 * thickness / side).log2().ceil().max(1.0) as usize;
    let mut sizes = vec![window];
    while sizes.len() < want {
        let (w, h) = sizes[sizes.len() - 1];
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        if cw.min(ch) < MIN_LEVEL_SIDE || room >> sizes.len() < MIN_LEVEL_ROOM {
            break;
        }
        sizes.push((cw, ch));
    }
    sizes
}

struct Pipelines {
    load: wgpu::ComputePipeline,
    feature_rows: wgpu::ComputePipeline,
    feature_columns: wgpu::ComputePipeline,
    downsample: wgpu::ComputePipeline,
    roles: wgpu::ComputePipeline,
    peel: wgpu::ComputePipeline,
    peel_commit: wgpu::ComputePipeline,
    seed_field: wgpu::ComputePipeline,
    upsample_field: wgpu::ComputePipeline,
    upsample_fill: wgpu::ComputePipeline,
    match_step: wgpu::ComputePipeline,
    refresh_costs: wgpu::ComputePipeline,
    vote: wgpu::ComputePipeline,
    copy_best: wgpu::ComputePipeline,
    follow: wgpu::ComputePipeline,
    seam_steps: wgpu::ComputePipeline,
    seam_sweep: wgpu::ComputePipeline,
    soften_edge: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
}

fn pipelines(ctx: &GpuContext) -> Result<&'static Pipelines, String> {
    static PIPELINES: crate::gpu::context::DeviceCell<Result<Pipelines, String>> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES
        .get_or_init(ctx, || {
            let validation = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module = plumbing::module(
                &ctx.device,
                "redlnx-gpu-retouch-fill",
                include_str!("../shaders/retouch_fill.wgsl"),
            );
            let pipeline = |entry| plumbing::pipeline(&ctx.device, &module, entry);
            let pipelines = Pipelines {
                load: pipeline("load"),
                feature_rows: pipeline("feature_rows"),
                feature_columns: pipeline("feature_columns"),
                downsample: pipeline("downsample"),
                roles: pipeline("roles"),
                peel: pipeline("peel"),
                peel_commit: pipeline("peel_commit"),
                seed_field: pipeline("seed_field"),
                upsample_field: pipeline("upsample_field"),
                upsample_fill: pipeline("upsample_fill"),
                match_step: pipeline("match_step"),
                refresh_costs: pipeline("refresh_costs"),
                vote: pipeline("vote"),
                copy_best: pipeline("copy_best"),
                follow: pipeline("follow"),
                seam_steps: pipeline("seam_steps"),
                seam_sweep: pipeline("seam_sweep"),
                soften_edge: pipeline("soften_edge"),
                finish: pipeline("finish"),
            };
            match pollster::block_on(validation.pop()) {
                Some(error) => Err(format!("retouch fill pipeline validation error: {error}")),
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
struct FillParams {
    dims: [u32; 4],
    other: [u32; 4],
    place: [u32; 4],
    spot_rect: [u32; 4],
    controls: [f32; 4],
    map: [f32; 4],
    map_size: [u32; 4],
}

/// One level's buffers.
struct Level {
    size: (u32, u32),
    colour: wgpu::Buffer,
    feature: wgpu::Buffer,
    hole: wgpu::Buffer,
    role: wgpu::Buffer,
    nnf: [wgpu::Buffer; 2],
    cost: [wgpu::Buffer; 2],
}

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub(super) pipeline: &'static wgpu::ComputePipeline,
    pub(super) bind: usize,
    pub(super) groups: (u32, u32),
}

/// The fill's buffers, bind groups and dispatches; the dispatches end with
/// the spot's source and mask written.
pub(super) struct Fill {
    _levels: Vec<Level>,
    _extra: Vec<wgpu::Buffer>,
    pub(super) binds: Vec<wgpu::BindGroup>,
    pub(super) steps: Vec<Step>,
    /// The map a search ends with (`[i32; 2]` per cell), to keep.
    pub(super) found: Option<Found>,
}

/// A searched map before it is read back: [`FillMap`] but for its offsets.
pub(super) struct Found {
    pub(super) offsets: wgpu::Buffer,
    pub(super) step: u32,
    pub(super) patch: [u32; 4],
}

/// The spot's patch and buffers the fill reads and writes.
pub(super) struct Spot<'a> {
    pub(super) frame: &'a wgpu::Buffer,
    pub(super) frame_size: (u32, u32),
    pub(super) frame_origin: (u32, u32),
    /// The canvas the patch and the window lie on.
    pub(super) canvas: (u32, u32),
    pub(super) patch: FrameRegion,
    pub(super) window: FrameRegion,
    /// The coverage with its edge kept narrow, which the fill settles, and as soft
    /// as asked.
    pub(super) mask: &'a wgpu::Buffer,
    pub(super) soft: &'a wgpu::Buffer,
    pub(super) source: &'a wgpu::Buffer,
    pub(super) field: &'a wgpu::Buffer,
    /// Half the hole's thickness, in canvas pixels.
    pub(super) thickness: f32,
    pub(super) seed: u32,
    /// The map kept for this hole; `None` searches it.
    pub(super) kept: Option<&'a FillMap>,
}

/// Uniforms, bind groups and dispatches, in the order recorded.
struct Recorder<'a> {
    device: &'a wgpu::Device,
    uniforms: Vec<wgpu::Buffer>,
    binds: Vec<wgpu::BindGroup>,
    steps: Vec<Step>,
}

impl Spot<'_> {
    /// The parameters every pass of this spot shares.
    fn params(&self, other: (u32, u32)) -> FillParams {
        FillParams {
            other: [other.0, other.1, self.frame_size.0, self.frame_size.1],
            place: [
                self.window.x0,
                self.window.y0,
                self.frame_origin.0,
                self.frame_origin.1,
            ],
            spot_rect: [
                self.patch.x0 - self.window.x0,
                self.patch.y0 - self.window.y0,
                self.patch.width,
                self.patch.height,
            ],
            ..FillParams::zeroed()
        }
    }
}

impl Recorder<'_> {
    /// Records the last `count` dispatches once more.
    fn repeat(&mut self, count: usize) {
        self.steps.extend_from_within(self.steps.len() - count..);
    }

    fn push(
        &mut self,
        pipeline: &'static wgpu::ComputePipeline,
        values: FillParams,
        entries: &[(u32, &wgpu::Buffer)],
        size: (u32, u32),
    ) -> Result<(), String> {
        let uniform = plumbing::create_buffer_init_checked(
            self.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("retouch-fill-params"),
                contents: bytemuck::bytes_of(&values),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        )?;
        let mut all = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        all.extend(
            entries
                .iter()
                .map(|(binding, buffer)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                }),
        );
        self.binds
            .push(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("retouch-fill-bind"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &all,
            }));
        self.uniforms.push(uniform);
        self.steps.push(Step {
            pipeline,
            bind: self.binds.len() - 1,
            groups: (size.0.div_ceil(16), size.1.div_ceil(16)),
        });
        Ok(())
    }
}

/// The level's buffers under the bindings `wanted`, its live field `current`
/// at 19/20 and the other at 21/22.
fn level_binds<'a>(
    level: &'a Level,
    current: usize,
    wanted: &[u32],
) -> Vec<(u32, &'a wgpu::Buffer)> {
    [
        (15, &level.colour),
        (16, &level.feature),
        (17, &level.hole),
        (18, &level.role),
        (19, &level.nnf[current]),
        (20, &level.cost[current]),
        (21, &level.nnf[1 - current]),
        (22, &level.cost[1 - current]),
    ]
    .into_iter()
    .filter(|(binding, _)| wanted.contains(binding))
    .collect()
}

/// The fill of `spot`: the map of where it copies from, searched when none is
/// kept, followed on this canvas, and its seams closed.
pub(super) fn record(ctx: &GpuContext, spot: &Spot<'_>) -> Result<Fill, String> {
    let device = &ctx.device;
    let pl = pipelines(ctx)?;
    let mut rec = Recorder {
        device,
        uniforms: Vec::new(),
        binds: Vec::new(),
        steps: Vec::new(),
    };
    let (levels, found) = match spot.kept {
        Some(_) => (Vec::new(), None),
        None => {
            let (levels, found) = search(ctx, pl, &mut rec, spot)?;
            (levels, Some(found))
        }
    };
    let uploaded = spot
        .kept
        .map(|map| {
            let offsets = map
                .offsets
                .iter()
                .map(|&[dx, dy]| [i32::from(dx), i32::from(dy)]);
            plumbing::create_buffer_init_checked(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some("retouch-fill-given-map"),
                    contents: bytemuck::cast_slice(&offsets.collect::<Vec<_>>()),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )
        })
        .transpose()?;
    let (offsets, canvas, step, cells) = match (spot.kept, &uploaded, &found) {
        (Some(map), Some(uploaded), _) => (uploaded, map.canvas, map.step, map.patch),
        (_, _, Some(found)) => (&found.offsets, spot.canvas, found.step, found.patch),
        _ => return Err("retouch fill without a map".to_owned()),
    };
    let patch = (spot.patch.width, spot.patch.height);
    let pixels = u64::from(patch.0) * u64::from(patch.1);
    let storage = |label: &str, bytes: u64| storage(device, label, bytes);
    let placed = storage("retouch-fill-placed", pixels * 8)?;
    let correction = storage("retouch-fill-correction", pixels * 16)?;
    let reach = spot.thickness.clamp(*SEAM_REACH.start(), *SEAM_REACH.end());
    let fade = 1.0 / (reach * reach);
    // The over-relaxation that settles a correction fading at this rate fastest.
    let jacobi = 4.0 / (4.0 + fade);
    let relax = 2.0 / (1.0 + (1.0 - jacobi * jacobi).sqrt());
    let params = |parity: u32| FillParams {
        dims: [patch.0, patch.1, 0, parity],
        controls: [relax, fade, 0.0, 0.0],
        map: [
            canvas.0 as f32 / spot.canvas.0 as f32 / step as f32,
            canvas.1 as f32 / spot.canvas.1 as f32 / step as f32,
            cells[0] as f32,
            cells[1] as f32,
        ],
        map_size: [cells[2], cells[3], 0, 0],
        ..spot.params((spot.window.width, spot.window.height))
    };
    rec.push(
        &pl.follow,
        params(0),
        &[(2, spot.mask), (32, offsets), (33, &placed)],
        patch,
    )?;
    rec.push(
        &pl.seam_steps,
        params(0),
        &[
            (1, spot.frame),
            (2, spot.mask),
            (28, spot.source),
            (29, spot.field),
            (33, &placed),
            (34, &correction),
        ],
        patch,
    )?;
    let sweep = [(29, spot.field), (34, &correction)];
    rec.push(&pl.seam_sweep, params(0), &sweep, patch)?;
    rec.push(&pl.seam_sweep, params(1), &sweep, patch)?;
    for _ in 1..(reach * SWEEPS_PER_REACH).ceil() as u32 {
        rec.repeat(2);
    }
    let long = spot.canvas.0.max(spot.canvas.1);
    rec.push(
        &pl.soften_edge,
        FillParams {
            controls: [long.div_ceil(EDGE_SAMPLES) as f32, 0.0, 0.0, 0.0],
            ..params(0)
        },
        &[
            (1, spot.frame),
            (28, spot.source),
            (29, spot.field),
            (34, &correction),
            (35, spot.mask),
            (36, spot.soft),
        ],
        patch,
    )?;
    rec.push(
        &pl.finish,
        params(0),
        &[
            (1, spot.frame),
            (28, spot.source),
            (29, spot.field),
            (34, &correction),
        ],
        patch,
    )?;
    rec.uniforms.extend([placed, correction]);
    rec.uniforms.extend(uploaded);
    Ok(Fill {
        _levels: levels,
        _extra: rec.uniforms,
        binds: rec.binds,
        steps: rec.steps,
        found,
    })
}

fn storage(device: &wgpu::Device, label: &str, bytes: u64) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes.max(16),
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        },
    )
}

/// The search of `spot`'s window: its pyramid, coarse to fine the onion peel
/// (coarsest only), PatchMatch and votes, ending with the copy map.
fn search(
    ctx: &GpuContext,
    pl: &'static Pipelines,
    rec: &mut Recorder<'_>,
    spot: &Spot<'_>,
) -> Result<(Vec<Level>, Found), String> {
    let device = &ctx.device;
    let step = cell(spot.window.width, spot.window.height);
    let thickness = spot.thickness / step as f32;
    // The widest band of the window beside the patch, where the sources are.
    let room = {
        let (window, patch) = (spot.window, spot.patch);
        let (left, top) = (patch.x0 - window.x0, patch.y0 - window.y0);
        let right = window.width - left - patch.width;
        let bottom = window.height - top - patch.height;
        left.max(top).max(right).max(bottom) / step
    };
    let sizes = levels(
        (
            spot.window.width.div_ceil(step),
            spot.window.height.div_ceil(step),
        ),
        room,
        thickness + 2.0,
    );
    // The patch's cells on the canvas's grid.
    let patch = {
        let (x0, y0) = (spot.patch.x0 / step, spot.patch.y0 / step);
        let x1 = (spot.patch.x0 + spot.patch.width).div_ceil(step);
        let y1 = (spot.patch.y0 + spot.patch.height).div_ceil(step);
        [x0, y0, x1 - x0, y1 - y0]
    };
    // Features averaged over about a coarsest cell, as Newson et al. do.
    let feature_radius = (1_u32 << (sizes.len() - 1).min(6)) as f32;
    let params = |size: (u32, u32), step: u32, other: (u32, u32), flags: f32| FillParams {
        dims: [size.0, size.1, PATCH_RADIUS, step],
        controls: [
            FEATURE_WEIGHT,
            feature_radius,
            f32::from_bits(spot.seed),
            flags,
        ],
        ..spot.params(other)
    };
    let copy_map = plumbing::create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some("retouch-fill-copy-map"),
            size: (u64::from(patch[2]) * u64::from(patch[3]) * 8).max(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        },
    )?;
    let storage = |label: &str, bytes: u64| storage(device, label, bytes);
    let mut levels = Vec::with_capacity(sizes.len());
    for &(w, h) in &sizes {
        let n = u64::from(w) * u64::from(h);
        levels.push(Level {
            size: (w, h),
            colour: storage("retouch-fill-colour", n * 16)?,
            feature: storage("retouch-fill-feature", n * 8)?,
            hole: storage("retouch-fill-hole", n * 4)?,
            role: storage("retouch-fill-role", n * 16)?,
            nnf: [
                storage("retouch-fill-nnf", n * 8)?,
                storage("retouch-fill-nnf", n * 8)?,
            ],
            cost: [
                storage("retouch-fill-cost", n * 4)?,
                storage("retouch-fill-cost", n * 4)?,
            ],
        });
    }
    let sums = storage(
        "retouch-fill-sums",
        u64::from(sizes[0].0) * u64::from(sizes[0].1) * 16,
    )?;

    let top = &levels[0];
    let base = params(top.size, 0, (0, 0), 0.0);
    rec.push(
        &pl.load,
        params(top.size, step, (spot.window.width, spot.window.height), 0.0),
        &[
            (1, spot.frame),
            (2, spot.mask),
            (3, &top.colour),
            (4, &top.hole),
        ],
        top.size,
    )?;
    rec.push(
        &pl.feature_rows,
        base,
        &[(5, &top.colour), (6, &top.hole), (7, &sums)],
        top.size,
    )?;
    rec.push(
        &pl.feature_columns,
        base,
        &[(6, &top.hole), (7, &sums), (8, &top.feature)],
        top.size,
    )?;
    for pair in levels.windows(2) {
        let (fine, coarse) = (&pair[0], &pair[1]);
        let entries = [
            (9, &fine.colour),
            (10, &fine.feature),
            (11, &fine.hole),
            (12, &coarse.colour),
            (13, &coarse.feature),
            (14, &coarse.hole),
        ];
        rec.push(
            &pl.downsample,
            params(coarse.size, 0, fine.size, 0.0),
            &entries,
            coarse.size,
        )?;
    }

    // Coarse to fine; `current` is which of a level's two fields is live.
    let mut previous: Option<(usize, usize)> = None;
    for index in (0..levels.len()).rev() {
        let level = &levels[index];
        let size = level.size;
        let mut current = 0;
        let plain = params(size, 0, (0, 0), 0.0);
        rec.push(
            &pl.roles,
            plain,
            &level_binds(level, current, &[17, 18, 19, 20]),
            size,
        )?;
        match previous {
            None => {
                // From the edge inwards, ring by ring.
                let scale = (1_u32 << (levels.len() - 1)) as f32;
                let bounded = u64::from(size.0) * u64::from(size.1) > PEEL_EXHAUSTIVE;
                for ring in 0..(thickness / scale).ceil() as u32 + 3 {
                    let values = params(size, ring, (0, 0), f32::from(u8::from(bounded)));
                    rec.push(
                        &pl.peel,
                        values,
                        &level_binds(level, current, &[15, 16, 18, 19, 21]),
                        size,
                    )?;
                    rec.push(
                        &pl.peel_commit,
                        values,
                        &level_binds(level, current, &[15, 16, 18, 19, 21]),
                        size,
                    )?;
                }
            }
            Some((coarse_index, coarse_current)) => {
                let coarse = &levels[coarse_index];
                let values = params(size, 0, coarse.size, 0.0);
                let mut entries = level_binds(level, current, &[15, 16, 17]);
                entries.extend([(24, &coarse.colour), (25, &coarse.feature)]);
                rec.push(&pl.upsample_fill, values, &entries, size)?;
                let mut entries = level_binds(level, current, &[18, 19]);
                entries.push((23, &coarse.nnf[coarse_current]));
                rec.push(&pl.upsample_field, values, &entries, size)?;
            }
        }
        let costs = [15, 16, 18, 19, 20];
        rec.push(
            &pl.seed_field,
            params(size, 1, (0, 0), 0.0),
            &level_binds(level, current, &costs),
            size,
        )?;
        if previous.is_some() {
            // A finer level rebuilt from the scaled-up matches, equally weighted.
            let values = params(size, 0, (0, 0), 1.0);
            rec.push(
                &pl.vote,
                values,
                &level_binds(level, current, &[15, 16, 17, 19, 20]),
                size,
            )?;
        }
        let iterations = if previous.is_none() {
            COARSE_ITERATIONS
        } else {
            FINE_ITERATIONS
        };
        for iteration in 0..iterations {
            rec.push(
                &pl.refresh_costs,
                plain,
                &level_binds(level, current, &costs),
                size,
            )?;
            // Jumps halving from a quarter of the level to one pixel.
            let mut jump = (size.0.max(size.1) / 4).max(1).next_power_of_two();
            while jump >= 1 {
                let values = params(size, jump, (0, 0), (iteration * 64 + jump) as f32);
                let entries = level_binds(level, current, &[15, 16, 18, 19, 20, 21, 22]);
                rec.push(&pl.match_step, values, &entries, size)?;
                current = 1 - current;
                jump /= 2;
            }
            // The finest level ends with the source of each cell's best patch.
            if index == 0 && iteration + 1 == iterations {
                let mut entries = level_binds(level, current, &[17, 19, 20]);
                entries.push((31, &copy_map));
                let values = FillParams {
                    spot_rect: [
                        patch[0] - spot.window.x0 / step,
                        patch[1] - spot.window.y0 / step,
                        patch[2],
                        patch[3],
                    ],
                    ..plain
                };
                rec.push(&pl.copy_best, values, &entries, size)?;
            } else {
                let entries = level_binds(level, current, &[15, 16, 17, 19, 20]);
                rec.push(&pl.vote, plain, &entries, size)?;
            }
        }
        previous = Some((index, current));
    }

    rec.uniforms.push(sums);
    Ok((
        levels,
        Found {
            offsets: copy_map,
            step,
            patch,
        },
    ))
}

/// Bytes the fill holds beside the spot's own buffers, for `window` and
/// `patch`.
pub(super) fn bytes(window: FrameRegion, patch: FrameRegion) -> u64 {
    // Colour, features, hole, roles, two fields and two costs per cell, the
    // feature sums on the finest level, and a third more for the coarser levels;
    // the map, where it puts each pixel and the seams' correction.
    let step = u64::from(cell(window.width, window.height));
    let cells = u64::from(window.width).div_ceil(step) * u64::from(window.height).div_ceil(step);
    cells * (16 + 8 + 4 + 16 + 16 + 8 + 16) * 4 / 3
        + u64::from(patch.width) * u64::from(patch.height) * (8 + 8 + 16)
}
