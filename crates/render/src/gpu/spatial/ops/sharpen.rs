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
// wgpu compute port of `operators::detail::sharpening` (capture sharpening,
// pixel-scale detail in stops with a halo limit). The CPU operator is the
// reference, mirrored primitive by primitive: luma plane (color::LUMA_*) →
// exact gaussian USM blur (`unsharp_luma_band_cancellable`) → edge mask (gradient →
// gaussian → smoothstep knee, `filters::edge_mask`, the X-Trans class-(a)
// guard) → the stops kick. Slider→kernel mapping (`kernel_params`) and knee
// (`edge_mask_knee()`) are the CPU's own. The gradient / smoothstep / conv
// pipelines are shared with clarity; this module adds only `usm_kick`.
//
// Parity is tolerance-based, locked by crates/render/tests/gpu_parity/.
// Runs only inside a chain run (`spatial::chain`) on an initialized
// GpuContext. With a device active, interactive sharpening always takes this
// arm; the CPU row is the atomic fallback.

use std::time::{Duration, Instant};

use wgpu::util::BufferInitDescriptor;

use crate::color;
use crate::filters;
use crate::operators::detail::DetailScale;
use crate::operators::detail::sharpening::{
    SharpeningParams, halo_limit, kernel_params, native_radius,
};
use crate::operators::detail::sharpening_native::{
    CapturedNativeDetail, DeviceDetailPlanes, MaterialPlanes, NativeDetailRoute,
    PreviewDetailMaterial,
};
use crate::pipeline::LinearImage;

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage, PassParams, PassStep, make_step, plane};
use super::resample;

#[derive(Clone, Copy, Debug, Default)]
pub struct SharpenTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

/// Upload → USM passes → readback — the harness/bench entry. `image` is
/// written only after every pass and the readback succeeded.
pub fn apply_linear(
    ctx: &GpuContext,
    image: &mut LinearImage,
    params: &SharpeningParams,
    scale: DetailScale,
) -> Result<SharpenTimings, String> {
    let mut timings = SharpenTimings::default();
    if kernel_params(params, scale).is_none() || image.pixels.is_empty() {
        return Ok(timings); // identity no-op fast path (CPU parity)
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    timings.upload = t.elapsed();
    let t = Instant::now();
    apply_resident(ctx, &gpu_img, params, scale)?;
    timings.submit = t.elapsed();
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    timings.readback = t.elapsed();
    Ok(timings)
}

/// The resident-buffer op (chaining convention): reads and writes `gpu_img.buf`
/// in place, so a run of chained ops pays one upload and one readback. Same
/// kernel params as the CPU row — the entry the develop chain dispatches.
pub fn apply_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    params: &SharpeningParams,
    scale: DetailScale,
) -> Result<(), String> {
    apply_resident_with_route(ctx, gpu_img, params, scale, &NativeDetailRoute::Standard)
}

pub fn apply_resident_with_route(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    params: &SharpeningParams,
    scale: DetailScale,
    route: &NativeDetailRoute,
) -> Result<(), String> {
    apply_resident_in_window(ctx, gpu_img, params, scale, route, None)
}

