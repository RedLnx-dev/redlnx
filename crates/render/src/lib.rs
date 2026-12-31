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
// RedLnx render: the develop operators and the raster export of a RAW and its
// develop settings to JPEG/WebP/AVIF/TIFF.
//
// Ported material is credited in the header of the file that carries it and in
// NOTICE; all of it is AGPL-3.0 compatible upstream.

pub mod build_provenance;
#[cfg(feature = "ai-denoise")]
mod cfa_denoise;
#[cfg(feature = "ai-denoise")]
pub use cfa_denoise::NcnnBatchHold;
#[cfg(feature = "ai-denoise")]
pub use cfa_denoise::{inference_running, wait_inference_change};
pub mod admission_lane;
pub mod color;
pub mod colour_bridge;
pub mod denoise_plane;
mod denoise_plane_codec;
mod denoise_plane_jxl;
mod denoise_plane_sensor_jxl;
pub mod display_domain;
pub mod edit_cost;
pub mod encoders;
pub mod export_cancel;
mod export_chain;
pub mod filters;
pub mod fp_mode;
pub mod frame_context;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod icc;
pub(crate) mod monotone;
#[cfg(feature = "ai-denoise")]
pub mod ncnn;
pub mod noise_model;
pub mod noise_profiles_db;
pub mod nonraw;
pub mod nr_execution;
#[cfg(feature = "ai-denoise")]
pub mod nr_preprocess_oracle;
#[cfg(feature = "ai-denoise")]
pub mod nr_worker;
pub mod oklab;
pub mod op_table;
pub mod operators;
pub mod packs;
pub mod param_hash;
pub mod phase_marks;
pub mod physical_resolution;
pub mod pipeline;
#[cfg(feature = "gpu")]
pub mod presenter;
pub mod preview;
mod preview_frame;
pub mod print_window;
pub mod render_identity;
pub mod retouch_fills;
pub mod scope_readout;
#[cfg(feature = "gpu")]
pub mod soft_proof;
pub mod spline;
pub mod watermark;
pub mod wavelet;

use std::path::Path;

use redlnx_common::DevelopSettings;

pub use encoders::metadata::EXPORT_IDENTITY_ENV;

pub use nonraw::{
    NONRAW_OPERATOR_SET, NonRawColorSource, NonRawOperator, decode_display_linear,
    decode_display_linear_with_source, is_nonraw_render_extension, render_nonraw_to_file,
    render_nonraw_with_profile_luts,
};
/// Per-render mask selections carried from the scene mask row to the display
/// seam, where the local point curves run. Owned by the caller that cut the
/// checkpoint the seam will consume.
pub use operators::curve::local::Stack as LocalCurveSelections;
pub use physical_resolution::PhysicalResolutionDpi;
#[cfg(feature = "gpu")]
pub use pipeline::TonescaleDeviceCheckpoint;
pub use pipeline::{
    LinearImage, RenderContext, crop_linear, render, render_scene_linear,
    render_scene_linear_rasters, render_scene_linear_rasters_with_denoise, render_with,
    render_with_profile, render_with_profile_luts, render_with_profile_luts_rasters,
    render_with_profile_luts_rasters_denoise,
};
pub use preview::{
    NativePointColorPick, PointColorSeam, PreviewBase, bakes_raw_auto_ca,
    neutral_model_input_srgb8, prepare_fast_preview_base,
    prepare_fast_preview_base_adjusted_cancellable, prepare_fast_preview_base_hl,
    prepare_preview_base, prepare_preview_base_adjusted,
    prepare_preview_base_adjusted_with_denoise,
    prepare_preview_base_adjusted_with_denoise_cancellable, prepare_preview_base_hl,
    prepare_preview_base_hl_with_denoise, render_colorist_source, render_colour_rows_source,
    render_from_base, render_point_color_source, render_point_color_source_from_checkpoint,
    render_post_tonal_from_base, sample_depth_source, sample_point_color_source,
};
// Scenario-A 3D-LUT infra (Layer 1). Opt-in, not in the default render path.
pub use operators::lut3d::{
    Lut3D, LutEncoding, LutError, apply_3d_lut, apply_3d_lut_weighted, bake_lut_from_chain,
    load_hald_clut, load_hald_clut_resampled, read_cube, write_cube,
};
// The look-pack road (bundled + user packs, scanned identically). Resolves
// each entry through the LUT infra above; applied via `apply_3d_lut`.
pub use packs::{
    PackColorspace, PackEntry, PackKind, PackLoader, PackLook, PackManifest, PackRegistry,
};

