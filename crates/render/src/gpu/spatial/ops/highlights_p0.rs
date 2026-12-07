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
// wgpu compute port of `operators::highlights` (pre-demosaic OPPOSED highlight
// reconstruction) — the raw-domain head of the resident export stage. It reads
// the CFA plane the stage uploads and produces another CFA plane, so the
// demosaic that follows it starts on the device instead of after a descent.
// The CPU operator stays the reference (determinism contract R2) and this arm
// never runs a preview: shader in shaders/highlights_p0.wgsl, licence there.
//
// The headroom stays on the device end to end. Its only consumer is the scale
// row between the demosaic and the colour matrix, which is itself on the device
// here (`apply_headroom`), so reading the value back would buy nothing and cost
// a map/poll stall in the middle of the stage.

use bytemuck::{Pod, Zeroable};
use rawler::CFA;
use redlnx_core::RawLinearFrame;
use wgpu::util::BufferInitDescriptor;

use crate::operators::highlights::{cfa_color, opposed_terms};

use super::super::super::context::GpuContext;
use super::super::plumbing::{
    self, GpuImage, GpuPlane, create_buffer_init_checked, make_step_params, plane,
};

/// Mirrors the WGSL `Params` block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct P0Params {
    w: u32,
    h: u32,
    mw: u32,
    mh: u32,
    msize: u32,
    pw: u32,
    ph: u32,
    tiles_x: u32,
    tiles_y: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    gnorm: [f32; 4],
    clips: [f32; 4],
    correction: [f32; 4],
    chroma_min_count: f32,
    pad3: f32,
    pad4: f32,
    pad5: f32,
}

struct Pipelines {
    wb_up: wgpu::ComputePipeline,
    clip_mask: wgpu::ComputePipeline,
    dilate: wgpu::ComputePipeline,
    chroma_delta: wgpu::ComputePipeline,
    row_reduce: wgpu::ComputePipeline,
    chroma_fold: wgpu::ComputePipeline,
    rebuild: wgpu::ComputePipeline,
    neutral: wgpu::ComputePipeline,
    headroom_tile: wgpu::ComputePipeline,
    headroom_final: wgpu::ComputePipeline,
    scale: wgpu::ComputePipeline,
    frame_headroom: wgpu::ComputePipeline,
}

/// Its own cache and not in `warm_pipelines`, for the reason the two demosaic
/// kernels are out of it: this stage runs on an export, never on an interactive
/// drag, so the compile it would move to startup has no frame to spare.
static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-highlights-p0",
            include_str!("../shaders/highlights_p0.wgsl"),
        );
        let p = |entry: &'static str| plumbing::pipeline(&ctx.device, &module, entry);
        Pipelines {
            wb_up: p("wb_up"),
            clip_mask: p("clip_mask"),
            dilate: p("dilate"),
            chroma_delta: p("chroma_delta"),
            row_reduce: p("row_reduce"),
            chroma_fold: p("chroma_fold"),
            rebuild: p("rebuild"),
            neutral: p("neutral"),
            headroom_tile: plumbing::pipeline_written_workgroup(
                &ctx.device,
                &module,
                "headroom_tile",
            ),
            headroom_final: plumbing::pipeline_written_workgroup(
                &ctx.device,
                &module,
                "headroom_final",
            ),
            scale: p("scale"),
            frame_headroom: p("frame_headroom"),
        }
    })
}

/// Device bytes one pixel of the raw-domain head costs while it runs: the CFA
/// plane in, the WB and rebuilt planes, the chroma deltas, the plane out, and
/// the two superpixel masks (3 channels over 9 pixels, twice). Below the
/// demosaic stage that follows it, so the grant taken for the photo covers both.
pub const STAGE_BYTES_PER_PIXEL: u64 = 4 + 4 + 4 + 4 + 4 + 3;

/// The device planes of one rebuild, taken as a set so a refusal stops before
/// a single dispatch is recorded.
struct Scratch {
    wb: wgpu::Buffer,
    nat: wgpu::Buffer,
    delta: wgpu::Buffer,
    mask: wgpu::Buffer,
    dilated: wgpu::Buffer,
    row_acc: wgpu::Buffer,
    partial: wgpu::Buffer,
}

