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
// the window it samples, its pyramid and the dispatches, recorded into the
// spot's compute pass before the heal's membrane hides the seam.

use bytemuck::{Pod, Zeroable};

use crate::frame_context::FrameRegion;
use crate::gpu::context::GpuContext;
use crate::retouch_fills::Start;

use super::super::plumbing;

/// Patch radius (7x7 patches), and the weight of the texture features
/// against the colour, as Newson et al. set them (λ = 50, its square root on
/// the features).
const PATCH_RADIUS: u32 = 3;
const FEATURE_WEIGHT: f32 = 7.071_068;
/// EM iterations (match, then vote) on the coarsest level and on the others.
const COARSE_ITERATIONS: u32 = 8;
const FINE_ITERATIONS: u32 = 3;
/// A level keeps at least three patches a side.
const MIN_LEVEL_SIDE: u32 = 3 * (2 * PATCH_RADIUS + 1);
/// The longest side of the window searched.
const MAX_WINDOW_SIDE: u32 = 2048;
/// Most pixels of a coarsest level whose onion peel searches every source:
/// each front pixel's thread walks them all. A larger level peels with the
/// neighbours' sources and random ones.
const PEEL_EXHAUSTIVE: u64 = 64 * 64;

/// The square a fill samples: side `4·√(max(w, 50)·max(h, 50))` on the
/// patch's centre, slid inside the canvas, never shorter than the patch.
pub(super) fn window(patch: FrameRegion, canvas: (u32, u32)) -> FrameRegion {
    let (w, h) = (
        f64::from(patch.width.max(50)),
        f64::from(patch.height.max(50)),
    );
    let side = ((4.0 * (w * h).sqrt()).round() as u32).min(MAX_WINDOW_SIDE);
    let span = |start: u32, extent: u32, limit: u32| {
        let length = side.max(extent).min(limit);
        let centre = start + extent / 2;
        let from = centre.saturating_sub(length / 2).min(limit - length);
        (from, length)
    };
    let (x0, width) = span(patch.x0, patch.width, canvas.0);
    let (y0, height) = span(patch.y0, patch.height, canvas.1);
    FrameRegion::new(x0, y0, width, height)
}

