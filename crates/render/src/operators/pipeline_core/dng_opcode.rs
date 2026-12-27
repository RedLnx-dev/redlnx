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
// DNG 1.7.1.0 opcode application. Gain-map interpolation follows the
// DNG SDK pixel-center convention and darktable rawprepare.c (GPL-3.0+).

use rayon::prelude::*;
use redlnx_core::{
    DngFixVignetteRadial, DngGainMap, DngOpcode, DngOpcodeKind, DngWarpRectilinear, RawLinearFrame,
};

use crate::operators::geometry::autofit::{self, FitRect};
use crate::operators::geometry::resample;
use crate::pipeline::LinearImage;

pub(crate) fn should_apply(opcode: &DngOpcode, preview_quality: bool) -> bool {
    !preview_quality || !opcode.skip_if_preview()
}

fn touches_pixels(opcode: &DngOpcode, preview_quality: bool) -> bool {
    should_apply(opcode, preview_quality)
        && matches!(
            opcode.kind,
            DngOpcodeKind::GainMap(_)
                | DngOpcodeKind::WarpRectilinear(_)
                | DngOpcodeKind::FixVignetteRadial(_)
        )
}

pub(crate) fn has_stage2_work(frame: &RawLinearFrame, preview_quality: bool) -> bool {
    frame
        .dng_opcodes()
        .list2
        .iter()
        .any(|opcode| touches_pixels(opcode, preview_quality))
}

pub(crate) fn has_stage3_work(frame: &RawLinearFrame, preview_quality: bool) -> bool {
    frame
        .dng_opcodes()
        .list3
        .iter()
        .any(|opcode| touches_pixels(opcode, preview_quality))
}

pub(crate) fn apply_stage2(frame: &mut RawLinearFrame, preview_quality: bool) {
    let opcodes = frame.dng_opcodes().list2.clone();
    for opcode in &opcodes {
        if !should_apply(opcode, preview_quality) {
            continue;
        }
        match &opcode.kind {
            DngOpcodeKind::GainMap(map) => frame.apply_dng_gain_map(map),
            DngOpcodeKind::WarpRectilinear(warp) => apply_warp_to_frame(frame, warp),
            DngOpcodeKind::FixVignetteRadial(vignette) => {
                frame.apply_dng_fix_vignette(vignette);
            }
            _ => {}
        }
    }
}

pub(crate) fn apply_stage3(image: &mut LinearImage, frame: &RawLinearFrame, preview_quality: bool) {
    for opcode in &frame.dng_opcodes().list3 {
        if !should_apply(opcode, preview_quality) {
            continue;
        }
        match &opcode.kind {
            DngOpcodeKind::GainMap(map) => {
                apply_gain_map_to_image(image, map, frame.width as u32, frame.height as u32);
            }
            DngOpcodeKind::WarpRectilinear(warp) => apply_warp_to_image(image, warp, true),
            DngOpcodeKind::FixVignetteRadial(vignette) => {
                apply_vignette_to_image(image, vignette);
            }
            _ => {}
        }
    }
}

pub(crate) fn apply_stage3_accelerated(
    image: &mut LinearImage,
    frame: &RawLinearFrame,
    preview_quality: bool,
) {
    if !has_stage3_work(frame, preview_quality) {
        return;
    }
    #[cfg(feature = "gpu")]
    if let Some(ctx) = crate::gpu::context::current() {
        let result = (|| -> std::result::Result<_, String> {
            let device = crate::gpu::spatial::GpuImage::upload(&ctx, image)?;
            let device = crate::gpu::spatial::ops::dng_opcode::apply_resident(
                &ctx,
                device,
                frame,
                preview_quality,
            )?;
            device.download(&ctx)
        })();
        match result {
            Ok(output) => {
                redlnx_common::trace_event!(
                    "dng_stage3_host_seam",
                    "frame_readback_bytes={} boundary={}",
                    u64::from(output.width) * u64::from(output.height) * 16,
                    "list3-before-host-camera-consumer"
                );
                *image = output;
                return;
            }
            Err(error) => tracing::warn!(%error, "DNG stage3 GPU failed; atomic CPU recovery"),
        }
    }
    apply_stage3(image, frame, preview_quality);
}

fn apply_vignette_to_image(image: &mut LinearImage, vignette: &DngFixVignetteRadial) {
    let width = image.width;
    let height = image.height;
    if width == 0 || height == 0 {
        return;
    }
    image
        .pixels
        .par_iter_mut()
        .enumerate()
        .for_each(|(index, pixel)| {
            let x = index as u32 % width;
            let y = index as u32 / width;
            let gain = vignette.gain_at(x, y, width, height);
            for value in pixel {
                // List3 runs after highlight recovery folded its headroom into
                // the buffer: values above 1 are recovered light, so clamp the
                // lower bound only.
                *value = (*value * gain).max(0.0);
            }
        });
}