impl Scratch {
    fn take(
        device: &wgpu::Device,
        n: usize,
        msize: usize,
        h: usize,
        tiles: usize,
    ) -> Result<Self, String> {
        Ok(Self {
            wb: plane(device, n, "p0-wb")?.into_buffer(),
            nat: plane(device, n, "p0-native")?.into_buffer(),
            delta: plane(device, n, "p0-delta")?.into_buffer(),
            mask: plane(device, 3 * msize, "p0-mask")?.into_buffer(),
            dilated: plane(device, 3 * msize, "p0-dilated")?.into_buffer(),
            row_acc: plane(device, 6 * h, "p0-row-acc")?.into_buffer(),
            partial: plane(device, tiles, "p0-headroom-partial")?.into_buffer(),
        })
    }
}

/// The headroom the rebuild created, still on the device. Held by the stage
/// between the demosaic and the colour matrix, which is exactly the span the
/// CPU row it stands in for occupies.
pub struct HeadroomCarry {
    stats: wgpu::Buffer,
    clipped: wgpu::Buffer,
}

impl HeadroomCarry {
    /// The CPU operator's `HighlightOutcome::clipped`: the same superpixel scan
    /// and comparison, an integer tally. The NR Bayer admission reads it, once
    /// the stage has finished with the device.
    pub fn clipped(&self, ctx: &GpuContext) -> Result<usize, String> {
        Ok(plumbing::download_plane(ctx, &self.clipped, 1)?[0].to_bits() as usize)
    }
}

/// CFA plane -> rebuilt CFA plane, resident. `Ok(None)` is the frame the CPU
/// operator returns `1.0` on without writing anything (no RGB CFA, degenerate
/// white balance, no whole superpixel): the caller keeps the plane it uploaded
/// and the two arms agree bit for bit. `Err` is a device refusal — nothing was
/// produced, so the caller has nothing to undo.
pub fn rebuild_resident(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    frame: &RawLinearFrame,
) -> Result<Option<(GpuPlane, HeadroomCarry)>, String> {
    let (width, height) = (cfa_plane.width, cfa_plane.height);
    if width as usize != frame.width || height as usize != frame.height {
        return Err(format!(
            "highlights p0 gpu: plane {width}x{height} is not the frame {}x{}",
            frame.width, frame.height
        ));
    }
    let Some(terms) = opposed_terms(frame) else {
        return Ok(None);
    };
    let (mw, mh) = (width / 3, height / 3);
    if mw == 0 || mh == 0 {
        return Ok(None);
    }

    let device = &ctx.device;
    let pl = pipelines(ctx);
    let n = (width as usize) * (height as usize);
    let msize = (mw as usize) * (mh as usize);
    let (tiles_x, tiles_y) = (width.div_ceil(16), height.div_ceil(16));
    let tiles = (tiles_x as usize) * (tiles_y as usize);

    let s = Scratch::take(device, n, msize, height as usize, tiles)?;
    let out = GpuPlane::allocate(ctx, width, height)?;
    let pattern = pattern_buffer(device, &terms.cfa)?;
    // Zeroed explicitly and not by the driver: the clip tally is an accumulator
    // and the stats slots are read by dispatches that do not write them all.
    let clipped = create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("p0-clipped"),
            contents: bytemuck::bytes_of(&0_u32),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        },
    )?;
    let stats = create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("p0-stats"),
            contents: bytemuck::cast_slice(&[0.0_f32; 4]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        },
    )?;

    let cfa = &terms.cfa;
    let params = P0Params {
        w: width,
        h: height,
        mw,
        mh,
        msize: msize as u32,
        pw: cfa.width.clamp(1, 48) as u32,
        ph: cfa.height.clamp(1, 48) as u32,
        tiles_x,
        tiles_y,
        gnorm: pad3(terms.gnorm),
        clips: pad3(terms.clips),
        correction: pad3(terms.correction),
        chroma_min_count: terms.chroma_min_count,
        ..P0Params::default()
    };

    let full = (width, height);
    let supers = (mw, mh);
    let step = |pipeline: &'static wgpu::ComputePipeline,
                storages: &[(u32, &wgpu::Buffer)],
                target: (u32, u32)| {
        make_step_params(device, pipeline, &params, storages, target)
    };
    let steps = vec![
        step(
            &pl.wb_up,
            &[(1, &cfa_plane.buf), (2, &s.wb), (9, &pattern)],
            full,
        )?,
        step(
            &pl.clip_mask,
            &[(2, &s.wb), (4, &s.mask), (9, &pattern), (12, &clipped)],
            supers,
        )?,
        step(&pl.dilate, &[(4, &s.mask), (5, &s.dilated)], supers)?,
        step(
            &pl.chroma_delta,
            &[(2, &s.wb), (5, &s.dilated), (6, &s.delta), (9, &pattern)],
            full,
        )?,
        step(
            &pl.row_reduce,
            &[
                (2, &s.wb),
                (5, &s.dilated),
                (6, &s.delta),
                (7, &s.row_acc),
                (9, &pattern),
            ],
            (height, 1),
        )?,
        step(&pl.chroma_fold, &[(7, &s.row_acc), (8, &stats)], (1, 1))?,
        step(
            &pl.rebuild,
            &[(2, &s.wb), (6, &s.delta), (8, &stats), (9, &pattern)],
            full,
        )?,
        step(
            &pl.neutral,
            &[(2, &s.wb), (3, &s.nat), (6, &s.delta), (9, &pattern)],
            full,
        )?,
        step(&pl.headroom_tile, &[(3, &s.nat), (11, &s.partial)], full)?,
        step(
            &pl.headroom_final,
            &[(8, &stats), (11, &s.partial), (12, &clipped)],
            (16, 16),
        )?,
        step(
            &pl.scale,
            &[
                (1, &cfa_plane.buf),
                (3, &s.nat),
                (8, &stats),
                (10, &out.buf),
                (12, &clipped),
            ],
            full,
        )?,
    ];
    plumbing::submit_steps(ctx, &steps)?;
    Ok(Some((out, HeadroomCarry { stats, clipped })))
}

