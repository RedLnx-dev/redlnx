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

use crate::gpu::context::{GpuContext, GpuLease};
use crate::gpu::export_admission::{Residency, device_permit};
use crate::gpu::spatial::{GpuImage, GpuPlane, plumbing};
use crate::pipeline::LinearImage;
use bytemuck::{Pod, Zeroable};
use redlnx_common::resource_budget::{Part, need};
use redlnx_core::RawLinearFrame;
use std::sync::OnceLock;
use std::time::Instant;

/// The device part a stage draws on: the one the photo's job holds
/// (`export_chain::admit_photo`), the render part otherwise.
fn stage_part() -> Part {
    crate::gpu::export_admission::job_part().unwrap_or(Part::Render)
}

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Params {
    w: u32,
    h: u32,
    x: u32,
    y: u32,
    slot: u32,
    packed_half: u32,
    row: u32,
    rows: u32,
    column: u32,
    columns: u32,
    row_zero: u32,
    row_linear: u32,
    column_zero: u32,
    column_linear: u32,
    scale: f32,
    amount: f32,
    out_width: u32,
    out_height: u32,
    left: u32,
    top: u32,
    offset_x: u32,
    offset_y: u32,
    gain: f32,
    /// Blend: original sample -> gained model input for the highlight fade; 0 = none.
    highlight: f32,
}

struct Pipelines {
    stitch: wgpu::ComputePipeline,
    model_input: wgpu::ComputePipeline,
    remosaic_rgb: wgpu::ComputePipeline,
    blend: wgpu::ComputePipeline,
    bayer_quad: wgpu::ComputePipeline,
    bayer_malvar: wgpu::ComputePipeline,
    model_rgb: wgpu::ComputePipeline,
    blend_rgb: wgpu::ComputePipeline,
    balance_cfa: wgpu::ComputePipeline,
}

fn pipelines(ctx: &GpuContext) -> &'static Pipelines {
    static PIPELINES: crate::gpu::context::DeviceCell<Pipelines> =
        crate::gpu::context::DeviceCell::new();
    PIPELINES.get_or_init(ctx, || {
        let shader = plumbing::module(&ctx.device, "sensor-denoise", include_str!("gpu.wgsl"));
        Pipelines {
            stitch: plumbing::pipeline(&ctx.device, &shader, "stitch"),
            model_input: plumbing::pipeline(&ctx.device, &shader, "model_input"),
            remosaic_rgb: plumbing::pipeline(&ctx.device, &shader, "remosaic_rgb"),
            blend: plumbing::pipeline(&ctx.device, &shader, "blend"),
            bayer_quad: plumbing::pipeline(&ctx.device, &shader, "bayer_quad"),
            bayer_malvar: plumbing::pipeline(&ctx.device, &shader, "bayer_malvar"),
            model_rgb: plumbing::pipeline(&ctx.device, &shader, "model_rgb"),
            blend_rgb: plumbing::pipeline(&ctx.device, &shader, "blend_rgb"),
            balance_cfa: plumbing::pipeline(&ctx.device, &shader, "balance_cfa"),
        }
    })
}

pub(crate) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

fn upload(ctx: &GpuContext, label: &str, contents: &[u8]) -> Result<wgpu::Buffer, String> {
    plumbing::create_buffer_init_checked(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: wgpu::BufferUsages::STORAGE,
        },
    )
}

pub(super) struct Stitch {
    image: GpuImage,
    gpu: GpuLease,
    _permit: Residency,
}

impl Stitch {
    #[cfg(feature = "render-audit")]
    pub(super) fn audit(&self, oracle: &[f32]) -> Result<(), String> {
        let image = self.image.download(&self.gpu)?;
        let plane = image.pixels.len();
        crate::nr_execution::audit_sensor_samples(
            "stitch-half-grid",
            image.pixels.iter().enumerate().flat_map(|(i, rgb)| {
                (0..3).map(move |channel| (rgb[channel], oracle[channel * plane + i]))
            }),
            0.0,
        )
    }

