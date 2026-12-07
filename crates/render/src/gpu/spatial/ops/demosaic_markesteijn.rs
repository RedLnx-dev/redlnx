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
// wgpu compute port of `operators::demosaic_xtrans_dt` at one pass — the
// X-Trans half of the shared RAW camera-RGB stage, ingress from the CFA plane
// like its Bayer twin. Export may retain it; AI-NR preview reads camera RGB at
// this seam. The CPU operator stays the reference and atomic safety fallback;
// shaders in shaders/demosaic_markesteijn.wgsl and
// shaders/demosaic_vng_border.wgsl, licence and per-kernel anchors there.
//
// Geometry: horizontal bands (`band`), because the scratch this kernel needs is
// 136 B/px against RCD's 32 and does not fit a binding at Fuji sizes. The CFA
// plane in and the frame out stay whole and frame-resident; only the scratch is
// banded, and it is taken once and reused by every band.
//
// Markesteijn-3 is not here. The shared stage intentionally resolves Reference
// intent (`XtransDt1`); its eight directions would double every Scratch buffer.

use bytemuck::{Pod, Zeroable};
use rawler::CFA;

use crate::operators::demosaic_xtrans_dt::{build_xtrans_pattern, fcol};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::band;
use super::super::plumbing::{self, GpuImage, GpuPlane, make_step_params, plane};

/// Directions Markesteijn-1 carries (`ndir = 4 << (passes > 1)`, xtrans.c:62).
const NDIR: usize = 4;

/// Per-sub-pass insets at one pass, from the C (xtrans.c:101,23,24,298,350,369,
/// 412,432,445). `PAD_TILE` is also the band overlap and the border the VNG pass
/// repairs, which is what makes a band's interior equal to a full-frame run's.
const PAD_TILE: u32 = 12;
const PAD_G1_G3: i32 = 3;
const PAD_G_INTERP: i32 = 3;
const PAD_RB_G: i32 = 6;
const PAD_RB_BR: i32 = 6;
const PAD_G22: i32 = 8;
const PAD_YUV: i32 = 8;
const PAD_DRV: i32 = 9;
const PAD_HOMO: i32 = 10;

/// Pixels in one band at most, whatever the budget allows (~128 rows at
/// 40 MP); `demosaic_resident_in_bands` keeps the floor.
const BAND_PIXELS: u64 = 1 << 20;

/// Device bytes per BAND pixel: four rgb planes at 16, gminmax at 8, aux at 16,
/// and the four-direction f32 derivative plus the two u32 homogeneity maps at 4
/// each. Nothing here is aliased away that darktable does not alias away too
/// (`thresh` and `maxval` share `aux`).
const BAND_BYTES_PER_PIXEL: u64 = 4 * 16 + 8 + 16 + 3 * (NDIR as u64) * 4;

/// Device bytes per frame pixel: the CFA plane in and the RGBA frame out. This
/// is the whole of what the stage costs at frame scale, which is why it stays
/// under the envelope the export admission already grants.
pub const STAGE_BYTES_PER_PIXEL: u64 = 4 + 16;

/// xtrans.c:53-55.
const ORTH: [i32; 12] = [1, 0, 0, 1, -1, 0, 0, -1, 1, 0, 0, 1];
const PATT: [[i32; 16]; 2] = [
    [0, 1, 0, -1, 2, 0, -1, 0, 1, 1, 1, -1, 0, 0, 0, 0],
    [0, 1, 0, -2, 1, 0, -2, 0, 1, 1, -2, -2, 1, -1, -1, 1],
];

/// Mirrors the WGSL `Params` block (48 B: a uniform struct rounds to 16).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct MarkParams {
    w: i32,
    h: i32,
    y0: i32,
    bh: i32,
    border: i32,
    d: i32,
    step: i32,
    hcomp: i32,
    sgx: i32,
    sgy: i32,
    pad0: i32,
    pad1: i32,
}

/// Mirrors the WGSL `Params` of the border shader.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct BorderParams {
    w: i32,
    h: i32,
    border: i32,
    pad0: i32,
}