/// The window's level sizes, finest first: as many as take the hole down to
/// about two patches thick (Newson's `log2(2·No/N)`, `No` its half thickness
/// in pixels), while a level keeps [`MIN_LEVEL_SIDE`].
fn levels(window: (u32, u32), thickness: f32) -> Vec<(u32, u32)> {
    let side = (2 * PATCH_RADIUS + 1) as f32;
    let want = (2.0 * thickness / side).log2().ceil().max(1.0) as usize;
    let mut sizes = vec![window];
    while sizes.len() < want {
        let (w, h) = sizes[sizes.len() - 1];
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        if cw.min(ch) < MIN_LEVEL_SIDE {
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
    seed_from_map: wgpu::ComputePipeline,
    emit: wgpu::ComputePipeline,
    emit_map: wgpu::ComputePipeline,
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
                seed_from_map: pipeline("seed_from_map"),
                emit: pipeline("emit"),
                emit_map: pipeline("emit_map"),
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

pub(super) struct Step {
    pub(super) pipeline: &'static wgpu::ComputePipeline,
    pub(super) bind: usize,
    pub(super) groups: (u32, u32),
}

/// The fill's buffers, bind groups and dispatches; the dispatches end with
/// the spot's source, field and seam mask written.
pub(super) struct Fill {
    _levels: Vec<Level>,
    _extra: Vec<wgpu::Buffer>,
    pub(super) binds: Vec<wgpu::BindGroup>,
    pub(super) steps: Vec<Step>,
    /// The patch's copy map a search ends with (`[i32; 2]` per pixel), to
    /// keep; `None` when the fill was copied again.
    pub(super) copy_map: Option<wgpu::Buffer>,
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
    pub(super) mask: &'a wgpu::Buffer,
    pub(super) source: &'a wgpu::Buffer,
    pub(super) field: &'a wgpu::Buffer,
    pub(super) seam: &'a wgpu::Buffer,
    /// Half the hole's thickness, in canvas pixels.
    pub(super) thickness: f32,
    pub(super) seed: u32,
    pub(super) start: &'a Start,
}

/// Uniforms, bind groups and dispatches, in the order recorded.
struct Recorder<'a> {
    device: &'a wgpu::Device,
    uniforms: Vec<wgpu::Buffer>,
    binds: Vec<wgpu::BindGroup>,
    steps: Vec<Step>,
}

impl Recorder<'_> {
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

/// The fill of `spot`, then the spot's buffers. A search runs its window's
/// pyramid, coarse to fine the onion peel (coarsest only), PatchMatch and
/// votes, and ends with the patch's copy map; one started from another
/// canvas's fill runs the finest level alone from it; the fill of this
/// canvas is copied again, with no search.
pub(super) fn record(ctx: &GpuContext, spot: &Spot<'_>) -> Result<Fill, String> {
    let device = &ctx.device;
    let pl = pipelines(ctx)?;
    let storage = |label: &str, bytes: u64| {
        plumbing::create_buffer_checked(
            device,
            &wgpu::BufferDescriptor {
                label: Some(label),
                size: bytes.max(16),
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            },
        )
    };
    let patch = [
        spot.patch.x0,
        spot.patch.y0,
        spot.patch.width,
        spot.patch.height,
    ];
    let given = match spot.start {
        Start::Search => None,
        Start::Copy(map) => Some(
            map.offsets
                .iter()
                .map(|&[dx, dy]| [i32::from(dx), i32::from(dy)])
                .collect::<Vec<_>>(),
        ),
        Start::Seed(map) => Some(map.resampled(spot.canvas, patch)),
    }
    .map(|offsets| {
        plumbing::create_buffer_init_checked(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("retouch-fill-given-map"),
                contents: bytemuck::cast_slice(&offsets),
                usage: wgpu::BufferUsages::STORAGE,
            },
        )
    })
    .transpose()?;
    let all_sizes = levels(
        (spot.window.width, spot.window.height),
        spot.thickness + 2.0,
    );
    // Features averaged over about a coarsest cell, as Newson et al. do; a
    // search from another fill keeps the distance of the whole pyramid.
    let feature_radius = (1_u32 << (all_sizes.len() - 1).min(6)) as f32;
    let params = |size: (u32, u32), step: u32, other: (u32, u32), flags: f32| FillParams {
        dims: [size.0, size.1, PATCH_RADIUS, step],
        other: [other.0, other.1, spot.frame_size.0, spot.frame_size.1],
        place: [
            spot.window.x0,
            spot.window.y0,
            spot.frame_origin.0,
            spot.frame_origin.1,
        ],
        spot_rect: [
            spot.patch.x0 - spot.window.x0,
            spot.patch.y0 - spot.window.y0,
            spot.patch.width,
            spot.patch.height,
        ],
        controls: [
            FEATURE_WEIGHT,
            feature_radius,
            f32::from_bits(spot.seed),
            flags,
        ],
    };
    let mut rec = Recorder {
        device,
        uniforms: Vec::new(),
        binds: Vec::new(),
        steps: Vec::new(),
    };
    if let Start::Copy(_) = spot.start {
        let Some(given) = given else {
            return Err("retouch fill copy without its map".to_owned());
        };
        rec.push(
            &pl.emit_map,
            params((spot.window.width, spot.window.height), 0, (0, 0), 0.0),
            &[
                (1, spot.frame),
                (2, spot.mask),
                (28, spot.source),
                (29, spot.field),
                (30, spot.seam),
                (32, &given),
            ],
            (spot.patch.width, spot.patch.height),
        )?;
        rec.uniforms.push(given);
        return Ok(Fill {
            _levels: Vec::new(),
            _extra: rec.uniforms,
            binds: rec.binds,
            steps: rec.steps,
            copy_map: None,
        });
    }
    let seeded = given.is_some();
    let sizes = if seeded {
        all_sizes[..1].to_vec()
    } else {
        all_sizes
    };
    let copy_map = plumbing::create_buffer_checked(
        device,
        &wgpu::BufferDescriptor {
            label: Some("retouch-fill-copy-map"),
            size: (u64::from(spot.patch.width) * u64::from(spot.patch.height) * 8).max(16),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        },
    )?;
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
        base,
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
        match (previous, given.as_ref()) {
            (None, Some(given)) => {
                // From the fill of another canvas, scaled to this one.
                let mut entries = level_binds(level, current, &[15, 16, 17, 18, 19]);
                entries.push((32, given));
                rec.push(&pl.seed_from_map, plain, &entries, size)?;
            }
            (None, None) => {
                // From the edge inwards, ring by ring.
                let scale = (1_u32 << (levels.len() - 1)) as f32;
                let bounded = u64::from(size.0) * u64::from(size.1) > PEEL_EXHAUSTIVE;
                for ring in 0..(spot.thickness / scale).ceil() as u32 + 3 {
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
            (Some((coarse_index, coarse_current)), _) => {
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
        if previous.is_some() || seeded {
            // A finer level rebuilt from the scaled-up matches, equally weighted.
            let values = params(size, 0, (0, 0), 1.0);
            rec.push(
                &pl.vote,
                values,
                &level_binds(level, current, &[15, 16, 17, 19, 20]),
                size,
            )?;
        }
        let iterations = if previous.is_none() && !seeded {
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
            // The finest level ends copying each pixel from its best patch.
            let mut entries = level_binds(level, current, &[15, 16, 17, 19, 20]);
            if index == 0 && iteration + 1 == iterations {
                entries.push((31, &copy_map));
                rec.push(&pl.copy_best, plain, &entries, size)?;
            } else {
                rec.push(&pl.vote, plain, &entries, size)?;
            }
        }
        previous = Some((index, current));
    }

    let top = &levels[0];
    let entries = [
        (1, spot.frame),
        (2, spot.mask),
        (26, &top.colour),
        (27, &top.hole),
        (28, spot.source),
        (29, spot.field),
        (30, spot.seam),
    ];
    rec.push(
        &pl.emit,
        base,
        &entries,
        (spot.patch.width, spot.patch.height),
    )?;
    rec.uniforms.push(sums);
    rec.uniforms.extend(given);
    Ok(Fill {
        _levels: levels,
        _extra: rec.uniforms,
        binds: rec.binds,
        steps: rec.steps,
        copy_map: Some(copy_map),
    })
}

/// Bytes the fill holds beside the spot's own buffers, for `window` and
/// `patch`.
pub(super) fn bytes(window: FrameRegion, patch: FrameRegion) -> u64 {
    // Colour, features, hole, roles, two fields and two costs per pixel, the
    // feature sums on level 0, and a third more for the coarser levels; the
    // patch's copy map and the map it starts from.
    u64::from(window.width) * u64::from(window.height) * (16 + 8 + 4 + 16 + 16 + 8 + 16) * 4 / 3
        + u64::from(patch.width) * u64::from(patch.height) * 16
}