/// The CPU's post-demosaic row (`image.pixels *= headroom`), in place on the
/// resident frame and in the same position: after the demosaic, before the
/// colour matrix. A rebuild that recovered nothing carries `1.0`, and the
/// multiply is exact there.
pub fn apply_headroom(
    ctx: &GpuContext,
    frame: &GpuImage,
    carry: &HeadroomCarry,
) -> Result<(), String> {
    if frame.width == 0 || frame.height == 0 {
        return Ok(());
    }
    let params = P0Params {
        w: frame.width,
        h: frame.height,
        ..P0Params::default()
    };
    let step = make_step_params(
        &ctx.device,
        &pipelines(ctx).frame_headroom,
        &params,
        &[(8, &carry.stats), (13, &frame.buf)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

fn pad3(values: [f32; 3]) -> [f32; 4] {
    [values[0], values[1], values[2], 0.0]
}

/// The CFA colours the shader looks up, already folded the way
/// `highlights::cfa_color` folds them (the fourth Bayer slot is green).
fn pattern_buffer(device: &wgpu::Device, cfa: &CFA) -> Result<wgpu::Buffer, String> {
    let (pw, ph) = (cfa.width.clamp(1, 48), cfa.height.clamp(1, 48));
    let mut pattern = vec![0_u32; pw * ph];
    for row in 0..ph {
        for col in 0..pw {
            pattern[row * pw + col] = cfa_color(cfa, row, col) as u32;
        }
    }
    create_buffer_init_checked(
        device,
        &BufferInitDescriptor {
            label: Some("p0-cfa-pattern"),
            contents: bytemuck::cast_slice(&pattern),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

/// Upload -> rebuild -> readback on one call: the parity harness's entry, the
/// shape `demosaic_rcd_gpu::demosaic_image` has for the stage's other kernel.
/// Returns the rebuilt CFA plane, the headroom, which the product path never
/// brings down, and the clipped tally.
pub fn rebuild_plane(
    ctx: &GpuContext,
    cfa_values: &[f32],
    frame: &RawLinearFrame,
) -> Result<(Vec<f32>, f32, usize), String> {
    let (width, height) = (frame.width as u32, frame.height as u32);
    let uploaded = GpuPlane::upload(ctx, cfa_values, width, height)?;
    let n = (width as usize) * (height as usize);
    let Some((out, carry)) = rebuild_resident(ctx, &uploaded, frame)? else {
        return Ok((cfa_values.to_vec(), 1.0, 0));
    };
    let plane = plumbing::download_plane(ctx, &out.buf, n)?;
    let headroom = plumbing::download_plane(ctx, &carry.stats, 4)?[3];
    Ok((plane, headroom, carry.clipped(ctx)?))
}