/// The mosaic, the green hexagon around every phase, and the solitary green —
/// darktable's `allhex` / `sgrow`,`sgcol` (xtrans.c:73-98). The C port folds the same
/// table into flat offsets on its 122-wide tile; a band stride is a runtime
/// value, so this one stays in (dx, dy) and the shader flattens it.
struct XtransTable {
    pattern: [u32; 36],
    hex: [[i32; 2]; 72],
    sgcol: i32,
    sgrow: i32,
}

impl XtransTable {
    fn build(cfa: &CFA) -> Self {
        let xtrans = build_xtrans_pattern(cfa);
        let mut pattern = [0u32; 36];
        for row in 0..6usize {
            for col in 0..6usize {
                pattern[row * 6 + col] = u32::from(xtrans[row][col]);
            }
        }
        let mut hex = [[0i32; 2]; 72];
        let (mut sgrow, mut sgcol) = (0i32, 0i32);
        for row in 0..3i32 {
            for col in 0..3i32 {
                let mut ng = 0i32;
                let mut d = 0usize;
                while d < 10 {
                    let g = i32::from(fcol(row, col, &xtrans) == 1);
                    if fcol(row + ORTH[d], col + ORTH[d + 2], &xtrans) == 1 {
                        ng = 0;
                    } else {
                        ng += 1;
                    }
                    if ng == 4 {
                        sgrow = row;
                        sgcol = col;
                    }
                    if ng == g + 1 {
                        for c in 0..8usize {
                            let v = ORTH[d] * PATT[g as usize][c * 2]
                                + ORTH[d + 1] * PATT[g as usize][c * 2 + 1];
                            let h = ORTH[d + 2] * PATT[g as usize][c * 2]
                                + ORTH[d + 3] * PATT[g as usize][c * 2 + 1];
                            let slot = (row as usize * 3 + col as usize) * 8
                                + (c ^ ((g as usize * 2) & d));
                            hex[slot] = [h, v];
                        }
                    }
                    d += 2;
                }
            }
        }
        Self {
            pattern,
            hex,
            sgcol,
            sgrow,
        }
    }

    fn upload(&self, device: &wgpu::Device) -> Result<(wgpu::Buffer, wgpu::Buffer), String> {
        let init = |label, contents: &[u8]| {
            plumbing::create_buffer_init_checked(
                device,
                &wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage: wgpu::BufferUsages::STORAGE,
                },
            )
        };
        Ok((
            init("markesteijn-xtrans", bytemuck::cast_slice(&self.pattern))?,
            init("markesteijn-allhex", bytemuck::cast_slice(&self.hex))?,
        ))
    }
}

struct Pipelines {
    initial_copy: wgpu::ComputePipeline,
    green_minmax: wgpu::ComputePipeline,
    interpolate_green: wgpu::ComputePipeline,
    solitary_green: wgpu::ComputePipeline,
    red_and_blue: wgpu::ComputePipeline,
    interpolate_twoxtwo: wgpu::ComputePipeline,
    convert_yuv: wgpu::ComputePipeline,
    differentiate: wgpu::ComputePipeline,
    homo_threshold: wgpu::ComputePipeline,
    homo_set: wgpu::ComputePipeline,
    homo_sum: wgpu::ComputePipeline,
    homo_max: wgpu::ComputePipeline,
    homo_max_corr: wgpu::ComputePipeline,
    accu_zero: wgpu::ComputePipeline,
    accu: wgpu::ComputePipeline,
    accu_final: wgpu::ComputePipeline,
    vng_frame: wgpu::ComputePipeline,
    vng_border: wgpu::ComputePipeline,
}