/// What this build contains, as the one line every RedLnx entry point prints at
/// startup (the app logs it, dev binaries write it to stderr): a compiled-out
/// feature degrades silently otherwise. The `cfg!`s are evaluated in this
/// crate, so the line reports the render features the caller links against.
pub fn build_features_line() -> String {
    fn state(on: bool) -> &'static str {
        if on { "on" } else { "off" }
    }
    format!(
        "build features: gpu={} ai-denoise={} avif={}",
        state(cfg!(feature = "gpu")),
        state(cfg!(feature = "ai-denoise")),
        state(cfg!(feature = "avif")),
    )
}

/// Puts a dev binary (diagnostic, bench, harness, example) on the app's engine
/// (the GPU context the app opens) and returns the startup line. `cpu` is the
/// binary's `--cpu` flag, the only way to get the CPU rows. Without an adapter a
/// GPU run panics, so CPU-fallback numbers never carry a GPU label.
pub fn dev_engine(cpu: bool) -> String {
    if cpu {
        return "engine: cpu (--cpu)".to_owned();
    }
    #[cfg(feature = "gpu")]
    {
        let ctx = gpu::context::require_gpu();
        format!(
            "engine: gpu | adapter: {} (backend {})",
            ctx.adapter_name, ctx.backend
        )
    }
    #[cfg(not(feature = "gpu"))]
    panic!("engine: built without the gpu feature; pass --cpu")
}

/// Output file format selectable by callers (UI flag, CLI arg).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Jpeg,
    Webp,
    WebpLossless,
    Avif,
    Jxl,
    Png,
    Png16,
    Tiff16,
    Tiff32Float,
}

impl OutputFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Webp | Self::WebpLossless => "webp",
            Self::Avif => "avif",
            Self::Jxl => "jxl",
            Self::Png | Self::Png16 => "png",
            Self::Tiff16 | Self::Tiff32Float => "tiff",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::Webp),
            // UI selector token (like "png16"/"tiff32f" below), not a real
            // file extension — lossless WebP shares ".webp" on disk.
            "webp-lossless" | "webpl" => Some(Self::WebpLossless),
            "avif" => Some(Self::Avif),
            "jxl" => Some(Self::Jxl),
            "png" => Some(Self::Png),
            "png16" => Some(Self::Png16),
            "tif" | "tiff" => Some(Self::Tiff16),
            "tiff32f" | "tif32f" | "float-tiff" => Some(Self::Tiff32Float),
            _ => None,
        }
    }

    /// A mark composites into the display-referred tail; the scene-linear TIFF
    /// stops before it, so it cannot carry one.
    pub fn takes_watermark(self) -> bool {
        self != Self::Tiff32Float
    }

    /// Formats with a lossy quality scale (`1..=100`) that can trade quality
    /// for a target file size.
    pub fn supports_quality(self) -> bool {
        matches!(self, Self::Jpeg | Self::Webp | Self::Avif | Self::Jxl)
    }
}

/// Decimal kilobyte (SI, 1000 bytes): a file capped in SI KB stays under both
/// decimal web limits and binary-KB file browsers.
pub const BYTES_PER_KB: u64 = 1_000;

/// Convert an optional KB cap from UI/wire arguments into a byte limit; `0`
/// means uncapped.
pub fn max_file_size_bytes(kb: Option<u32>) -> Option<u64> {
    kb.filter(|&value| value > 0)
        .map(|value| u64::from(value) * BYTES_PER_KB)
}