    pub(super) fn new(
        width: u32,
        height: u32,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<Self, String> {
        let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
        // Accumulator, the packed camera RGB and its readback, plus one
        // 8x3x256x256 f32 batch.
        let bytes = need::bytes(32, width, height) + 8 * 3 * 256 * 256 * 4;
        let permit =
            device_permit(bytes, stage_part(), cancelled).ok_or("TreeNet stitch cancelled")?;
        let image = GpuImage::allocate(&gpu, width, height)?;
        Ok(Self {
            image,
            gpu,
            _permit: permit,
        })
    }

    pub(super) fn push<T: super::tree::ModelSample>(
        &self,
        samples: &[T],
        group: &[(usize, usize, usize, usize)],
        grid: &super::tree::StitchGrid<'_>,
    ) -> Result<(), String> {
        let buffer = upload(&self.gpu, "sensor-denoise-tiles", T::bytes(samples))?;
        let mut steps = Vec::with_capacity(group.len());
        for (slot, &(row, y, column, x)) in group.iter().enumerate() {
            let (row_zero, row_linear) = grid.row_overlaps.get(row).copied().unwrap_or((0, 0));
            let (column_zero, column_linear) =
                grid.column_overlaps.get(column).copied().unwrap_or((0, 0));
            steps.push(plumbing::make_step_params(
                &self.gpu.device,
                &pipelines(&self.gpu).stitch,
                &Params {
                    w: self.image.width,
                    h: self.image.height,
                    x: x as u32,
                    y: y as u32,
                    slot: slot as u32,
                    packed_half: u32::from(T::PACKED_HALF),
                    row: row as u32,
                    rows: grid.rows as u32,
                    column: column as u32,
                    columns: grid.columns as u32,
                    row_zero: row_zero as u32,
                    row_linear: row_linear as u32,
                    column_zero: column_zero as u32,
                    column_linear: column_linear as u32,
                    ..Params::default()
                },
                &[(1, &buffer), (2, &self.image.buf)],
                (256, 256),
            )?);
        }
        let submission = plumbing::submit_steps_tracked(&self.gpu, &steps)?;
        crate::gpu::context::wait_for_submission(&self.gpu.device, submission)
    }

    /// The stitched output as frame-sized camera RGB on the frame's scale
    /// (`model_rgb` in gpu.wgsl), packed as `super::ModelPixels` and left on
    /// the device: `matrix` maps the model's colour back to camera RGB before
    /// the clamp, `scale` maps each channel onto the frame.
    pub(super) fn camera_rgb(
        &self,
        frame: &RawLinearFrame,
        prepared: &super::tree::ModelInput,
        matrix: [f32; 9],
        scale: [f32; 3],
    ) -> Result<wgpu::Buffer, String> {
        let mut constants = matrix.to_vec();
        constants.extend(scale);
        let constants = upload(
            &self.gpu,
            "sensor-denoise-camera-mapping",
            bytemuck::cast_slice(&constants),
        )?;
        let (width, height) = (frame.width as u32, frame.height as u32);
        let (offset_x, offset_y) = frame.crop_offset();
        let len = 2 * frame.width * frame.height;
        let output = plumbing::plane(&self.gpu.device, len, "sensor-denoise-camera-rgb")?;
        let step = plumbing::make_step_params(
            &self.gpu.device,
            &pipelines(&self.gpu).model_rgb,
            &Params {
                w: self.image.width,
                h: self.image.height,
                out_width: width,
                out_height: height,
                left: prepared.left as u32,
                top: prepared.top as u32,
                offset_x: offset_x as u32,
                offset_y: offset_y as u32,
                ..Params::default()
            },
            &[(2, &self.image.buf), (8, &output), (6, &constants)],
            (width, height),
        )?;
        plumbing::submit_steps(&self.gpu, &[step])?;
        Ok(output.into_buffer())
    }
}

pub(super) fn model_input(
    ctx: &GpuContext,
    image: &GpuImage,
    scale: [f32; 3],
) -> Result<Vec<f32>, String> {
    let len = image.width as usize * image.height as usize * 3;
    let output = plumbing::plane(&ctx.device, len, "sensor-denoise-input")?;
    let scale = upload(
        ctx,
        "sensor-denoise-input-scale",
        bytemuck::cast_slice(&scale),
    )?;
    let step = plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx).model_input,
        &Params {
            w: image.width,
            h: image.height,
            ..Params::default()
        },
        &[(2, &image.buf), (3, &output), (6, &scale)],
        (image.width, image.height),
    )?;
    plumbing::submit_steps(ctx, &[step])?;
    plumbing::download_plane(ctx, &output, len)
}

