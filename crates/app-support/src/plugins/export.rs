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

use std::io::Cursor;
use std::path::Path;

use redlnx_common::plugins::{PluginImageFormat, PluginSelection};
use redlnx_render::color::{OutputProfile, inv3, mat3_mul_vec3};
use redlnx_render::{LinearImage, OutputFormat, RenderOptions};

pub fn gate(selections: &[PluginSelection], format: OutputFormat) -> Result<(), String> {
    if selections.is_empty() {
        return Ok(());
    }
    if format == OutputFormat::Tiff32Float {
        return Err("enhancer plugins require a display-referred export".into());
    }
    if selections.len() > 2 {
        return Err("at most one plugin per post-develop slot".into());
    }
    let mut slots = Vec::new();
    for selection in selections {
        if slots.contains(&selection.slot) {
            return Err("duplicate plugin export slot".into());
        }
        slots.push(selection.slot);
        super::resolve(selection)?;
    }
    Ok(())
}

/// After a failed run, the plugin's executable is opened as its start would
/// read it: one an antivirus removed or a policy refuses is listed with the
/// plugin, whose reinstall brings it back.
fn record_refused_executable(plugin: &redlnx_engine::plugins::InstalledPlugin) {
    use crate::command_support::security_block::{self, Feature};
    let Some(entry) = plugin
        .manifest
        .entries
        .get(redlnx_engine::plugins::platform())
    else {
        return;
    };
    let executable = plugin.directory.join(&entry.executable.file);
    let scope = Some(plugin.manifest.id.as_str());
    match std::fs::File::open(&executable) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            security_block::record_missing(Feature::Plugin, scope, &executable, &error);
        }
        Err(error) => {
            security_block::record(Feature::Plugin, scope, &executable, &error);
        }
    }
}

pub fn apply(
    image: &LinearImage,
    profile: OutputProfile,
    selections: &[PluginSelection],
    progress: &(dyn Fn(redlnx_engine::plugins::PluginProgress) + Send + Sync),
) -> Result<Option<LinearImage>, String> {
    if selections.is_empty() {
        return Ok(None);
    }
    let to_srgb = inv3(&profile.srgb_to_output()).ok_or("output profile matrix is singular")?;
    let mut current = LinearImage {
        width: image.width,
        height: image.height,
        pixels: image
            .pixels
            .iter()
            .map(|pixel| mat3_mul_vec3(&to_srgb, *pixel))
            .collect(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("plugin runtime unavailable: {error}"))?;
    let host = std::env::current_exe().map_err(|error| error.to_string())?;
    for selection in selections {
        let _running = super::PluginExportRun::enter();
        let plugin = super::resolve(selection)?;
        let parameters = plugin.manifest.resolve_parameters(&selection.parameters)?;
        if let Some(scale) = parameters.get("scale").and_then(serde_json::Value::as_f64) {
            let pixels = f64::from(current.width) * f64::from(current.height);
            let required = (pixels * (24.0 + 22.0 * scale.max(1.0).powi(2))).ceil();
            if !required.is_finite() || required > render_part_bytes() as f64 {
                return Err("insufficient memory for requested plugin upscale".into());
            }
        }
        let mut options = RenderOptions {
            format: match plugin.manifest.image_format {
                PluginImageFormat::Png8 => OutputFormat::Png,
                PluginImageFormat::Png16 => OutputFormat::Png16,
            },
            metadata: Some(Default::default()),
            output_profile: OutputProfile::Srgb,
            ..RenderOptions::default()
        };
        options.watermark = None;
        let (input, _) = redlnx_render::encoders::encode_to_memory(&current, &options)
            .map_err(|error| error.to_string())?;
        let (output, _provenance) = runtime
            .block_on(redlnx_engine::plugins::run(
                &plugin,
                selection,
                &crate::app_paths::default_app_data_dir(),
                &input,
                &super::CANCELLED,
                progress,
                Some(&host),
            ))
            .inspect_err(|_| record_refused_executable(&plugin))?;
        drop(input);
        let (width, height) =
            image::ImageReader::with_format(Cursor::new(&output), image::ImageFormat::Png)
                .into_dimensions()
                .map_err(|error| format!("plugin output PNG header: {error}"))?;
        if width == 0 || height == 0 {
            return Err("plugin output dimensions are empty".into());
        }
        let parameters = plugin.manifest.resolve_parameters(&selection.parameters)?;
        if let Some(scale) = parameters.get("scale").and_then(serde_json::Value::as_f64) {
            let expected = (
                (f64::from(current.width) * scale).round() as u32,
                (f64::from(current.height) * scale).round() as u32,
            );
            if (width, height) != expected {
                return Err("plugin output does not match requested upscale dimensions".into());
            }
        }
        let output_memory = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(22))
            .ok_or("plugin output dimensions overflow allocation budget")?;
        let available = render_part_bytes();
        if output_memory > available {
            return Err("insufficient memory for plugin output dimensions".into());
        }
        let mut reader =
            image::ImageReader::with_format(Cursor::new(output), image::ImageFormat::Png);
        drop(std::mem::take(&mut current.pixels));
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(available);
        reader.limits(limits);
        let decoded = reader
            .decode()
            .map_err(|error| format!("plugin output is not a valid PNG: {error}"))?
            .to_rgb16();
        current = LinearImage {
            width,
            height,
            pixels: decoded
                .pixels()
                .map(|pixel| {
                    pixel
                        .0
                        .map(|value| redlnx_render::color::srgb_decode(f32::from(value) / 65535.0))
                })
                .collect(),
        };
    }
    let from_srgb = profile.srgb_to_output();
    for pixel in &mut current.pixels {
        *pixel = mat3_mul_vec3(&from_srgb, *pixel);
    }
    Ok(Some(current))
}