/// [`apply_resident_with_route`] on a regional buffer cut at `window` of its
/// canvas: a tier material covers the canvas and is read at the window.
pub(crate) fn apply_resident_in_window(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    params: &SharpeningParams,
    scale: DetailScale,
    route: &NativeDetailRoute,
    window: plumbing::CanvasWindow,
) -> Result<(), String> {
    if let NativeDetailRoute::Material(material) = route {
        return apply_material_resident(ctx, gpu_img, material, params, window);
    }
    let Some((sigma, amount, limit, mask_sigma, masking)) = kernel_params(params, scale) else {
        return Ok(()); // identity no-op fast path (CPU parity)
    };
    let capture = route
        .capture()
        .filter(|_| window.is_none_or(|(canvas, region)| region.is_full_canvas(canvas)));
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok(());
    }
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (gpu_img.width, gpu_img.height);

    let luma = plane(device, n, "usm-luma")?;
    let blurred = plane(device, n, "usm-blur")?;
    let grad = plane(device, n, "usm-grad")?;
    let mask = plane(device, n, "usm-mask")?;
    let ping = plane(device, n, "usm-ping")?;
    let mut steps: Vec<PassStep> = Vec::new();

    steps.push(make_step(
        device,
        &pl.luma_from_rgba,
        PassParams {
            f0: color::LUMA_R,
            f1: color::LUMA_G,
            f2: color::LUMA_B,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(1, &gpu_img.buf), (4, &luma)],
        dims,
    )?);
    // USM low-pass (unsharp_luma_band_cancellable's gaussian, exact taps at this σ).
    plumbing::push_gaussian_blur(&mut steps, device, pl, &luma, &ping, &blurred, dims, sigma)?;
    // Edge mask (filters::edge_mask): gradient → gaussian σ.max(0.5) →
    // smoothstep knee, the same stage plan as the clarity port.
    steps.push(make_step(
        device,
        &pl.gradient,
        PassParams::plane(dims.0, dims.1),
        &[(2, &luma), (4, &grad)],
        dims,
    )?);
    plumbing::push_gaussian_blur(
        &mut steps,
        device,
        pl,
        &grad,
        &ping,
        &grad,
        dims,
        mask_sigma.max(0.5),
    )?;
    let (lo, hi) = filters::edge_mask_knee();
    steps.push(make_step(
        device,
        &pl.smoothstep_map,
        PassParams {
            f0: lo,
            f1: hi,
            ..PassParams::plane(dims.0, dims.1)
        },
        &[(2, &grad), (4, &mask)],
        dims,
    )?);
    steps.push(make_step(
        device,
        &pl.usm_kick,
        PassParams {
            f0: amount,
            f1: limit,
            f2: masking,
            f3: if capture.is_some() { 1.0 } else { 0.0 },
            ..PassParams::plane(dims.0, dims.1)
        },
        &[
            (1, &gpu_img.buf),
            (2, &luma),
            (3, &blurred),
            (4, &mask),
            (5, &ping),
        ],
        dims,
    )?);

    plumbing::submit_steps(ctx, &steps)?;
    // The capture keeps its planes where they were computed: the session parks
    // them and builds each tier's material on the device, nothing is read back.
    if let Some(capture) = capture {
        capture.publish(CapturedNativeDetail::Device(DeviceDetailPlanes {
            width: gpu_img.width,
            height: gpu_img.height,
            radius: sigma,
            luma: std::sync::Arc::new(luma.into_buffer()),
            mask: std::sync::Arc::new(mask.into_buffer()),
            highpass: std::sync::Arc::new(ping.into_buffer()),
        }));
    }
    Ok(())
}

/// The tier material of a device capture, built on the device as
/// `sharpening_native::build_basis`/`build_material` build it on the host: the
/// high-pass at the native radius (rebuilt when the capture's radius differs),
/// the detail in stops and the edge mask, the area resize to the
/// tier, and the two planes `usm_material` composes. Returns the capture
/// planes to keep (with the rebuilt high-pass, if any) and the material.
pub fn build_material_resident(
    ctx: &GpuContext,
    planes: &DeviceDetailPlanes,
    params: &SharpeningParams,
    max_dim: u32,
) -> Result<(DeviceDetailPlanes, PreviewDetailMaterial), String> {
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let dims = (planes.width, planes.height);
    let n = (planes.width as usize) * (planes.height as usize);
    let radius = native_radius(params);
    let planes = if planes.radius.to_bits() == radius.to_bits() {
        planes.clone()
    } else {
        let blurred = plane(device, n, "native-detail-blur")?;
        let ping = plane(device, n, "native-detail-ping")?;
        let highpass = plane(device, n, "native-detail-highpass")?;
        let mut steps: Vec<PassStep> = Vec::new();
        plumbing::push_gaussian_blur(
            &mut steps,
            device,
            pl,
            &planes.luma,
            &ping,
            &blurred,
            dims,
            radius,
        )?;
        steps.push(make_step(
            device,
            &pl.native_detail_highpass,
            PassParams::plane(dims.0, dims.1),
            &[(2, &planes.luma), (3, &blurred), (5, &highpass)],
            dims,
        )?);
        plumbing::submit_steps(ctx, &steps)?;
        DeviceDetailPlanes {
            radius,
            highpass: std::sync::Arc::new(highpass.into_buffer()),
            ..planes.clone()
        }
    };
    let packed = GpuImage::allocate(ctx, planes.width, planes.height)?;
    let pack = make_step(
        device,
        &pl.native_detail_pack,
        PassParams {
            f1: halo_limit(params.detail),
            ..PassParams::plane(dims.0, dims.1)
        },
        &[
            (1, &packed.buf),
            (2, &planes.luma),
            (3, &planes.highpass),
            (4, &planes.mask),
        ],
        dims,
    )?;
    plumbing::submit_steps(ctx, &[pack])?;
    let (resized, _) = resample::resize_resident(ctx, packed, max_dim)?;
    let tier = (resized.width, resized.height);
    let len = (tier.0 as usize) * (tier.1 as usize);
    let plain = plane(device, len, "native-detail-plain")?;
    let masked = plane(device, len, "native-detail-masked")?;
    let split = make_step(
        device,
        &pl.native_detail_split,
        PassParams::plane(tier.0, tier.1),
        &[(1, &resized.buf), (5, &plain), (6, &masked)],
        tier,
    )?;
    plumbing::submit_steps(ctx, &[split])?;
    let material = PreviewDetailMaterial {
        width: tier.0,
        height: tier.1,
        radius,
        detail: params.detail.clamp(0.0, 1.0),
        planes: MaterialPlanes::Device {
            plain: std::sync::Arc::new(plain.into_buffer()),
            masked: std::sync::Arc::new(masked.into_buffer()),
        },
    };
    Ok((planes, material))
}