/// Its own cache, like the RCD arm's: eighteen entry points only an export with
/// an X-Trans frame ever needs stay uncompiled until one asks.
static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let body = plumbing::module(
            &ctx.device,
            "redlnx-gpu-demosaic-markesteijn",
            include_str!("../shaders/demosaic_markesteijn.wgsl"),
        );
        let border = plumbing::module(
            &ctx.device,
            "redlnx-gpu-demosaic-vng-border",
            include_str!("../shaders/demosaic_vng_border.wgsl"),
        );
        let p =
            |m: &wgpu::ShaderModule, entry: &'static str| plumbing::pipeline(&ctx.device, m, entry);
        Pipelines {
            initial_copy: p(&body, "initial_copy"),
            green_minmax: p(&body, "green_minmax"),
            interpolate_green: p(&body, "interpolate_green"),
            solitary_green: p(&body, "solitary_green"),
            red_and_blue: p(&body, "red_and_blue"),
            interpolate_twoxtwo: p(&body, "interpolate_twoxtwo"),
            convert_yuv: p(&body, "convert_yuv"),
            differentiate: p(&body, "differentiate"),
            homo_threshold: p(&body, "homo_threshold"),
            homo_set: p(&body, "homo_set"),
            homo_sum: p(&body, "homo_sum"),
            homo_max: p(&body, "homo_max"),
            homo_max_corr: p(&body, "homo_max_corr"),
            accu_zero: p(&body, "accu_zero"),
            accu: p(&body, "accu"),
            accu_final: p(&body, "accu_final"),
            vng_frame: p(&border, "vng_frame"),
            vng_border: p(&border, "vng_border"),
        }
    })
}

/// The band-sized working set, taken (or refused) as a whole before a single
/// dispatch is recorded.
struct Scratch {
    rgb: [wgpu::Buffer; NDIR],
    gminmax: wgpu::Buffer,
    aux: wgpu::Buffer,
    drv: [wgpu::Buffer; NDIR],
    homo: [wgpu::Buffer; NDIR],
    homosum: [wgpu::Buffer; NDIR],
}

impl Scratch {
    fn take(device: &wgpu::Device, n: usize) -> Result<Self, String> {
        Ok(Self {
            rgb: plumbing::planes(device, 4 * n, "markesteijn-rgb")?
                .map(plumbing::Plane::into_buffer),
            gminmax: plane(device, 2 * n, "markesteijn-gminmax")?.into_buffer(),
            aux: plane(device, 4 * n, "markesteijn-aux")?.into_buffer(),
            drv: plumbing::planes(device, n, "markesteijn-drv")?.map(plumbing::Plane::into_buffer),
            homo: plumbing::planes(device, n, "markesteijn-homo")?
                .map(plumbing::Plane::into_buffer),
            homosum: plumbing::planes(device, n, "markesteijn-homosum")?
                .map(plumbing::Plane::into_buffer),
        })
    }
}

/// Frames below the band floor keep the CPU operator: the arm has no geometry
/// for a frame that cannot hold one band of written rows.
fn dims_supported(width: u32, height: u32) -> bool {
    let floor = band::floor_height(PAD_TILE);
    width >= floor && height >= floor
}

/// Which rgb plane each solitary-green sub-pass works on: the host advances the
/// pointer on `(d < 2) || (d & 1)` (xtrans.c:1808-1821), which is this.
const SOLITARY_PLANE: [usize; 6] = [0, 1, 2, 2, 3, 3];

/// CFA plane -> camera-RGB, resident. The returned frame is written only by
/// these dispatches: a refusal anywhere leaves the caller with nothing to undo
/// and its CPU row runs as always.
pub fn demosaic_resident(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
) -> Result<GpuImage, String> {
    // The stage's declared need, within the render part, the binding limit
    // and the device's room.
    use redlnx_common::resource_budget::{Part, need, vram};
    let (width, height) = (cfa_plane.width, cfa_plane.height);
    let stage = need::bytes(need::CFA_STAGE, width, height);
    let budget = ctx
        .device
        .limits()
        .max_storage_buffer_binding_size
        .min(stage)
        .min(vram(Part::Render).capacity_bytes())
        .min(crate::gpu::export_admission::room_for(stage).unwrap_or(u64::MAX));
    let band_height = band::fit(
        budget,
        width,
        height,
        STAGE_BYTES_PER_PIXEL,
        BAND_BYTES_PER_PIXEL,
        PAD_TILE,
    );
    // Below the budget, short bands are faster: their scratch is a small fresh
    // allocation and stays in cache. 40 MP on an RTX 4070, Vulkan and DX12:
    // ~180 ms at the 1284 rows the budget allows, ~100 ms from 150 rows down.
    let rows_cap = (BAND_PIXELS / u64::from(width.max(1))) as u32;
    demosaic_resident_in_bands(ctx, cfa_plane, cfa, band_height.min(rows_cap))
}