#[derive(Debug, Clone, Default)]
pub struct ExportMetadata {
    /// Normalized EXIF fields already extracted by redlnx-core.
    pub exif: Option<redlnx_common::ExifMetadata>,
    /// Raw XMP sidecar packet bytes, when available.
    pub xmp: Option<Vec<u8>>,
}

/// A post-develop LUT applied at the display-referred seam of the render tail
/// (after the CAM ODT, before any output-profile remap), the seam the preview
/// uses for the extracted look and pinned look-pack.
///
/// The cube is baked in display-linear sRGB, so an engaged look decides the
/// tail's limit gamut: see [`display_domain::DisplayTailTarget::resolve`].
#[derive(Debug, Clone)]
pub struct PostLut {
    pub lut: std::sync::Arc<Lut3D>,
    /// Blend weight `[0, 1]`; `1.0` = full LUT (see `apply_3d_lut_weighted`).
    pub weight: f32,
}

impl PostLut {
    /// Whether this LUT moves a pixel. Mirrors the two early returns of
    /// `apply_3d_lut_weighted`, so planner, compatibility decision and operator
    /// agree on "engaged".
    pub fn is_engaged(&self) -> bool {
        let size = self.lut.size;
        self.weight.clamp(0.0, 1.0) > 0.0 && size >= 2 && self.lut.data.len() == size * size * size
    }
}

/// Whether any look in the stack would move a pixel — see [`PostLut::is_engaged`].
pub fn any_post_lut_engaged(post_luts: &[PostLut]) -> bool {
    post_luts.iter().any(PostLut::is_engaged)
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub format: OutputFormat,
    /// JPEG/WebP quality 1..=100. Ignored for lossless WebP and TIFF, and
    /// overridden by [`Self::max_file_size_bytes`] on lossy formats.
    pub quality: u8,
    /// Optional upper bound on the encoded file size in bytes (container, ICC,
    /// EXIF and XMP included). On lossy formats the encoder binary-searches
    /// quality `1..=100` for the highest setting that fits; ignored on lossless
    /// formats.
    pub max_file_size_bytes: Option<u64>,
    /// Optional max long side of the exported photo, after its crop. The
    /// pipeline downscales the linear buffer right after demosaic when this is
    /// set, to the size that leaves the crop this long, so every downstream
    /// pass runs on the smaller image.
    pub max_dimension: Option<u32>,
    pub resolution_dpi: PhysicalResolutionDpi,
    /// [EXPERIMENTAL] Run the in-pipeline AI raw denoiser at the
    /// camera-linear seam (cargo feature `ai-denoise`; no-op if the
    /// feature isn't compiled or the model can't be resolved).
    pub denoise: bool,
    /// Resolved lensfun correction for this export, resolved from EXIF in
    /// redlnx-engine (render has no DB access). `None` = no profile. The
    /// per-edit enable and scales come from the adjustments.
    pub lens_profile: Option<crate::operators::geometry::lens::ResolvedLensCorrection>,
    pub dcp_path: Option<std::path::PathBuf>,
    /// Optional metadata payload to embed in formats that support it.
    ///
    /// If omitted, `render_adjustments_to_file` builds it from the RAW EXIF
    /// normalizer and the adjacent `.xmp` sidecar when present.
    pub metadata: Option<ExportMetadata>,
    /// Output color space of the encoded file (default sRGB). Picks the encoded
    /// primaries + TRC + embedded ICC; the working space stays linear Rec.2020.
    pub output_profile: crate::color::OutputProfile,
    /// Post-develop LUTs (extracted look, pinned look-pack) applied in order at
    /// the render tail. Empty (the default) = no-op. Ignored by scene-linear
    /// exports (TIFF-32f), which stop before the display tail.
    pub post_luts: Vec<PostLut>,
    /// Semantic-mask raster source for this export (the raster store snapshot
    /// the preview resolved). `None`: Subject/Sky/Background masks skip.
    pub mask_rasters: Option<MaskRasterHandle>,
    /// Export-only overlay, composited by [`encode_watermarked`]. `prepare_render`
    /// ignores it, so targets differing only by their mark share one master.
    pub watermark: Option<crate::watermark::WatermarkSpec>,
    /// Where this photo's denoised plane is stored, so an export pays the AI
    /// denoiser once. `None` recomputes it, which costs time and no fidelity.
    pub denoise_plane: Option<crate::denoise_plane::DenoisePlaneStore>,
    /// Typed NR route shared with preview and the worker child.
    pub nr_plan: Option<std::sync::Arc<crate::nr_execution::NrExecutionPlan>>,
}