fn apply_material_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    material: &PreviewDetailMaterial,
    params: &SharpeningParams,
    window: plumbing::CanvasWindow,
) -> Result<(), String> {
    let window = window.filter(|(canvas, region)| !region.is_full_canvas(*canvas));
    let (canvas, frame) = match window {
        Some((canvas, region)) => (canvas, region.extent()),
        None => (
            (gpu_img.width, gpu_img.height),
            (gpu_img.width, gpu_img.height),
        ),
    };
    if canvas != (material.width, material.height) || frame != (gpu_img.width, gpu_img.height) {
        return Err("native sharpening material dimensions do not match the resident frame".into());
    }
    let device = &ctx.device;
    let upload = |label, values: &[f32]| {
        plumbing::create_buffer_init_checked(
            device,
            &BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(values),
                usage: wgpu::BufferUsages::STORAGE,
            },
        )
    };
    let (plain, masked) = match &material.planes {
        MaterialPlanes::Host { plain, masked } => {
            if plain.len() != masked.len() {
                return Err("native sharpening material planes disagree".into());
            }
            (
                std::sync::Arc::new(upload("usm-native-plain", plain)?),
                std::sync::Arc::new(upload("usm-native-masked", masked)?),
            )
        }
        MaterialPlanes::Device { plain, masked } => (plain.clone(), masked.clone()),
    };
    let (plain, masked) = match window {
        Some((canvas, region)) => {
            let crop = |plane: &wgpu::Buffer, label: &str| {
                plumbing::crop_rows(ctx, plane, canvas.0, region, 4, label).map(std::sync::Arc::new)
            };
            (
                crop(&plain, "usm-native-plain-window")?,
                crop(&masked, "usm-native-masked-window")?,
            )
        }
        None => (plain, masked),
    };
    let step = make_step(
        device,
        &plumbing::pipelines(ctx).usm_material,
        PassParams {
            f0: params.amount,
            f1: params.masking.clamp(0.0, 1.0),
            ..PassParams::plane(gpu_img.width, gpu_img.height)
        },
        &[(1, &gpu_img.buf), (2, &plain), (3, &masked)],
        (gpu_img.width, gpu_img.height),
    )?;
    plumbing::submit_steps(ctx, &[step])
}

/// The regional support radius of capture sharpening at `scale`, from the
/// same resolved kernel the CPU row and this port run. The kick at a pixel
/// reads only the luma, high-pass and edge-mask planes at that pixel: the
/// high-pass reaches `ceil(3 sigma)` pixels, and the mask (one gradient pixel
/// plus its own blur) weighs the kick only through Masking, so at zero it adds
/// nothing.
pub(crate) fn region_halo(
    params: &crate::operators::detail::sharpening::SharpeningParams,
    scale: crate::operators::detail::DetailScale,
) -> u32 {
    let Some((sigma, _, _, mask_sigma, masking)) =
        crate::operators::detail::sharpening::kernel_params(params, scale)
    else {
        return 0;
    };
    let radius = |sigma: f32| ((sigma * 3.0).ceil() as u32).max(1);
    let high_pass = radius(sigma);
    if masking > 0.0 {
        high_pass.max(radius(mask_sigma.max(0.5)) + 1)
    } else {
        high_pass
    }
}