pub fn encode(
    image: &LinearImage,
    output: &Path,
    options: &RenderOptions,
    selections: &[PluginSelection],
    progress: &(dyn Fn(redlnx_engine::plugins::PluginProgress) + Send + Sync),
) -> Result<u64, String> {
    gate(selections, options.format)?;
    let enhanced = apply(image, options.output_profile, selections, progress)?;
    redlnx_render::encode_watermarked(enhanced.as_ref().unwrap_or(image), output, options)
        .map_err(|error| error.to_string())?;
    std::fs::metadata(output)
        .map(|metadata| metadata.len())
        .map_err(|error| error.to_string())
}

pub fn render(
    source: &Path,
    adjustments: &redlnx_common::DevelopSettings,
    output: &Path,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    selections: &[PluginSelection],
    progress: &(dyn Fn(redlnx_engine::plugins::PluginProgress) + Send + Sync),
) -> Result<u64, String> {
    gate(selections, options.format)?;
    let prepared = match denoise_strength {
        Some(strength) => {
            redlnx_render::prepare_render_with_denoise(source, adjustments, options, strength)
        }
        None => redlnx_render::prepare_render(source, adjustments, options),
    }
    .map_err(|error| error.to_string())?;
    encode(
        &prepared.image,
        output,
        &prepared.options,
        selections,
        progress,
    )
}

pub fn additional_memory(
    width: u32,
    height: u32,
    cap: Option<u32>,
    selections: &[PluginSelection],
) -> Result<u64, String> {
    if selections.is_empty() {
        return Ok(0);
    }
    let ratio = cap.filter(|cap| *cap > 0).map_or(1.0, |cap| {
        (f64::from(cap) / f64::from(width.max(height))).min(1.0)
    });
    let pixels = f64::from(width) * f64::from(height) * ratio * ratio;
    let mut scale = 1.0;
    for selection in selections {
        let plugin = super::resolve(selection)?;
        let parameters = plugin.manifest.resolve_parameters(&selection.parameters)?;
        scale *= parameters
            .get("scale")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(1.0)
            .max(1.0);
    }
    // Host output: RGB16 decode + f32 RGB; NCNN output and codec scratch need four more bytes per pixel.
    Ok((pixels * (24.0 + 22.0 * scale * scale)).ceil() as u64)
}

/// A plugin round trip stays within the RAM render part its export draws on.
fn render_part_bytes() -> u64 {
    redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
        .capacity_bytes()
}