/// Shared, cloneable handle to a semantic-mask raster source
/// (`operators::masks_semantic::MaskRasterSource`), so `RenderOptions` stays
/// `Clone` + `Debug` while carrying a trait object.
#[derive(Clone)]
pub struct MaskRasterHandle(
    pub std::sync::Arc<dyn operators::masks_semantic::MaskRasterSource + Send + Sync>,
);

/// Called after the source decode, before the develop. The returned source is
/// kept alive through the render and belongs to the same un-oriented frame.
pub type ExportMaskResolver<'a> = dyn FnMut(
        &redlnx_core::RawLinearFrame,
        &RenderContext,
        &mut DevelopSettings,
        f32,
    ) -> Result<Option<MaskRasterHandle>>
    + 'a;

impl std::fmt::Debug for MaskRasterHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MaskRasterHandle(..)")
    }
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            format: OutputFormat::Jpeg,
            quality: 92,
            max_file_size_bytes: None,
            max_dimension: None,
            resolution_dpi: PhysicalResolutionDpi::default(),
            denoise: false,
            lens_profile: None,
            dcp_path: None,
            metadata: None,
            output_profile: crate::color::OutputProfile::Srgb,
            post_luts: Vec::new(),
            mask_rasters: None,
            watermark: None,
            denoise_plane: None,
            nr_plan: None,
        }
    }
}