fn apply_warp_to_frame(frame: &mut RawLinearFrame, warp: &DngWarpRectilinear) {
    let cpp = frame.cpp();
    if cpp != 1 && cpp != 3 {
        tracing::warn!(
            cpp,
            "DNG WarpRectilinear skipped for unsupported component count"
        );
        return;
    }
    let active = frame.active_samples();
    if active.len() != frame.width.saturating_mul(frame.height).saturating_mul(cpp) {
        tracing::warn!("DNG WarpRectilinear skipped because the active RAW plane is incomplete");
        return;
    }
    let pixels = if cpp == 1 {
        active.iter().map(|value| [*value, 0.0, 0.0]).collect()
    } else {
        active
            .as_chunks::<3>()
            .0
            .iter()
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect()
    };
    let mut image = LinearImage {
        width: frame.width as u32,
        height: frame.height as u32,
        pixels,
    };
    apply_warp_to_image(&mut image, warp, false);
    let active = if cpp == 1 {
        image
            .pixels
            .iter()
            .map(|pixel| pixel[0])
            .collect::<Vec<_>>()
    } else {
        image.pixels.iter().flatten().copied().collect::<Vec<_>>()
    };
    if !frame.replace_active_samples(&active) {
        tracing::warn!("DNG WarpRectilinear output did not fit the active RAW plane");
    }
}

fn apply_gain_map_to_image(
    image: &mut LinearImage,
    map: &DngGainMap,
    native_width: u32,
    native_height: u32,
) {
    if image.width == 0 || image.height == 0 {
        return;
    }
    let width = image.width;
    let height = image.height;
    for y in 0..height {
        let native_y = (((y as f64 + 0.5) * native_height as f64 / height as f64).floor() as u32)
            .min(native_height.saturating_sub(1));
        for x in 0..width {
            let native_x = (((x as f64 + 0.5) * native_width as f64 / width as f64).floor() as u32)
                .min(native_width.saturating_sub(1));
            let pixel = &mut image.pixels[(y * width + x) as usize];
            for plane in map.plane..map.plane.saturating_add(map.planes) {
                if plane >= 3 || !map.applies_to(native_x, native_y, plane) {
                    continue;
                }
                let gain = map.gain_at(x, y, width, height, plane);
                // Same headroom contract as the vignette opcode above: a
                // recovered highlight above 1 is carried through, not clipped.
                pixel[plane as usize] = (pixel[plane as usize] * gain).max(0.0);
            }
        }
    }
}

fn apply_warp_to_image(image: &mut LinearImage, warp: &DngWarpRectilinear, constrain_crop: bool) {
    let width = image.width as usize;
    let height = image.height as usize;
    if width < 2 || height < 2 {
        return;
    }
    let fit = constrain_crop
        .then(|| warp_fit_rect(width, height, warp))
        .flatten()
        .unwrap_or(FitRect {
            x0: 0,
            y0: 0,
            x1: width,
            y1: height,
        });
    let source = std::mem::take(&mut image.pixels);
    let output_width = fit.width();
    let output_height = fit.height();
    let mut output = vec![[0.0; 3]; output_width * output_height];
    resample::fill_tiled(
        &mut output,
        output_width,
        output_height,
        |output_x, output_y| {
            let x = output_x + fit.x0;
            let y = output_y + fit.y0;
            let mut pixel = [0.0; 3];
            for (plane, value) in pixel.iter_mut().enumerate() {
                let (source_x, source_y) = warp.source_position(
                    x as f64,
                    y as f64,
                    width as u32,
                    height as u32,
                    plane as u32,
                );
                // List3 runs after highlight recovery folded its headroom into
                // the buffer: values above 1 are recovered light, so clamp the
                // lower bound only.
                *value = sample_channel(&source, width, height, source_x, source_y, plane).max(0.0);
            }
            pixel
        },
    );
    image.width = output_width as u32;
    image.height = output_height as u32;
    image.pixels = output;
}

pub(crate) fn warp_fit_rect(
    width: usize,
    height: usize,
    warp: &DngWarpRectilinear,
) -> Option<FitRect> {
    let valid = |x: f32, y: f32| {
        (0..3).all(|plane| {
            let (source_x, source_y) =
                warp.source_position(x as f64, y as f64, width as u32, height as u32, plane);
            source_x >= 0.0
                && source_y >= 0.0
                && source_x <= width as f64 - 1.0
                && source_y <= height as f64 - 1.0
        })
    };
    let aspect = (width as f32 - 1.0) / (height as f32 - 1.0).max(1.0);
    autofit::largest_valid_rect(width, height, Some(aspect), &valid)
}

fn sample_channel(
    source: &[[f32; 3]],
    width: usize,
    height: usize,
    x: f64,
    y: f64,
    plane: usize,
) -> f32 {
    let x = x.clamp(0.0, width as f64 - 1.0);
    let y = y.clamp(0.0, height as f64 - 1.0);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = (x - x0 as f64) as f32;
    let ty = (y - y0 as f64) as f32;
    let top = source[y0 * width + x0][plane] * (1.0 - tx) + source[y0 * width + x1][plane] * tx;
    let bottom = source[y1 * width + x0][plane] * (1.0 - tx) + source[y1 * width + x1][plane] * tx;
    top * (1.0 - ty) + bottom * ty
}

#[cfg(test)]
#[path = "dng_opcode_tests.rs"]
mod tests;
