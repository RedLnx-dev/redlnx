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
// Device path of `crate::print_window`. A page can be hundreds of megapixels, so
// the window goes through in strips of rows, each with the part of the photo it
// reads: the device holds one strip, whatever the page and the zoom.

use std::sync::{Mutex, PoisonError};

use bytemuck::{Pod, Zeroable};
use wgpu::util::BufferInitDescriptor;

use super::super::plumbing::{self, make_step_params};
use crate::gpu::context::GpuContext;
use crate::print_window::{Taps, columns_read};

/// Pixels a strip writes, and rows of the photo narrowed to its width: about 100
/// MB of buffers with the photo's own pixels, and a dispatch well under the
/// driver's watchdog.
const STRIP_PIXELS: u64 = 1 << 22;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Params {
    extent: [u32; 4],
    taps: [u32; 4],
}

struct Pipelines {
    across: wgpu::ComputePipeline,
    down: wgpu::ComputePipeline,
}

static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
    crate::gpu::context::DeviceCell::new();

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "redlnx-gpu-print-window",
            include_str!("../shaders/print_window.wgsl"),
        );
        Pipelines {
            across: plumbing::pipeline(&ctx.device, &module, "across"),
            down: plumbing::pipeline(&ctx.device, &module, "down"),
        }
    })
}

fn filled<T: Pod>(ctx: &GpuContext, contents: &[T]) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &BufferInitDescriptor {
            label: Some("redlnx-gpu-print-window-input"),
            contents: bytemuck::cast_slice(contents),
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

fn scratch(ctx: &GpuContext, bytes: u64) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_checked(
        &ctx.device,
        &wgpu::BufferDescriptor {
            label: Some("redlnx-gpu-print-window"),
            size: bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        },
    )
}

pub(crate) fn resize(
    ctx: &GpuContext,
    src: &[u8],
    src_width: u32,
    columns: &Taps,
    rows: &Taps,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    // Pages are composed side by side: one strip on the device at a time.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);

    let pipelines = pipelines(ctx);
    let (left, right) = columns_read(columns);
    let (width, span) = (columns.first.len() as u32, right - left);
    let columns_first: Vec<u32> = columns.first.iter().map(|first| first - left).collect();
    let columns_first = filled(ctx, &columns_first)?;
    let columns_weights = filled(ctx, &columns.weights)?;
    let photo = src.as_chunks::<3>().0;

    let count = rows.first.len();
    let mut out = Vec::with_capacity(count * width as usize * 3);
    let mut from = 0;
    while from < count {
        if cancelled() {
            return Err(crate::export_cancel::CANCELLED.to_string());
        }
        let top = rows.first[from];
        let read_by = |to: usize| rows.first[to - 1] + rows.stride - top;
        let fits = |to: usize| {
            let read = u64::from(read_by(to));
            (to - from) as u64 * u64::from(width) <= STRIP_PIXELS
                && read * u64::from(width) <= STRIP_PIXELS
                && read * u64::from(span) <= 2 * STRIP_PIXELS
        };
        let mut to = from + 1;
        while to < count && fits(to + 1) {
            to += 1;
        }
        let read = read_by(to);
        let height = (to - from) as u32;

        let pixels: Vec<u32> = (top..top + read)
            .flat_map(|row| {
                let start = row as usize * src_width as usize;
                &photo[start + left as usize..start + right as usize]
            })
            .map(|[r, g, b]| u32::from(*r) | u32::from(*g) << 8 | u32::from(*b) << 16)
            .collect();
        let pixels = filled(ctx, &pixels)?;
        let rows_first: Vec<u32> = rows.first[from..to].iter().map(|row| row - top).collect();
        let rows_first = filled(ctx, &rows_first)?;
        let stride = rows.stride as usize;
        let rows_weights = filled(ctx, &rows.weights[from * stride..to * stride])?;
        let narrowed = scratch(ctx, u64::from(width) * u64::from(read) * 16)?;
        let window = scratch(ctx, u64::from(width) * u64::from(height) * 4)?;

        let taps = [columns.stride, rows.stride, 0, 0];
        let steps = [
            make_step_params(
                &ctx.device,
                &pipelines.across,
                &Params {
                    extent: [width, read, span, 0],
                    taps,
                },
                &[
                    (1, &pixels),
                    (2, &columns_first),
                    (3, &columns_weights),
                    (4, &narrowed),
                ],
                (width, read),
            )?,
            make_step_params(
                &ctx.device,
                &pipelines.down,
                &Params {
                    extent: [width, height, 0, 0],
                    taps,
                },
                &[
                    (2, &rows_first),
                    (3, &rows_weights),
                    (5, &narrowed),
                    (6, &window),
                ],
                (width, height),
            )?,
        ];
        plumbing::submit_steps(ctx, &steps)?;
        let codes = plumbing::download_u32(ctx, &window, width as usize * height as usize)?;
        out.extend(
            codes
                .iter()
                .flat_map(|code| [*code as u8, (code >> 8) as u8, (code >> 16) as u8]),
        );
        from = to;
    }
    Ok(out)
}