/// [`demosaic_resident`] with the band height given instead of derived. The
/// height is a memory decision and must change no pixel; the parity harness
/// needs the seam because at test sizes the budget always yields one band.
pub fn demosaic_resident_in_bands(
    ctx: &GpuContext,
    cfa_plane: &GpuPlane,
    cfa: &CFA,
    requested_band_height: u32,
) -> Result<GpuImage, String> {
    let (width, height) = (cfa_plane.width, cfa_plane.height);
    if !dims_supported(width, height) {
        return Err(format!(
            "markesteijn gpu: frame {width}x{height} below one band of written rows"
        ));
    }
    let device = &ctx.device;
    let pl = pipelines(ctx);
    let table = XtransTable::build(cfa);
    let (xtrans, allhex) = table.upload(device)?;
    let out = GpuImage::allocate(ctx, width, height)?;

    let band_height = requested_band_height.clamp(band::floor_height(PAD_TILE), height);
    let scratch = Scratch::take(device, (width as usize) * (band_height as usize))?;

    let base = MarkParams {
        w: width as i32,
        h: height as i32,
        sgx: table.sgcol,
        sgy: table.sgrow,
        ..MarkParams::default()
    };
    for b in band::bands(height, band_height, PAD_TILE) {
        let steps = record_band(
            device,
            pl,
            &scratch,
            &cfa_plane.buf,
            &out.buf,
            (&xtrans, &allhex),
            MarkParams {
                y0: b.y0 as i32,
                bh: b.height as i32,
                ..base
            },
        )?;
        plumbing::submit_steps(ctx, &steps)?;
    }

    let border = BorderParams {
        w: width as i32,
        h: height as i32,
        border: PAD_TILE as i32,
        pad0: 0,
    };
    let full = (width, height);
    let border_steps = [
        make_step_params(
            device,
            &pl.vng_frame,
            &border,
            &[(1, &cfa_plane.buf), (2, &out.buf), (3, &xtrans)],
            full,
        )?,
        make_step_params(
            device,
            &pl.vng_border,
            &border,
            &[(1, &cfa_plane.buf), (2, &out.buf), (3, &xtrans)],
            full,
        )?,
    ];
    plumbing::submit_steps(ctx, &border_steps)?;
    Ok(out)
}