/// The one seam where a mark reaches an export: none leaves the buffer
/// untouched, one is composited on a copy so the master survives. Refused for
/// scene-linear TIFF, which stops before the display tail.
pub fn encode_watermarked(
    image: &LinearImage,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<encoders::EncodeTimings> {
    let Some(spec) = options.watermark.as_ref() else {
        return encoders::encode(image, output_path, options);
    };
    if !options.format.takes_watermark() {
        return Err(RenderError::Encode(
            "a watermark cannot be composited into a scene-linear 32-bit TIFF".to_string(),
        ));
    }
    let mut branded = image.clone();
    watermark::apply(&mut branded, spec, options.output_profile);
    encoders::encode(&branded, output_path, options)
}

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("RAW decode failed: {0}")]
    RawDecode(String),
    #[error("XMP parse failed: {0}")]
    XmpParse(String),
    #[error("AI denoise unavailable: {0}")]
    AiDenoise(String),
    #[error("pipeline error: {0}")]
    Pipeline(String),
    #[error("encode failed: {0}")]
    Encode(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, RenderError>;

/// Neutral export baseline: the minimal raw-development hygiene a raw
/// processor applies by default. A raw with zero NR and zero capture
/// sharpening is undeveloped (noisy on weaker sensors, soft), so the no-XMP
/// path starts from a conservative cold-start prior:
///   - colour (chroma) NR amount 25: tames sensor chroma noise without
///     crushing detail;
///   - capture sharpening amount 40 / radius 1.0 / detail 25;
///   - luminance NR 0, so fine detail is not over-smoothed.
///
/// Cold-start values only: any provided adjustment set (XMP, the personal
/// style) overrides them. Not the AI raw denoise (feature `ai-denoise`).
///
/// The develop base is the RedLnx Standard baseline, not the flat Neutral:
/// `CameraProfile::CanonStandard` resolves through `camera_profile_to_ui` ->
/// `UiSelection::Standard` -> `CameraProfileBaseline::Standard` and round-trips
/// through XMP as "Camera Standard". An imported file's generic default profile
/// resolves to Standard Compatible, the same character on the measured tone
/// curve; the flat rendering is Neutral.
pub fn neutral_baseline_adjustments() -> DevelopSettings {
    // `user_defaults` carries the cold-start NR (colour-NR 25/50/50 +
    // early_pipeline), shared with the develop-open entry point (`fresh_develop_base`).
    // The sharpening values above are the `SharpeningSettings` defaults.
    DevelopSettings::user_defaults()
}

/// End-to-end convenience: decode RAW, parse XMP, render, encode to disk.
/// Returns the number of bytes written. Thin wrapper that resolves the
/// adjustments from the sidecar (or the neutral base when there is none)
/// and delegates the decode → render → encode core to
/// [`render_adjustments_to_file`].
pub fn render_to_file(
    raw_path: &Path,
    xmp_path: Option<&Path>,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<u64> {
    let adjustments = resolve_sidecar_adjustments(raw_path, xmp_path)?;
    render_adjustments_to_file(raw_path, &adjustments, output_path, options)
}

/// Turn "this RAW, that optional sidecar" into the adjustment set the export
/// renders with. Public so a measurement harness resolves adjustments exactly
/// as [`render_to_file`] does.
pub fn resolve_sidecar_adjustments(
    raw_path: &Path,
    xmp_path: Option<&Path>,
) -> Result<DevelopSettings> {
    let Some(path) = xmp_path else {
        // An export with no sidecar looks done but carries none of the user's
        // edits. get_xmp_path names the sidecar beside the raw, so a tool
        // writing XMP to its own output dir lands here. Logged as a
        // warning in client.log (stderr is swallowed on the Windows GUI build).
        tracing::warn!(
            target: "redlnx_render::render",
            raw = %raw_path.display(),
            "no XMP sidecar found — rendering with the default Standard base (no user develop adjustments applied)"
        );
        return Ok(undeveloped_adjustments(raw_path));
    };
    // A sidecar named by the caller must be there: `load_xmp` reads a missing
    // one as absent.
    std::fs::metadata(path).map_err(|e| RenderError::XmpParse(e.to_string()))?;
    match redlnx_xmp::load_xmp(path) {
        redlnx_xmp::XmpLoadState::Parsed(adjustments) => Ok(*adjustments),
        redlnx_xmp::XmpLoadState::Absent => Ok(undeveloped_adjustments(raw_path)),
        redlnx_xmp::XmpLoadState::Invalid(error) => Err(RenderError::XmpParse(error.to_string())),
    }
}

/// The develop of a photo nobody has developed.
fn undeveloped_adjustments(raw_path: &Path) -> DevelopSettings {
    let extension = raw_path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if nonraw::is_nonraw_render_extension(extension) {
        nonraw::fresh_rendered_adjustments()
    } else {
        neutral_baseline_adjustments()
    }
}

/// Render a RAW to an encoded image on disk with an already-resolved
/// adjustment set, so no sidecar is read. Decode → `render_with` → encode.
/// Returns bytes written.
pub fn render_adjustments_to_file(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
) -> Result<u64> {
    render_adjustments_to_file_inner(raw_path, adjustments, output_path, options, None)
}

pub fn render_adjustments_to_file_with_denoise(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
    denoise_strength: f32,
) -> Result<u64> {
    render_adjustments_to_file_inner(
        raw_path,
        adjustments,
        output_path,
        options,
        Some(denoise_strength),
    )
}

pub fn render_adjustments_to_file_with_mask_resolver(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    resolver: &mut ExportMaskResolver<'_>,
) -> Result<u64> {
    render_adjustments_to_file_inner_with_resolver(
        raw_path,
        adjustments,
        output_path,
        options,
        denoise_strength,
        Some(resolver),
    )
}

fn render_adjustments_to_file_inner(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
) -> Result<u64> {
    render_adjustments_to_file_inner_with_resolver(
        raw_path,
        adjustments,
        output_path,
        options,
        denoise_strength,
        None,
    )
}

fn render_adjustments_to_file_inner_with_resolver(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    output_path: &Path,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    resolver: Option<&mut ExportMaskResolver<'_>>,
) -> Result<u64> {
    use std::time::Instant;
    let t_total = Instant::now();

    let prepared =
        prepare_render_inner(raw_path, adjustments, options, denoise_strength, resolver)?;
    let decode_ms = prepared.decode_us / 1_000;
    let develop_ms = prepared.develop_us / 1_000;
    let image = prepared.image;
    let encode_options = prepared.options;
    // Stage 3: encode (JPEG/WebP/AVIF/PNG/TIFF).
    let t = Instant::now();
    let encode_timings = encode_watermarked(&image, output_path, &encode_options)?;
    let encode_ms = t.elapsed().as_millis() as u64;

    let bytes = std::fs::metadata(output_path)?.len();

    // One per-photo cost line in client.log (stderr is gone on the Windows GUI
    // build). `other_ms` = total minus the three stages, so the fields always
    // sum to total; it absorbs the EXIF extraction between stages 1 and 2.
    let total_ms = t_total.elapsed().as_millis() as u64;
    let other_ms = total_ms.saturating_sub(decode_ms + develop_ms + encode_ms);
    let encode_measured_us = encode_timings.measured_us();
    let encode_overhead_us = (encode_ms.saturating_mul(1_000)).saturating_sub(encode_measured_us);
    redlnx_common::trace_event!(
        "render_to_file_done",
        "raw={} decode_ms={} develop_ms={} encode_ms={} convert_quantize_us={} codec_write_us={} dispatch_overhead_us={} encode_overhead_us={} other_ms={} total_ms={} out_bytes={}",
        redlnx_common::trace::quoted(&(raw_path.display()).to_string()),
        decode_ms,
        develop_ms,
        encode_ms,
        encode_timings.convert_quantize_us,
        encode_timings.codec_write_us,
        encode_timings.dispatch_overhead_us,
        encode_overhead_us,
        other_ms,
        total_ms,
        bytes
    );

    Ok(bytes)
}

pub struct PreparedRender {
    pub image: LinearImage,
    pub options: RenderOptions,
    pub decode_us: u64,
    pub develop_us: u64,
}

pub fn prepare_render(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
) -> Result<PreparedRender> {
    prepare_render_inner(raw_path, adjustments, options, None, None)
}

pub fn prepare_render_with_denoise(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: f32,
) -> Result<PreparedRender> {
    prepare_render_inner(raw_path, adjustments, options, Some(denoise_strength), None)
}

pub fn prepare_render_with_mask_resolver(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    resolver: &mut ExportMaskResolver<'_>,
) -> Result<PreparedRender> {
    prepare_render_inner(
        raw_path,
        adjustments,
        options,
        denoise_strength,
        Some(resolver),
    )
}

/// The context every export builds (single file, multi-target, recipes).
/// Capture identity from the file's EXIF; the rest is the
/// caller's policy.
fn export_context(exif: &redlnx_common::ExifMetadata, options: &RenderOptions) -> RenderContext {
    RenderContext {
        max_dimension: options.max_dimension,
        denoise: options.denoise,
        lens_profile: options.lens_profile,
        denoise_plane: options.denoise_plane.clone(),
        nr_plan: options.nr_plan.clone(),
        ..RenderContext::from_exif(exif)
    }
}

/// The tag a render built from the file's EXIF applies to `frame`: the
/// file's, none once the decoder presented the frame in it, or the edit's
/// frame orientation (`operators::orientation::for_edit`).
pub(crate) fn frame_orientation(
    frame: &redlnx_core::RawLinearFrame,
    file: Option<u16>,
    adjustments: &DevelopSettings,
) -> Option<u16> {
    let presented = frame.orientation_baked().then_some(file).flatten();
    let applied = if frame.orientation_baked() {
        None
    } else {
        file
    };
    operators::orientation::for_edit(applied, presented, adjustments.transform.orientation)
}

/// A photo decoded for the export develop, so several develops of the same
/// photo (a bench rendering variants side by side) pay the decode once. It
/// serves only develops that would have decoded it identically:
/// [`DecodedExportSource::serves`].
pub struct DecodedExportSource {
    frame: redlnx_core::RawLinearFrame,
    exif: redlnx_common::ExifMetadata,
    dcp_path: Option<std::path::PathBuf>,
    bayer_model_source: bool,
    camera_rgb: Option<std::sync::Arc<export_chain::CameraRgbReuse>>,
    pub decode_us: u64,
}

impl DecodedExportSource {
    /// Keep the camera RGB the first develop demosaics and hand it to the
    /// next ones, which then start after the demosaic. Pixels are the same;
    /// the source holds one full-size frame on the device while it lives.
    pub fn reuse_demosaic(mut self) -> Self {
        self.camera_rgb = Some(std::sync::Arc::default());
        self
    }

    pub fn serves(
        &self,
        adjustments: &DevelopSettings,
        options: &RenderOptions,
        denoise_strength: Option<f32>,
    ) -> bool {
        self.dcp_path == options.dcp_path
            && self.bayer_model_source == bayer_model_source(adjustments, options, denoise_strength)
    }
}

fn requested_denoise_strength(
    adjustments: &DevelopSettings,
    denoise_strength: Option<f32>,
) -> Option<f32> {
    denoise_strength.or_else(|| {
        adjustments
            .ai_denoise
            .enabled
            .then(|| adjustments.ai_denoise.render_strength())
    })
}

fn effective_denoise_strength(options: &RenderOptions, denoise_strength: Option<f32>) -> f32 {
    match denoise_strength {
        Some(strength) => strength.clamp(0.0, 1.0),
        None if operators::ai_denoise::would_apply(options.denoise, None) => 1.0,
        None => 0.0,
    }
}

fn bayer_model_source(
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
) -> bool {
    let denoise_strength = requested_denoise_strength(adjustments, denoise_strength);
    adjustments.ai_denoise.model == redlnx_common::AiDenoiseModel::RawNind
        && operators::ai_denoise_bayer::source_requested(
            effective_denoise_strength(options, denoise_strength),
            options.nr_plan.as_deref(),
        )
}

/// The decode half of the export develop.
pub fn decode_export_source(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
) -> Result<DecodedExportSource> {
    let started = std::time::Instant::now();
    let bayer_model_source = bayer_model_source(adjustments, options, denoise_strength);
    let frame = nonraw::decode_photo_frame(
        raw_path,
        options.dcp_path.as_deref(),
        redlnx_core::RawDecodeOptions { bayer_model_source },
    )?;
    let decode_us = started.elapsed().as_micros() as u64;
    let exif = redlnx_core::RawProcessor::new().extract_exif_metadata(raw_path);
    Ok(DecodedExportSource {
        frame,
        exif,
        dcp_path: options.dcp_path.clone(),
        bayer_model_source,
        camera_rgb: None,
        decode_us,
    })
}

/// The develop half of the export, on a source decoded for it. Without a mask
/// resolver: semantic masks render only from `options.mask_rasters`.
pub fn render_decoded_export(
    source: &DecodedExportSource,
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
) -> Result<PreparedRender> {
    if !source.serves(adjustments, options, denoise_strength) {
        return Err(RenderError::Pipeline(
            "decoded source was decoded for another develop".into(),
        ));
    }
    develop_decoded(
        source,
        raw_path,
        adjustments,
        options,
        denoise_strength,
        None,
    )
}

fn prepare_render_inner(
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    resolver: Option<&mut ExportMaskResolver<'_>>,
) -> Result<PreparedRender> {
    let source = decode_export_source(raw_path, adjustments, options, denoise_strength)?;
    develop_decoded(
        &source,
        raw_path,
        adjustments,
        options,
        denoise_strength,
        resolver,
    )
}

fn develop_decoded(
    source: &DecodedExportSource,
    raw_path: &Path,
    adjustments: &DevelopSettings,
    options: &RenderOptions,
    denoise_strength: Option<f32>,
    mut resolver: Option<&mut ExportMaskResolver<'_>>,
) -> Result<PreparedRender> {
    use std::time::Instant;

    let denoise_strength = requested_denoise_strength(adjustments, denoise_strength);
    let effective_denoise_strength = effective_denoise_strength(options, denoise_strength);
    let frame = &source.frame;
    let decode_us = source.decode_us;
    let exif = source.exif.clone();
    if frame.is_rendered_source() && options.format == OutputFormat::Tiff32Float {
        return Err(RenderError::Pipeline(
            "scene-linear TIFF-32f export is RAW-only".into(),
        ));
    }
    let mut ctx = export_context(&exif, options);
    ctx.source_path = Some(raw_path.to_path_buf());
    ctx.nr_model = Some(adjustments.ai_denoise.model);
    ctx.exif_orientation = frame_orientation(frame, ctx.exif_orientation, adjustments);
    ctx.max_dimension = options.max_dimension.map(|max_dimension| {
        operators::geometry::transform::max_dimension_before_crop(
            frame.width as u32,
            frame.height as u32,
            &adjustments.transform,
            ctx.exif_orientation,
            max_dimension,
        )
    });
    let mut render_adjustments = std::borrow::Cow::Borrowed(adjustments);
    let resolved_rasters = resolver
        .as_mut()
        .map(|resolve| {
            resolve(
                frame,
                &ctx,
                render_adjustments.to_mut(),
                effective_denoise_strength,
            )
        })
        .transpose()?
        .flatten();
    let adjustments = render_adjustments.as_ref();
    let no_rasters = operators::masks_semantic::NoRasterSource;
    let rasters: &dyn operators::masks_semantic::MaskRasterSource =
        match resolved_rasters.as_ref().or(options.mask_rasters.as_ref()) {
            Some(handle) => handle.0.as_ref(),
            None => &no_rasters,
        };
    let started = Instant::now();
    // A denoised develop starts from another frame: it never reuses one.
    let reuse = source
        .camera_rgb
        .as_ref()
        .filter(|_| effective_denoise_strength == 0.0 && !source.bayer_model_source);
    let image = export_chain::with_camera_rgb_reuse(reuse, || -> Result<_> {
        Ok(if options.format == OutputFormat::Tiff32Float {
            match denoise_strength {
                Some(strength) => render_scene_linear_rasters_with_denoise(
                    frame,
                    adjustments,
                    &ctx,
                    rasters,
                    strength,
                )?,
                None => render_scene_linear_rasters(frame, adjustments, &ctx, rasters)?,
            }
        } else {
            match denoise_strength {
                Some(strength) => render_with_profile_luts_rasters_denoise(
                    frame,
                    adjustments,
                    &ctx,
                    options.output_profile,
                    &options.post_luts,
                    rasters,
                    strength,
                )?,
                None => render_with_profile_luts_rasters(
                    frame,
                    adjustments,
                    &ctx,
                    options.output_profile,
                    &options.post_luts,
                    rasters,
                )?,
            }
        })
    })?;
    let develop_us = started.elapsed().as_micros() as u64;
    let mut prepared_options = options.clone();
    if let Some(handle) = resolved_rasters {
        prepared_options.mask_rasters = Some(handle);
    }
    if prepared_options.metadata.is_none() {
        prepared_options.metadata = Some(encoders::metadata::build_export_metadata(
            raw_path, exif, None,
        ));
    }
    Ok(PreparedRender {
        image,
        options: prepared_options,
        decode_us,
        develop_us,
    })
}

#[cfg(test)]
#[path = "lib_export_context_tests.rs"]
mod export_context_tests;