pub(super) fn xtrans_input(
    frame: &RawLinearFrame,
    scale: f32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<(Vec<f32>, u128, u128), String> {
    let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
    let (width, height) = (frame.width as u32, frame.height as u32);
    let _permit = device_permit(
        need::bytes(need::CFA_STAGE, width, height),
        stage_part(),
        cancelled,
    )
    .ok_or("TreeNet input cancelled")?;
    let cfa = frame.cfa().ok_or("missing CFA")?;
    let started = Instant::now();
    let values = crate::operators::demosaic::input::active_cfa(frame);
    let plane = GpuPlane::upload(&gpu, &values, width, height)?;
    // Markesteijn on the white-balanced CFA leaves far less false colour, which
    // the model would keep as signal; the balance is divided back out so the
    // model sees unbalanced camera RGB, as trained.
    let balance = super::tree::white_balance(frame);
    let pattern: [u32; 36] = std::array::from_fn(|i| cfa.color_at(i / 6, i % 6) as u32);
    let pattern = upload(&gpu, "sensor-denoise-cfa", bytemuck::cast_slice(&pattern))?;
    let multipliers = upload(
        &gpu,
        "sensor-denoise-balance",
        bytemuck::cast_slice(&balance),
    )?;
    let step = plumbing::make_step_params(
        &gpu.device,
        &pipelines(&gpu).balance_cfa,
        &Params {
            w: width,
            h: height,
            ..Params::default()
        },
        &[(3, &plane.buf), (4, &pattern), (6, &multipliers)],
        (width, height),
    )?;
    plumbing::submit_steps(&gpu, &[step])?;
    let image =
        crate::gpu::spatial::demosaic_markesteijn_gpu::demosaic_resident(&gpu, &plane, cfa)?;
    drop(plane);
    crate::gpu::context::wait_for_device(&gpu.device)?;
    let demosaic_us = started.elapsed().as_micros();
    if cancelled() {
        return Err("TreeNet input cancelled".into());
    }
    let started = Instant::now();
    let pixels = model_input(&gpu, &image, balance.map(|m| scale / m))?;
    Ok((pixels, demosaic_us, started.elapsed().as_micros()))
}

/// The TreeNet Bayer input planes of `tree::bayer_planes`, on the device, with
/// the transform and site scales packed as `bayer_quad` reads them: the
/// model input of a `(width, height)` grid whose red site is at `origin` of
/// the active area.
pub(super) fn bayer_input(
    frame: &RawLinearFrame,
    constants: &[f32; 13],
    origin: (usize, usize),
    (width, height): (usize, usize),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<f32>, String> {
    let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
    // The CFA plane, the colour-transformed mosaic and three output planes.
    let _permit = device_permit(
        need::bytes(20, frame.width as u32, frame.height as u32),
        stage_part(),
        cancelled,
    )
    .ok_or("TreeNet input cancelled")?;
    let values = crate::operators::demosaic::input::active_cfa(frame);
    let cfa = GpuPlane::upload(&gpu, &values, frame.width as u32, frame.height as u32)?;
    let constants = upload(
        &gpu,
        "sensor-denoise-bayer-transform",
        bytemuck::cast_slice(constants),
    )?;
    let len = width * height;
    let quads = plumbing::plane(&gpu.device, len, "sensor-denoise-bayer-quads")?;
    let output = plumbing::plane(&gpu.device, 3 * len, "sensor-denoise-bayer-input")?;
    let params = Params {
        w: width as u32,
        h: height as u32,
        left: origin.0 as u32,
        top: origin.1 as u32,
        out_width: frame.width as u32,
        ..Params::default()
    };
    let steps = [
        plumbing::make_step_params(
            &gpu.device,
            &pipelines(&gpu).bayer_quad,
            &params,
            &[(1, &cfa.buf), (3, &quads), (6, &constants)],
            (width as u32 / 2, height as u32 / 2),
        )?,
        plumbing::make_step_params(
            &gpu.device,
            &pipelines(&gpu).bayer_malvar,
            &params,
            &[(5, &quads), (3, &output)],
            (width as u32, height as u32),
        )?,
    ];
    plumbing::submit_steps(&gpu, &steps)?;
    plumbing::download_plane(&gpu, &output, 3 * len)
}

/// The last plane's blend inputs, parked on the device: a strength change only
/// dispatches the blend and reads the mosaic back. An external-compute pause
/// empties the slot like every parked allocation.
struct BlendInputs {
    key: String,
    original: wgpu::Buffer,
    denoised: wgpu::Buffer,
}

fn blend_inputs() -> &'static crate::gpu::context::ResidentSlot<BlendInputs> {
    static SLOT: OnceLock<crate::gpu::context::ResidentSlot<BlendInputs>> = OnceLock::new();
    SLOT.get_or_init(crate::gpu::context::ResidentSlot::new)
}

/// Mix the original samples with the denoised plane of `key` at `amount`; a
/// `highlight` above 0 fades the mix out of a gained input's highlights.
pub(super) fn blend(
    key: &str,
    original: &[f32],
    denoised: &LinearImage,
    amount: f32,
    highlight: f32,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<f32>, String> {
    use rayon::prelude::*;
    let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
    let _permit = device_permit(
        need::bytes(12, denoised.width, denoised.height),
        stage_part(),
        cancelled,
    )
    .ok_or("sensor denoise blend cancelled")?;
    let parked = blend_inputs()
        .map(|inputs| {
            (inputs.key == key).then(|| (inputs.original.clone(), inputs.denoised.clone()))
        })
        .flatten();
    let (input, plane) = match parked {
        Some(parked) => parked,
        None => {
            let input = upload(
                &gpu,
                "sensor-denoise-original",
                bytemuck::cast_slice(original),
            )?;
            // The plane carries the sensor sample in its first channel only.
            let samples: Vec<f32> = denoised.pixels.par_iter().map(|pixel| pixel[0]).collect();
            let plane = upload(
                &gpu,
                "sensor-denoise-unmixed",
                bytemuck::cast_slice(&samples),
            )?;
            blend_inputs().park(BlendInputs {
                key: key.to_owned(),
                original: input.clone(),
                denoised: plane.clone(),
            });
            (input, plane)
        }
    };
    let output = GpuPlane::allocate(&gpu, denoised.width, denoised.height)?;
    let step = plumbing::make_step_params(
        &gpu.device,
        &pipelines(&gpu).blend,
        &Params {
            w: denoised.width,
            h: denoised.height,
            amount,
            highlight,
            ..Params::default()
        },
        &[(1, &input), (3, &output.buf), (5, &plane)],
        (denoised.width, denoised.height),
    )?;
    plumbing::submit_steps(&gpu, &[step])?;
    plumbing::download_plane(&gpu, &output.buf, original.len())
}

/// The last TreeNet camera RGB on the device, packed as `model_rgb` writes it:
/// a rebuild of the same photo (another strength, a new preview base, export
/// after preview) binds it instead of uploading. An external-compute pause
/// empties it like every parked allocation.
struct ParkedRgb {
    key: String,
    buffer: wgpu::Buffer,
}

fn parked_rgb() -> &'static crate::gpu::context::ResidentSlot<ParkedRgb> {
    static SLOT: OnceLock<crate::gpu::context::ResidentSlot<ParkedRgb>> = OnceLock::new();
    SLOT.get_or_init(crate::gpu::context::ResidentSlot::new)
}

pub(super) fn park_rgb(key: &str, buffer: &wgpu::Buffer) {
    parked_rgb().park(ParkedRgb {
        key: key.to_owned(),
        buffer: buffer.clone(),
    });
}

/// The device copy of `rgb`: its own, the parked one, or its host pixels
/// uploaded and parked.
fn rgb_buffer(ctx: &GpuContext, rgb: &super::ModelRgb) -> Result<wgpu::Buffer, String> {
    use rayon::prelude::*;
    if let Some(device) = &rgb.device {
        return Ok(device.clone());
    }
    if let Some(parked) = parked_rgb()
        .map(|parked| (parked.key == rgb.key).then(|| parked.buffer.clone()))
        .flatten()
    {
        return Ok(parked);
    }
    let host = rgb.host.as_ref().ok_or("TreeNet camera RGB is missing")?;
    let half = |value: f32| u32::from(half::f16::from_f32(value).to_bits());
    let packed: Vec<u32> = host
        .pixels
        .par_iter()
        .flat_map_iter(|[r, g, b]| [half(*r) | half(*g) << 16, half(*b)])
        .collect();
    // Through the frames' staging buffer, as the CFA plane: a fresh mapped
    // buffer of this size costs far more in allocation than the copy.
    let buffer = GpuPlane::upload(
        ctx,
        bytemuck::cast_slice(&packed),
        2 * rgb.width,
        rgb.height,
    )?
    .buf;
    park_rgb(&rgb.key, &buffer);
    Ok(buffer)
}

/// `len` pixels of a packed camera RGB, on the host.
pub(super) fn download_rgb(buffer: &wgpu::Buffer, len: usize) -> Result<Vec<[f32; 3]>, String> {
    use rayon::prelude::*;
    let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
    let words = plumbing::download_u32(&gpu, buffer, 2 * len)?;
    let half = |bits: u32| half::f16::from_bits(bits as u16).to_f32();
    Ok(words
        .par_chunks_exact(2)
        .map(|pair| [half(pair[0]), half(pair[0] >> 16), half(pair[1])])
        .collect())
}

/// The frame's samples with the camera RGB's channel at each site
/// (`remosaic_rgb` in gpu.wgsl), for a demosaic that has to read a mosaic.
pub(super) fn remosaic_rgb(
    frame: &RawLinearFrame,
    original: &[f32],
    rgb: &super::ModelRgb,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<f32>, String> {
    let gpu = crate::gpu::context::current().ok_or("GPU context unavailable")?;
    // The original samples, the packed RGB and the output.
    let _permit = device_permit(
        need::bytes(16, rgb.width, rgb.height),
        stage_part(),
        cancelled,
    )
    .ok_or("sensor denoise blend cancelled")?;
    let cfa = frame.cfa().ok_or("missing CFA")?;
    let pattern: [u32; 36] = std::array::from_fn(|i| cfa.color_at(i / 6, i % 6) as u32);
    let pattern = upload(&gpu, "sensor-denoise-cfa", bytemuck::cast_slice(&pattern))?;
    let clips = upload(
        &gpu,
        "sensor-denoise-clips",
        bytemuck::cast_slice(&rgb.clips),
    )?;
    let input = GpuPlane::upload(&gpu, original, rgb.width, rgb.height)?;
    let model = rgb_buffer(&gpu, rgb)?;
    let output = GpuPlane::allocate(&gpu, rgb.width, rgb.height)?;
    let step = plumbing::make_step_params(
        &gpu.device,
        &pipelines(&gpu).remosaic_rgb,
        &Params {
            w: rgb.width,
            h: rgb.height,
            amount: rgb.strength,
            highlight: rgb.fade,
            ..Params::default()
        },
        &[
            (1, &input.buf),
            (3, &output.buf),
            (4, &pattern),
            (6, &clips),
            (7, &model),
        ],
        (rgb.width, rgb.height),
    )?;
    plumbing::submit_steps(&gpu, &[step])?;
    plumbing::download_plane(&gpu, &output.buf, original.len())
}

/// The model RGB over the stage's resident demosaic (`blend_rgb` in gpu.wgsl),
/// export and preview. It runs after the demosaic has freed its CFA plane and
/// scratch, so the packed RGB fits in the stage's own device grant.
pub(crate) fn blend_rgb_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    rgb: &super::ModelRgb,
) -> Result<(), String> {
    if (frame.width, frame.height) != (rgb.width, rgb.height) {
        return Err("TreeNet camera RGB does not match the demosaic".into());
    }
    let model = rgb_buffer(ctx, rgb)?;
    let clips = upload(
        ctx,
        "sensor-denoise-clips",
        bytemuck::cast_slice(&rgb.clips),
    )?;
    let step = plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx).blend_rgb,
        &Params {
            w: frame.width,
            h: frame.height,
            amount: rgb.strength,
            highlight: rgb.fade,
            ..Params::default()
        },
        &[(2, &frame.buf), (7, &model), (6, &clips)],
        (frame.width, frame.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}