/// One band's dispatch list, in the enqueue order of `process_markesteijn_cl`
/// (xtrans.c:1718-2032) minus the passes Markesteijn-1 does not reach.
#[allow(clippy::too_many_arguments)] // the constant set + the band, all bound per step
fn record_band(
    device: &wgpu::Device,
    pl: &'static Pipelines,
    s: &Scratch,
    cfa_in: &wgpu::Buffer,
    frame: &wgpu::Buffer,
    tables: (&wgpu::Buffer, &wgpu::Buffer),
    params: MarkParams,
) -> Result<Vec<plumbing::PassStep>, String> {
    let (xtrans, allhex) = tables;
    let target = (params.w as u32, params.bh as u32);
    let mut steps = Vec::with_capacity(46);
    let mut push = |pipeline: &'static wgpu::ComputePipeline,
                    p: MarkParams,
                    storages: &[(u32, &wgpu::Buffer)]|
     -> Result<(), String> {
        steps.push(make_step_params(device, pipeline, &p, storages, target)?);
        Ok(())
    };
    let at = |border: i32, d: i32| MarkParams {
        border,
        d,
        ..params
    };

    push(
        &pl.initial_copy,
        params,
        &[
            (1, cfa_in),
            (3, &s.rgb[0]),
            (4, &s.rgb[1]),
            (5, &s.rgb[2]),
            (6, &s.rgb[3]),
            (15, xtrans),
        ],
    )?;
    push(
        &pl.green_minmax,
        at(PAD_G1_G3, 0),
        &[(7, &s.rgb[0]), (8, &s.gminmax), (15, xtrans), (16, allhex)],
    )?;
    push(
        &pl.interpolate_green,
        at(PAD_G_INTERP, 0),
        &[
            (3, &s.rgb[0]),
            (4, &s.rgb[1]),
            (5, &s.rgb[2]),
            (6, &s.rgb[3]),
            (8, &s.gminmax),
            (15, xtrans),
            (16, allhex),
        ],
    )?;
    for d in 0..6i32 {
        let vertical = d % 2 != 0;
        push(
            &pl.solitary_green,
            MarkParams {
                step: if vertical { params.w } else { 1 },
                hcomp: if vertical { 2 } else { 0 },
                ..at(PAD_RB_G, d)
            },
            &[
                (7, &s.rgb[SOLITARY_PLANE[d as usize]]),
                (9, &s.aux),
                (15, xtrans),
            ],
        )?;
    }
    for (d, rgb) in s.rgb.iter().enumerate().take(NDIR) {
        push(
            &pl.red_and_blue,
            at(PAD_RB_BR, d as i32),
            &[(7, rgb), (15, xtrans)],
        )?;
    }
    for (n, d) in (0..NDIR as i32).step_by(2).enumerate() {
        push(
            &pl.interpolate_twoxtwo,
            at(PAD_G22, d),
            &[(7, &s.rgb[n]), (16, allhex)],
        )?;
    }
    for d in 0..NDIR {
        push(
            &pl.convert_yuv,
            at(PAD_YUV, d as i32),
            &[(7, &s.rgb[d]), (9, &s.aux)],
        )?;
        push(
            &pl.differentiate,
            at(PAD_DRV, d as i32),
            &[(9, &s.aux), (12, &s.drv[d])],
        )?;
    }
    for d in 0..NDIR {
        push(
            &pl.homo_threshold,
            at(PAD_HOMO, d as i32),
            &[(10, &s.aux), (12, &s.drv[d])],
        )?;
    }
    for d in 0..NDIR {
        push(
            &pl.homo_set,
            at(PAD_HOMO, d as i32),
            &[(10, &s.aux), (12, &s.drv[d]), (13, &s.homo[d])],
        )?;
    }
    let tile = PAD_TILE as i32;
    for d in 0..NDIR {
        push(
            &pl.homo_sum,
            at(tile, d as i32),
            &[(13, &s.homo[d]), (14, &s.homosum[d])],
        )?;
    }
    for d in 0..NDIR {
        push(
            &pl.homo_max,
            at(tile, d as i32),
            &[(11, &s.aux), (14, &s.homosum[d])],
        )?;
    }
    push(&pl.homo_max_corr, at(tile, 0), &[(11, &s.aux)])?;
    push(&pl.accu_zero, at(tile, 0), &[(2, frame)])?;
    for d in 0..NDIR {
        push(
            &pl.accu,
            at(tile, d as i32),
            &[
                (2, frame),
                (7, &s.rgb[d]),
                (11, &s.aux),
                (14, &s.homosum[d]),
            ],
        )?;
    }
    push(&pl.accu_final, at(tile, 0), &[(2, frame)])?;
    Ok(steps)
}

/// Upload -> demosaic -> readback on one call: the harness and parity entry,
/// the shape the RCD arm has. `band_height` of `None` derives it from the
/// budget, which is what the export does.
pub fn demosaic_image(
    ctx: &GpuContext,
    cfa_values: &[f32],
    width: u32,
    height: u32,
    cfa: &CFA,
    band_height: Option<u32>,
) -> Result<LinearImage, String> {
    let plane = GpuPlane::upload(ctx, cfa_values, width, height)?;
    let frame = match band_height {
        Some(rows) => demosaic_resident_in_bands(ctx, &plane, cfa, rows)?,
        None => demosaic_resident(ctx, &plane, cfa)?,
    };
    let mut image = LinearImage {
        width,
        height,
        pixels: vec![[0.0_f32; 3]; (width as usize) * (height as usize)],
    };
    frame.download_into(ctx, &mut image)?;
    Ok(image)
}
