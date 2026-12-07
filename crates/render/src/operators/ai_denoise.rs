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
// In-pipeline AI raw denoise at the camera-linear demosaic seam.
//
// Serves the RawNIND "Linear-RGB" denoiser (trougnouf/rawnind_jddc,
// arXiv 2501.08924), a UtNet2 U-Net exported to ONNX.
//
// Locus: the camera-RGB-linear buffer of `demosaic_to_camera_linear`,
// before `apply_colour_matrix`. The model's domain is scene-linear Rec.2020
// primaries, D65 white, no transfer function, so the network is wrapped in
// a lossless linear round-trip:
//   camRGB --M_fwd--> linRec2020(D65) --ONNX UNet--> raw_out
//        --match_gain (global per-image scale)-->
//        --M_inv--> camRGB   (rest of the pipeline unchanged)
// M_fwd = XYZ_D65->linRec2020 · Bradford(D50->D65) · cam_to_xyz(3x3).
// `match_gain` is outside the ONNX graph, which is only the UNet: its raw
// output is ~1e8 magnitude and unusable without the scale.
//
// Strict opt-in: compiled only with the `ai-denoise` cargo feature, and even
// then a no-op unless the Develop strength/export switch or an injected
// diagnostic call requests it. The typed model path is mandatory; auto provider selection
// exhausts accelerated options and then runs the shared pinned-CPU policy.
// Tiled inference (UNet trained on <=2048 crops; full-frame would OOM):
// overlapping tiles, edge-replicate padded to a stride multiple, triangular
// feather-blended.
//
// The result is paid for once: at native resolution it is stored as the photo's
// denoise-plane collateral and read back on every later render whose identity
// matches (`crate::denoise_plane`). `strength` is a blend applied after the
// network, so it never enters that identity and moving the slider is free.

#[cfg(feature = "ai-denoise")]
use crate::denoise_plane;
use crate::denoise_plane::DenoisePlaneStore;
use crate::nr_execution::NrExecutionPlan;
use crate::pipeline::LinearImage;
use redlnx_core::RawLinearFrame;

#[cfg(feature = "ai-denoise")]
use super::ai_denoise_provider::RunError as DenoiseRunError;

/// Whether this row will touch the buffer, decided without one: the export's
/// resident CFA stage has to know before the demosaic whether the frame can
/// carry through to the colour matrix. Mirrors the off contract of both entry
/// points below, the same with and without the feature.
pub fn would_apply(enabled: bool, strength: Option<f32>) -> bool {
    match strength {
        Some(strength) => strength > 0.0,
        None => enabled,
    }
}

#[cfg(feature = "ai-denoise")]
const RAW_DENOISER_SHA256: &str =
    "266ff93a023e404522cb520b6d3454d5f9f6ef818e7715ee7468f040ce9fe606";

#[cfg(feature = "ai-denoise")]
#[derive(Debug)]
pub enum ExternalDenoiseError {
    Cancelled,
    BackendFailed(String),
}

#[cfg(feature = "ai-denoise")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticProvider {
    Cpu,
    Cuda,
}

#[cfg(feature = "ai-denoise")]
pub struct DiagnosticPreparedInput {
    pub forward_matrix: [[f32; 3]; 3],
    pub inverse_matrix: [[f32; 3]; 3],
    pub pixels: Vec<[f32; 3]>,
    pub nchw: Vec<f32>,
}

#[cfg(feature = "ai-denoise")]
pub struct DiagnosticOnnxRun {
    pub provider: String,
    pub ort_version: String,
    pub output_nchw: Vec<f32>,
}

#[cfg(feature = "ai-denoise")]
pub struct DiagnosticGain {
    pub sum_in: f64,
    pub sum_out: f64,
    pub scale: f32,
    pub post_gain_nchw: Vec<f32>,
}

#[cfg(feature = "ai-denoise")]
type Matrix3 = [[f32; 3]; 3];

#[cfg(feature = "ai-denoise")]
pub trait ExternalDenoiseBackend: Send + Sync {
    fn denoise(
        &self,
        image: &mut LinearImage,
        cam_to_xyz: [[f32; 4]; 3],
    ) -> Result<(), ExternalDenoiseError>;

    /// `(tile, overlap)` the backend will actually run with. It shapes the
    /// feather blend, so the plane collateral's identity has to carry the
    /// geometry that produced it, not the one this process would have chosen.
    fn tiling(&self) -> (usize, usize);
}

#[cfg(feature = "ai-denoise")]
fn external_backend()
-> &'static std::sync::Mutex<Option<std::sync::Arc<dyn ExternalDenoiseBackend>>> {
    static BACKEND: std::sync::OnceLock<
        std::sync::Mutex<Option<std::sync::Arc<dyn ExternalDenoiseBackend>>>,
    > = std::sync::OnceLock::new();
    BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

#[cfg(feature = "ai-denoise")]
pub struct ExternalDenoiseGuard;

#[cfg(feature = "ai-denoise")]
impl Drop for ExternalDenoiseGuard {
    fn drop(&mut self) {
        let mut backend = external_backend()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *backend = None;
    }
}

#[cfg(feature = "ai-denoise")]
pub fn install_external_backend(
    new_backend: std::sync::Arc<dyn ExternalDenoiseBackend>,
) -> Result<ExternalDenoiseGuard, String> {
    let mut backend = external_backend()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if backend.is_some() {
        return Err("an external AI denoise backend is already active".to_string());
    }
    *backend = Some(new_backend);
    Ok(ExternalDenoiseGuard)
}

#[derive(Clone, Debug)]
pub struct ApplyTelemetry {
    pub provider: String,
    pub session_reused: bool,
    pub plane_reused: bool,
    pub tier_reused: bool,
    /// A freshly inferred native plane awaiting deferred persistence. The
    /// frame is already authoritative from these exact pixels; encode/write
    /// happens above the operator, after delivery.
    pub pending_collateral: Option<std::sync::Arc<crate::denoise_plane::PendingDenoiseCollateral>>,
}

impl ApplyTelemetry {
    fn not_run() -> Self {
        Self {
            provider: "not-run".to_string(),
            session_reused: false,
            plane_reused: false,
            tier_reused: false,
            pending_collateral: None,
        }
    }
}

#[cfg(not(feature = "ai-denoise"))]
pub fn apply_if_enabled(
    _image: &mut LinearImage,
    _frame: &RawLinearFrame,
    enabled: bool,
    _plane: Option<&DenoisePlaneStore>,
    _plan: Option<&NrExecutionPlan>,
    _should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<()> {
    if enabled {
        return Err(crate::RenderError::AiDenoise(
            "AI denoise requested but this build has no ai-denoise feature".to_string(),
        ));
    }
    Ok(())
}

#[cfg(not(feature = "ai-denoise"))]
pub fn apply_with_strength(
    _image: &mut LinearImage,
    _frame: &RawLinearFrame,
    strength: f32,
    _plane: Option<&DenoisePlaneStore>,
    _plan: Option<&NrExecutionPlan>,
    _should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<ApplyTelemetry> {
    if strength > 0.0 {
        return Err(crate::RenderError::AiDenoise(
            "AI denoise requested but this build has no ai-denoise feature".to_string(),
        ));
    }
    Ok(ApplyTelemetry::not_run())
}

#[cfg(feature = "ai-denoise")]
pub fn apply_if_enabled(
    image: &mut LinearImage,
    frame: &RawLinearFrame,
    enabled: bool,
    plane: Option<&DenoisePlaneStore>,
    plan: Option<&NrExecutionPlan>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<()> {
    apply_with_strength(
        image,
        frame,
        if enabled { 1.0 } else { 0.0 },
        plane,
        plan,
        should_abort,
    )
    .map(|_| ())
}

#[cfg(feature = "ai-denoise")]
pub fn apply_with_strength(
    image: &mut LinearImage,
    frame: &RawLinearFrame,
    strength: f32,
    plane: Option<&DenoisePlaneStore>,
    plan: Option<&NrExecutionPlan>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> crate::Result<ApplyTelemetry> {
    let strength = strength.clamp(0.0, 1.0);
    // Off contract: return before env/model/backend access and before
    // cloning pixels, so the pipeline is bit-identical without the row.
    if strength == 0.0 {
        return Ok(ApplyTelemetry::not_run());
    }
    let plan = plan.ok_or_else(|| {
        crate::RenderError::AiDenoise(
            "AI denoise requested without an NR execution plan".to_string(),
        )
    })?;
    let model_path = plan.models.linear.as_deref().ok_or_else(|| {
        crate::RenderError::AiDenoise(
            "AI denoise requested but the RawNIND model is not installed".to_string(),
        )
    })?;
    let backend = external_backend()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let tiling = match backend.as_deref() {
        Some(backend) => {
            let (tile, overlap) = backend.tiling();
            DenoiseTiling::new(tile, overlap)
        }
        None => DenoiseTiling::new(plan.tile, plan.overlap),
    };
    let model_sha256 = verified_model_sha256(&model_path.to_string_lossy())
        .map_err(crate::RenderError::AiDenoise)?;
    let memory_key = denoise_plane::plane_key(
        &model_sha256,
        &frame.cam_to_xyz(),
        tiling.tile,
        tiling.overlap,
        image,
    );
    let max_dim = image.width.max(image.height);
    if let Some(store) = plane
        && let Some(cached) = store.memory_get(&memory_key, max_dim)
    {
        let native = image.width as usize == frame.width && image.height as usize == frame.height;
        let pending_collateral = (native
            && !denoise_plane::persisted_key_matches(store.path(), &memory_key))
        .then(|| {
            std::sync::Arc::new(
                denoise_plane::pending_collateral(Some(store), memory_key.clone(), cached.clone())
                    .expect("memory hit has a store"),
            )
        });
        reuse_plane(image, &cached, strength)?;
        store.report(denoise_plane::DenoisePlaneOutcome {
            key: memory_key.clone(),
            width: image.width,
            height: image.height,
            bytes: std::mem::size_of_val(image.pixels.as_slice()) as u64,
            codec: store.codec(),
            encode_micros: 0,
            decode_micros: 0,
            reused: true,
        });
        return Ok(ApplyTelemetry {
            provider: "not-run".to_string(),
            session_reused: false,
            plane_reused: true,
            tier_reused: true,
            pending_collateral,
        });
    }

    // The collateral holds the native plane. A reduced-resolution render
    // denoises a different buffer, so it neither reads nor overwrites it.
    let native = image.width as usize == frame.width && image.height as usize == frame.height;
    let identity = plane
        .filter(|_| native)
        .map(|store| (store, model_sha256.clone(), memory_key.clone()));

    if let Some((store, _, key)) = identity.as_ref()
        && let Some((stored, decode_micros)) = read_stored_plane(store, key, image)
        && stored.width == image.width
        && stored.height == image.height
    {
        reuse_plane(image, &stored, strength)?;
        store.memory_put(key.clone(), max_dim, stored);
        store.report(denoise_plane::DenoisePlaneOutcome {
            key: key.clone(),
            width: image.width,
            height: image.height,
            bytes: std::fs::metadata(store.path()).map_or(0, |metadata| metadata.len()),
            codec: store.codec(),
            encode_micros: 0,
            decode_micros,
            reused: true,
        });
        return Ok(ApplyTelemetry {
            provider: "not-run".to_string(),
            session_reused: false,
            plane_reused: true,
            tier_reused: false,
            pending_collateral: None,
        });
    }

    if should_abort() {
        return Ok(ApplyTelemetry::not_run());
    }
    let source = (strength < 1.0).then(|| image.clone());
    let inference = match backend {
        Some(backend) => {
            backend
                .denoise(image, frame.cam_to_xyz())
                .map_err(resolve_external_failure)?;
            ApplyTelemetry {
                provider: "external-worker".to_string(),
                session_reused: false,
                plane_reused: false,
                tier_reused: false,
                pending_collateral: None,
            }
        }
        None => {
            let run_result = run(
                image,
                frame.cam_to_xyz(),
                model_path,
                &model_sha256,
                tiling,
                plan,
                should_abort,
            );
            if let Err(error) = run_result {
                if should_abort() && error == CANCELLED {
                    return Ok(ApplyTelemetry::not_run());
                }
                return Err(crate::RenderError::AiDenoise(error));
            }
            run_result.expect("error handled above")
        }
    };
    if should_abort() {
        return Ok(ApplyTelemetry::not_run());
    }
    // The frame renders from the freshly inferred plane in memory; the JXL
    // collateral is encoded above the operator, after the frame is delivered.
    let mut pending_collateral = None;
    if let Some(store) = plane {
        // Cache and deferred persistence retain the same immutable allocation.
        let shared = std::sync::Arc::new(image.clone());
        if let Some((store, _, key)) = identity.as_ref() {
            pending_collateral = Some(std::sync::Arc::new(
                denoise_plane::pending_collateral(Some(store), key.clone(), shared.clone())
                    .expect("identity implies a store"),
            ));
        }
        store.memory_put_shared(memory_key, max_dim, shared);
    }

    if strength < 1.0
        && let Some(original) = source
    {
        blend_strength(&original, image, strength)?;
    }
    Ok(ApplyTelemetry {
        pending_collateral,
        ..inference
    })
}

#[cfg(feature = "ai-denoise")]
fn reuse_plane(image: &mut LinearImage, plane: &LinearImage, strength: f32) -> crate::Result<()> {
    if image.width != plane.width
        || image.height != plane.height
        || image.pixels.len() != plane.pixels.len()
    {
        return Err(crate::RenderError::Pipeline(
            "AI denoise reuse geometry mismatch".into(),
        ));
    }
    if strength == 1.0 {
        image.pixels.copy_from_slice(&plane.pixels);
    } else {
        for (source, denoised) in image.pixels.iter_mut().zip(&plane.pixels) {
            for channel in 0..3 {
                source[channel] += (denoised[channel] - source[channel]) * strength;
            }
        }
    }
    Ok(())
}

/// A plane that cannot be read is a plane to regenerate: the bytes are derived,
/// so there is nothing to recover and nothing to fail the render for.
#[cfg(feature = "ai-denoise")]
fn read_stored_plane(
    store: &DenoisePlaneStore,
    key: &str,
    guide: &LinearImage,
) -> Option<(LinearImage, u64)> {
    let started = std::time::Instant::now();
    match denoise_plane::read_plane(store.path(), key, Some(guide)) {
        Ok(plane) => plane.map(|plane| (plane, started.elapsed().as_micros() as u64)),
        Err(error) => {
            tracing::warn!(
                target: "redlnx_render::ai_denoise",
                path = %store.path().display(),
                %error,
                "unreadable denoise plane collateral; regenerating"
            );
            None
        }
    }
}

#[cfg(any(test, feature = "ai-denoise"))]
fn blend_strength(
    original: &LinearImage,
    processed: &mut LinearImage,
    strength: f32,
) -> crate::Result<()> {
    if original.width != processed.width
        || original.height != processed.height
        || original.pixels.len() != processed.pixels.len()
    {
        return Err(crate::RenderError::Pipeline(
            "AI denoise blend geometry mismatch".to_string(),
        ));
    }
    let strength = strength.clamp(0.0, 1.0);
    for (denoised, source) in processed.pixels.iter_mut().zip(&original.pixels) {
        for channel in 0..3 {
            denoised[channel] = source[channel] + (denoised[channel] - source[channel]) * strength;
        }
    }
    Ok(())
}

#[cfg(feature = "ai-denoise")]
fn resolve_external_failure(error: ExternalDenoiseError) -> crate::RenderError {
    match error {
        ExternalDenoiseError::Cancelled => {
            crate::RenderError::AiDenoise("worker cancelled".to_string())
        }
        ExternalDenoiseError::BackendFailed(error) => {
            crate::RenderError::AiDenoise(format!("denoise backend failed: {error}"))
        }
    }
}

#[cfg(feature = "ai-denoise")]
#[derive(Clone, Copy)]
struct DenoiseTiling {
    tile: usize,
    overlap: usize,
}

#[cfg(feature = "ai-denoise")]
impl DenoiseTiling {
    fn new(tile: usize, overlap: usize) -> Self {
        let tile = tile.max(64);
        Self {
            tile,
            overlap: overlap.min(tile / 2),
        }
    }
}

#[cfg(feature = "ai-denoise")]
const CANCELLED: &str = "ai-denoise-cancelled";

#[cfg(feature = "ai-denoise")]
pub fn prepare_diagnostic_input(
    image: &LinearImage,
    cam_to_xyz: [[f32; 4]; 3],
) -> Result<DiagnosticPreparedInput, String> {
    let (forward_matrix, inverse_matrix) = model_matrices(cam_to_xyz)?;
    let pixels = camera_to_model_pixels(&image.pixels, &forward_matrix);
    let width = image.width as usize;
    let height = image.height as usize;
    let mut nchw = vec![0.0; pixels.len() * 3];
    pack_model_tile_nchw(
        &pixels, width, height, 0, 0, width, height, height, width, &mut nchw,
    )?;
    Ok(DiagnosticPreparedInput {
        forward_matrix,
        inverse_matrix,
        pixels,
        nchw,
    })
}

#[cfg(feature = "ai-denoise")]
pub fn run_diagnostic_onnx(
    model_path: &std::path::Path,
    input_nchw: &[f32],
    width: usize,
    height: usize,
    provider: DiagnosticProvider,
) -> Result<DiagnosticOnnxRun, String> {
    use ort::value::TensorRef;

    let model_path_text = model_path.to_string_lossy();
    verified_model_sha256(&model_path_text)?;
    if input_nchw.len() != 3 * width * height {
        return Err(format!(
            "diagnostic input length {} does not match [1,3,{height},{width}]",
            input_nchw.len()
        ));
    }
    let (mut session, provider) = match provider {
        DiagnosticProvider::Cpu => {
            redlnx_ml::load_cpu_session_pinned(model_path, "nr_linear_preprocess_oracle", 1)
                .map_err(|error| error.to_string())?
        }
        DiagnosticProvider::Cuda => (
            redlnx_ml::load_accelerated_session(model_path, "nr_linear_preprocess_oracle", "CUDA")
                .map_err(|error| error.to_string())?,
            "CUDA".to_string(),
        ),
    };
    let tensor = TensorRef::from_array_view(([1usize, 3, height, width], input_nchw))
        .map_err(|error| format!("diagnostic input tensor: {error}"))?;
    let outputs = session
        .run(ort::inputs![tensor])
        .map_err(|error| format!("diagnostic inference: {error}"))?;
    let (shape, values) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|error| format!("diagnostic output tensor: {error}"))?;
    if values.len() != input_nchw.len() {
        return Err(format!(
            "diagnostic output shape {shape:?} has {} values, expected {}",
            values.len(),
            input_nchw.len()
        ));
    }
    Ok(DiagnosticOnnxRun {
        provider,
        ort_version: ort::info().to_string(),
        output_nchw: values.to_vec(),
    })
}

#[cfg(feature = "ai-denoise")]
pub fn diagnostic_match_gain(
    input_pixels: &[[f32; 3]],
    raw_output_nchw: &[f32],
) -> Result<DiagnosticGain, String> {
    let output_pixels = nchw_to_pixels(raw_output_nchw)?;
    let (sum_in, sum_out, scale) = match_gain_rgb(input_pixels, &output_pixels)?;
    Ok(DiagnosticGain {
        sum_in,
        sum_out,
        scale,
        post_gain_nchw: raw_output_nchw.iter().map(|value| value * scale).collect(),
    })
}

#[cfg(feature = "ai-denoise")]
pub fn run_with_provider_policy(
    image: &mut LinearImage,
    cam_to_xyz: [[f32; 4]; 3],
    model_path: &std::path::Path,
    tile: usize,
    overlap: usize,
    plan: &NrExecutionPlan,
) -> Result<(), String> {
    let model_sha256 = verified_model_sha256(&model_path.to_string_lossy())?;
    run(
        image,
        cam_to_xyz,
        model_path,
        &model_sha256,
        DenoiseTiling::new(tile, overlap),
        plan,
        &|| false,
    )
    .map(|_| ())
}

/// Hash the installed model and refuse anything but the pinned RawNIND build.
/// Its digest is also the model half of the plane collateral's identity.
#[cfg(feature = "ai-denoise")]
fn verified_model_sha256(model_path: &str) -> Result<String, String> {
    let model_sha256 = redlnx_ml::runtime::file_sha256(std::path::Path::new(model_path), None)
        .map_err(|error| format!("hash denoise model {model_path}: {error}"))?;
    if model_sha256 != RAW_DENOISER_SHA256 {
        return Err(format!(
            "RawNIND model SHA-256 mismatch: expected {RAW_DENOISER_SHA256}, got {model_sha256}"
        ));
    }
    Ok(model_sha256)
}

// One process-lifetime slot: provider policy owns the keyed session and drops
// it before a model/device/shape replacement, so only one large arena survives.
#[cfg(feature = "ai-denoise")]
fn denoise_session_cache()
-> &'static std::sync::Mutex<super::ai_denoise_provider::ProviderSessionCache> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<super::ai_denoise_provider::ProviderSessionCache>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Default::default()))
}

#[cfg(feature = "ai-denoise")]
fn model_matrices(cam_to_xyz: [[f32; 4]; 3]) -> Result<(Matrix3, Matrix3), String> {
    use crate::color::{BRADFORD_D50_TO_D65, XYZ_D65_TO_LIN_REC2020, mat3_mul_mat3};

    let camera = [
        [cam_to_xyz[0][0], cam_to_xyz[0][1], cam_to_xyz[0][2]],
        [cam_to_xyz[1][0], cam_to_xyz[1][1], cam_to_xyz[1][2]],
        [cam_to_xyz[2][0], cam_to_xyz[2][1], cam_to_xyz[2][2]],
    ];
    let camera_d65 = mat3_mul_mat3(&BRADFORD_D50_TO_D65, &camera);
    let forward = mat3_mul_mat3(&XYZ_D65_TO_LIN_REC2020, &camera_d65);
    let inverse =
        inv3(&forward).ok_or_else(|| "AI denoise forward matrix is singular".to_string())?;
    Ok((forward, inverse))
}

/// `pixels · scale` without its 2-pixel row and column alternation: the
/// component at the vertical (horizontal) Nyquist frequency that is smooth
/// over a 9×9 window. Alternated, the taps [½, 1, 1, 1, 1, 1, 1, 1, ½] sum
/// to zero, so nothing but the alternation is taken out; the borders are
/// mirrored, which keeps the alternation's phase. Separable: the row grid is
/// the alternated taps down the columns over the plain ones along the rows,
/// the column grid the other way round. Each clean pixel goes through
/// `finish` into `out`.
#[cfg(feature = "ai-denoise")]
fn remove_grid(
    pixels: &[[f32; 3]],
    scale: f32,
    w: usize,
    h: usize,
    out: &mut [[f32; 3]],
    finish: impl Fn(usize, usize, [f32; 3]) -> [f32; 3] + Sync,
) {
    use rayon::prelude::*;
    const RADIUS: usize = 4;
    const TAPS: usize = 2 * RADIUS + 1;
    if w <= RADIUS || h <= RADIUS {
        for (i, (o, p)) in out.iter_mut().zip(pixels).enumerate() {
            *o = finish(i % w, i / w, p.map(|v| v * scale));
        }
        return;
    }
    let plain_taps: [f32; TAPS] =
        std::array::from_fn(|j| if j == 0 || j == TAPS - 1 { 0.5 } else { 1.0 } / 8.0);
    let alternated_taps: [f32; TAPS] =
        std::array::from_fn(|j| plain_taps[j] * if j % 2 == 0 { 1.0 } else { -1.0 });
    let mirror = |k: isize, len: usize| {
        let last = len as isize - 1;
        (if k < 0 {
            -k
        } else if k > last {
            2 * last - k
        } else {
            k
        }) as usize
    };
    let flat = pixels.as_flattened();
    let stride = 3 * w;

    // Along the rows: both tap sets over the mirrored row.
    let mut plain = vec![0.0f32; stride * h];
    let mut alternated = vec![0.0f32; stride * h];
    plain
        .par_chunks_mut(stride)
        .zip(alternated.par_chunks_mut(stride))
        .enumerate()
        .for_each(|(y, (plain_row, alternated_row))| {
            let mut padded = Vec::with_capacity(stride + 6 * RADIUS);
            for x in -(RADIUS as isize)..(w + RADIUS) as isize {
                let k = mirror(x, w);
                padded.extend_from_slice(&flat[y * stride + 3 * k..y * stride + 3 * k + 3]);
            }
            for j in 0..TAPS {
                let (tp, ta) = (plain_taps[j] * scale, alternated_taps[j] * scale);
                let source = &padded[3 * j..3 * j + stride];
                for ((p, a), v) in plain_row
                    .iter_mut()
                    .zip(alternated_row.iter_mut())
                    .zip(source)
                {
                    *p += tp * v;
                    *a += ta * v;
                }
            }
        });
    // Down the columns, and out through `finish`.
    out.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let mut clean = vec![0.0f32; stride];
        for (o, v) in clean.iter_mut().zip(&flat[y * stride..(y + 1) * stride]) {
            *o = v * scale;
        }
        for j in 0..TAPS {
            let k = mirror(y as isize + j as isize - RADIUS as isize, h);
            let (ta, tp) = (alternated_taps[j], plain_taps[j]);
            let rows = &plain[k * stride..(k + 1) * stride];
            let cols = &alternated[k * stride..(k + 1) * stride];
            for ((o, r), c) in clean.iter_mut().zip(rows).zip(cols) {
                *o -= ta * r + tp * c;
            }
        }
        for (x, (o, c)) in out_row.iter_mut().zip(clean.as_chunks::<3>().0).enumerate() {
            *o = finish(x, y, [c[0], c[1], c[2]]);
        }
    });
}

/// Mean over a (2r+1)² window clipped to the image, per channel.
#[cfg(feature = "ai-denoise")]
fn box_blur(pixels: &[[f32; 3]], w: usize, h: usize, r: usize) -> Vec<[f32; 3]> {
    use rayon::prelude::*;

    let mut rows = vec![[0.0f32; 3]; pixels.len()];
    rows.par_chunks_mut(w)
        .zip(pixels.par_chunks(w))
        .for_each(|(out, row)| {
            let mut prefix = vec![[0.0f64; 3]; w + 1];
            for x in 0..w {
                prefix[x + 1] = [0, 1, 2].map(|c| prefix[x][c] + f64::from(row[x][c]));
            }
            for (x, value) in out.iter_mut().enumerate() {
                let (lo, hi) = (x.saturating_sub(r), (x + r + 1).min(w));
                let count = (hi - lo) as f64;
                *value = [0, 1, 2].map(|c| ((prefix[hi][c] - prefix[lo][c]) / count) as f32);
            }
        });
    let mut out = vec![[0.0f32; 3]; pixels.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, out_row)| {
        let (lo, hi) = (y.saturating_sub(r), (y + r + 1).min(h));
        for row in rows[lo * w..hi * w].chunks(w) {
            for (value, pixel) in out_row.iter_mut().zip(row) {
                for c in 0..3 {
                    value[c] += pixel[c];
                }
            }
        }
        let inv = 1.0 / (hi - lo) as f32;
        out_row
            .iter_mut()
            .for_each(|value| *value = value.map(|v| v * inv));
    });
    out
}

/// Side of the cells the local colour is measured on, and the cell radius of
/// the window: 8 px cells over 5×5 cells, a 40 px window.
#[cfg(feature = "ai-denoise")]
const COLOUR_CELL: usize = 8;
#[cfg(feature = "ai-denoise")]
const COLOUR_CELL_RADIUS: usize = 2;

/// Local mean of `input - output · scale` on a cell grid, widened over the window;
/// [`ColourField::at`] reads it bilinearly between cell centres.
#[cfg(feature = "ai-denoise")]
struct ColourField {
    cells: Vec<[f32; 3]>,
    width: usize,
    height: usize,
}

#[cfg(feature = "ai-denoise")]
impl ColourField {
    fn measure(input: &[[f32; 3]], output: &[[f32; 3]], scale: f32, w: usize, h: usize) -> Self {
        use rayon::prelude::*;

        let (gw, gh) = (w.div_ceil(COLOUR_CELL), h.div_ceil(COLOUR_CELL));
        let mut cells = vec![[0.0f32; 3]; gw * gh];
        cells
            .par_chunks_mut(gw)
            .enumerate()
            .for_each(|(gy, cell_row)| {
                let (y0, y1) = (gy * COLOUR_CELL, ((gy + 1) * COLOUR_CELL).min(h));
                let mut sums = vec![[0.0f64; 3]; gw];
                for y in y0..y1 {
                    for x in 0..w {
                        let i = y * w + x;
                        let sum = &mut sums[x / COLOUR_CELL];
                        for c in 0..3 {
                            sum[c] += f64::from(input[i][c] - output[i][c] * scale);
                        }
                    }
                }
                for (gx, (cell, sum)) in cell_row.iter_mut().zip(&sums).enumerate() {
                    let x1 = ((gx + 1) * COLOUR_CELL).min(w);
                    let count = ((x1 - gx * COLOUR_CELL) * (y1 - y0)) as f64;
                    *cell = sum.map(|total| (total / count) as f32);
                }
            });
        Self {
            cells: box_blur(&cells, gw, gh, COLOUR_CELL_RADIUS),
            width: gw,
            height: gh,
        }
    }

    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let half = COLOUR_CELL as f32 / 2.0;
        let axis = |k: usize, len: usize| {
            let f = ((k as f32 + 0.5 - half) / COLOUR_CELL as f32).clamp(0.0, (len - 1) as f32);
            (f as usize, ((f as usize) + 1).min(len - 1), f.fract())
        };
        let (x0, x1, tx) = axis(x, self.width);
        let (y0, y1, ty) = axis(y, self.height);
        let cell = |cx: usize, cy: usize| self.cells[cy * self.width + cx];
        let (a, b, c, d) = (cell(x0, y0), cell(x1, y0), cell(x0, y1), cell(x1, y1));
        [0, 1, 2].map(|k| {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bottom = c[k] + (d[k] - c[k]) * tx;
            top + (bottom - top) * ty
        })
    }
}

#[cfg(feature = "ai-denoise")]
fn camera_to_model_pixels(pixels: &[[f32; 3]], forward: &[[f32; 3]; 3]) -> Vec<[f32; 3]> {
    use crate::color::mat3_mul_vec3;
    use rayon::prelude::*;

    pixels
        .par_iter()
        .map(|pixel| mat3_mul_vec3(forward, *pixel))
        .collect()
}

#[cfg(feature = "ai-denoise")]
fn match_gain_rgb(input: &[[f32; 3]], output: &[[f32; 3]]) -> Result<(f64, f64, f32), String> {
    if input.len() != output.len() {
        return Err(format!(
            "match_gain length mismatch: {} != {}",
            input.len(),
            output.len()
        ));
    }
    let mut sum_in = 0.0f64;
    let mut sum_out = 0.0f64;
    for (source, denoised) in input.iter().zip(output) {
        sum_in += source[0] as f64 + source[1] as f64 + source[2] as f64;
        sum_out += denoised[0] as f64 + denoised[1] as f64 + denoised[2] as f64;
    }
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(sum_out.abs() > 0.0) || !sum_out.is_finite() || !sum_in.is_finite() {
        return Err(format!(
            "match_gain degenerate (sum_in={sum_in}, sum_out={sum_out})"
        ));
    }
    Ok((sum_in, sum_out, (sum_in / sum_out) as f32))
}

#[cfg(feature = "ai-denoise")]
fn nchw_to_pixels(values: &[f32]) -> Result<Vec<[f32; 3]>, String> {
    if !values.len().is_multiple_of(3) {
        return Err(format!(
            "NCHW tensor length {} is not divisible by three channels",
            values.len()
        ));
    }
    let plane = values.len() / 3;
    Ok((0..plane)
        .map(|index| {
            [
                values[index],
                values[plane + index],
                values[2 * plane + index],
            ]
        })
        .collect())
}

#[cfg(feature = "ai-denoise")]
#[allow(clippy::too_many_arguments)]
pub fn pack_model_tile_nchw(
    pixels: &[[f32; 3]],
    image_width: usize,
    image_height: usize,
    x: usize,
    y: usize,
    tile_width: usize,
    tile_height: usize,
    padded_height: usize,
    padded_width: usize,
    output: &mut [f32],
) -> Result<(), String> {
    if image_width.saturating_mul(image_height) != pixels.len()
        || tile_width == 0
        || tile_height == 0
        || x + tile_width > image_width
        || y + tile_height > image_height
        || padded_width < tile_width
        || padded_height < tile_height
        || output.len() != 3 * padded_width * padded_height
    {
        return Err("invalid AI denoise diagnostic tile geometry".to_string());
    }
    let plane = padded_width * padded_height;
    for row in 0..padded_height {
        let source_y = y + row.min(tile_height - 1);
        for column in 0..padded_width {
            let source_x = x + column.min(tile_width - 1);
            let pixel = pixels[source_y * image_width + source_x];
            let index = row * padded_width + column;
            output[index] = pixel[0];
            output[plane + index] = pixel[1];
            output[2 * plane + index] = pixel[2];
        }
    }
    Ok(())
}

#[cfg(feature = "ai-denoise")]
fn run(
    image: &mut LinearImage,
    cam_to_xyz: [[f32; 4]; 3],
    model_path: &std::path::Path,
    model_sha256: &str,
    tiling: DenoiseTiling,
    plan: &NrExecutionPlan,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<ApplyTelemetry, String> {
    use crate::color::{BRADFORD_D50_TO_D65, mat3_mul_mat3, mat3_mul_vec3};
    use rayon::prelude::*;
    use std::time::Instant;

    tracing::info!(
        target: "redlnx_render::ai_denoise",
        model = %model_path.display(),
        sha256 = %model_sha256,
        "AI denoise model verified"
    );

    let t_total = Instant::now();
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }
    let n = w * h;

    use crate::color::XYZ_D65_TO_LIN_REC2020;

    // cam_to_xyz is [[f32;4];3], D50-referenced; take the 3x3.
    let c2x = cam_to_xyz;
    let cam3 = [
        [c2x[0][0], c2x[0][1], c2x[0][2]],
        [c2x[1][0], c2x[1][1], c2x[1][2]],
        [c2x[2][0], c2x[2][1], c2x[2][2]],
    ];
    // M_fwd = XYZ_D65->linRec2020 · Bradford(D50->D65) · cam_to_xyz.
    let m_d65 = mat3_mul_mat3(&BRADFORD_D50_TO_D65, &cam3);
    let m_fwd = mat3_mul_mat3(&XYZ_D65_TO_LIN_REC2020, &m_d65);
    let m_inv = inv3(&m_fwd).ok_or("M_fwd not invertible")?;

    // ONNX session through `redlnx_ml::runtime`: it inits ORT from the
    // managed onnxruntime dylib, so the sibling provider libraries are
    // found, and owns the CUDA→CPU / Vulkan→CPU fallback chain. An EP
    // registered without those libraries silently runs on CPU.
    // Device and runtime come from the immutable NR execution plan.
    let dev = plan.device_policy.wire_name();

    // Tiling (defaults conservative vs the ≤2048 training crop). `pad` = UNet
    // total stride, so pooling levels divide evenly. Computed before the
    // cache lock so the tuned input shape (pth×ptw) is part of the cache
    // key: a geometry change rebuilds the session.
    let tile = tiling.tile;
    let overlap = tiling.overlap;
    let pad = 64usize;
    // One padded tile shape for every tile, edge tiles edge-replicated up to
    // it: ORT/cuDNN tunes a convolution algorithm per distinct input shape,
    // so one shape tunes once per same-sensor batch. Only the valid th×tw
    // sub-region is read back.
    let pth = tile.min(h).div_ceil(pad) * pad;
    let ptw = tile.min(w).div_ceil(pad) * pad;

    // Cache key = (verified model content, requested device, tuned input
    // shape). `\0` cannot occur in a filesystem path on Windows or Unix, so it
    // is an unambiguous separator. A model/device/tile change rebuilds; anything
    // else reuses. The guard spans the session's use only: the per-pixel passes
    // after it run beside the next photo's tile loop.
    let cache_key = format!(
        "{}\0{model_sha256}\0{dev}\0{pth}x{ptw}",
        model_path.display()
    );
    // Recover a poisoned mutex so the next operation can fail loudly with its
    // real provider/inference error rather than permanently wedging the slot.
    let mut cache_guard = denoise_session_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if should_abort() {
        return Err(CANCELLED.to_string());
    }
    // camRGB -> linRec2020(D65): a per-pixel map, order-independent.
    let lin: Vec<[f32; 3]> = image
        .pixels
        .par_iter()
        .map(|p| mat3_mul_vec3(&m_fwd, *p))
        .collect();

    super::ai_denoise_provider::ensure_runtime_initialized(plan)?;
    let attempt = super::ai_denoise_provider::run_with_policy(
        &mut cache_guard,
        &cache_key,
        plan,
        model_path,
        model_sha256,
        "ai_denoise",
        super::ai_denoise_provider::CapabilityShape {
            height: pth,
            width: ptw,
        },
        |session, timeout| {
            denoise_tiles(
                session,
                &lin,
                w,
                h,
                tile,
                overlap,
                pth,
                ptw,
                timeout,
                should_abort,
            )
        },
    )?;
    drop(cache_guard);
    if should_abort() {
        return Err(CANCELLED.to_string());
    }
    let (acc, tiles, inf_ms) = attempt.output;
    let load_ms = attempt.load_ms;
    let ep_used = attempt.provider;
    let reused = attempt.reused;
    if reused {
        redlnx_common::trace_event!(
            "onnx_session_reused",
            "ep={} device={}",
            redlnx_common::trace::quoted(&ep_used.to_string()),
            redlnx_common::trace::quoted(dev)
        );
    }

    // match_gain: global scalar mean(input) / mean(raw_out) over all pixels
    // and channels (raw_out is ~1e8 magnitude). Serial so the summation
    // order, and so the scale, is deterministic; the pass is cheap.
    let mut sum_in = 0.0f64;
    let mut sum_out = 0.0f64;
    for i in 0..n {
        sum_in += lin[i][0] as f64 + lin[i][1] as f64 + lin[i][2] as f64;
        sum_out += acc[i][0] as f64 + acc[i][1] as f64 + acc[i][2] as f64;
    }
    // intentional NaN handling: !(x > 0.0) is true for NaN, x <= 0.0 is not
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(sum_out.abs() > 0.0) || !sum_out.is_finite() || !sum_in.is_finite() {
        return Err(format!(
            "match_gain degenerate (sum_in={sum_in}, sum_out={sum_out})"
        ));
    }
    let scale = (sum_in / sum_out) as f32;
    // Saturated light leaves channels near zero, where the model answers with
    // a 2-pixel row/column grid (X-Trans stage shots), and pulls such a
    // channel down (skin under blue light turns cyan) while the global level
    // still matches. The grid is taken out; the fine detail is kept and the
    // local colour is taken back from the input, where averaging over the
    // window cancels the noise. The grid averages out over a cell, so the
    // colour is measured on the model's output as it comes.
    let colour = ColourField::measure(&lin, &acc, scale, w, h);

    // denoised linRec2020 -> camRGB (M_inv), back into the pipeline, by the
    // same parallel pass that takes the grid out.
    remove_grid(&acc, scale, w, h, &mut image.pixels, |x, y, clean| {
        let shift = colour.at(x, y);
        mat3_mul_vec3(&m_inv, [0, 1, 2].map(|c| clean[c] + shift[c]))
    });

    let total_ms = t_total.elapsed().as_secs_f64() * 1e3;
    redlnx_common::trace_event!(
        "ai_denoise_frame_done",
        "w={} h={} ep={} tiles={} tile={} overlap={} reused={} load_ms={} inference_ms={} total_ms={} match_gain_scale={}",
        w,
        h,
        redlnx_common::trace::quoted(&ep_used.to_string()),
        tiles,
        tile,
        overlap,
        reused,
        load_ms.round() as i64,
        inf_ms.round() as i64,
        total_ms.round() as i64,
        scale
    );
    Ok(ApplyTelemetry {
        provider: ep_used,
        session_reused: reused,
        plane_reused: false,
        tier_reused: false,
        pending_collateral: None,
    })
}

#[cfg(feature = "ai-denoise")]
fn run_denoise_probe_tile(
    session: &mut ort::session::Session,
    input: &[f32],
    pth: usize,
    ptw: usize,
    timeout: std::time::Duration,
) -> Result<Vec<f32>, DenoiseRunError> {
    use ort::session::RunOptions;
    use ort::value::TensorRef;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};

    let tensor = TensorRef::from_array_view(([1usize, 3, pth, ptw], input))
        .map_err(|error| DenoiseRunError::Other(format!("input tensor: {error}")))?;
    let options = Arc::new(
        RunOptions::new()
            .map_err(|error| DenoiseRunError::Other(format!("run options: {error}")))?,
    );
    let timed_out = Arc::new(AtomicBool::new(false));
    let (done_tx, done_rx) = mpsc::channel();
    let watchdog_options = Arc::clone(&options);
    let watchdog_timed_out = Arc::clone(&timed_out);
    let watchdog = std::thread::spawn(move || {
        if matches!(
            done_rx.recv_timeout(timeout),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            watchdog_timed_out.store(true, Ordering::Release);
            if let Err(error) = watchdog_options.terminate() {
                tracing::warn!(
                    target: "redlnx_render::ai_denoise",
                    %error,
                    "failed to terminate timed-out ONNX provider probe"
                );
            }
        }
    });

    let run_result = session.run_with_options(ort::inputs![tensor], &options);
    let _ = done_tx.send(());
    let _ = watchdog.join();
    if timed_out.load(Ordering::Acquire) {
        return Err(DenoiseRunError::Provider(format!(
            "inference timed out after {}s during first-tile capability probe",
            timeout.as_secs()
        )));
    }
    let outputs = run_result
        .map_err(|error| super::ai_denoise_provider::classify_run_error("inference", error))?;
    let (_shape, values) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|error| DenoiseRunError::Other(format!("extract output: {error}")))?;
    Ok(values.to_vec())
}

// Tiled UNet inference over the camera-linear Rec.2020 buffer `lin`,
// overlapping tiles feather-blended into a full-frame raw output. Returns the
// weight-normalised blended output (raw network magnitude, pre-`match_gain`)
// plus the tile count and inference time. The provider fallback re-runs it
// with another `session`, same maths.
#[cfg(feature = "ai-denoise")]
#[allow(clippy::too_many_arguments)]
fn denoise_tiles(
    session: &mut ort::session::Session,
    lin: &[[f32; 3]],
    w: usize,
    h: usize,
    tile: usize,
    overlap: usize,
    pth: usize,
    ptw: usize,
    first_tile_timeout: Option<std::time::Duration>,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Result<(Vec<[f32; 3]>, usize, f64), DenoiseRunError> {
    use ort::value::TensorRef;
    use rayon::prelude::*;
    use std::time::Instant;

    let n = w * h;
    let step = (tile - overlap).max(1);

    // Accumulators for blended raw network output.
    let mut acc = vec![[0.0f32; 3]; n];
    let mut wsum = vec![0.0f32; n];

    // Reused NCHW input buffer, fully overwritten per tile (saves a ~12 MB
    // allocation per tile). Dims (pth×ptw) are part of the session cache key.
    let mut inp = vec![0.0f32; 3 * pth * ptw];

    // manual min/max chain preserves f32 NaN semantics (clamp differs on NaN)
    #[allow(clippy::manual_clamp)]
    let tri = |i: usize, len: usize, ov: usize| -> f32 {
        // Triangular feather: ~0 at the overlapped edges, 1 in the
        // interior; floored so single-tile-covered border pixels still
        // get a positive weight.
        if ov == 0 || len <= 2 * ov {
            return 1.0;
        }
        let i = i as f32;
        let len = len as f32;
        let ov = ov as f32;
        let left = (i + 1.0) / (ov + 1.0);
        let right = (len - i) / (ov + 1.0);
        left.min(right).min(1.0).max(1e-3)
    };

    let mut tiles = 0usize;
    let t_inf = Instant::now();
    let mut y0 = 0usize;
    loop {
        let y1 = (y0 + tile).min(h);
        let th = y1 - y0;
        let mut x0 = 0usize;
        loop {
            let x1 = (x0 + tile).min(w);
            let tw = x1 - x0;

            if should_abort() {
                return Err(DenoiseRunError::Other(CANCELLED.to_string()));
            }

            // NCHW f32 input: edge-replicate the real th×tw tile into the
            // fixed pth×ptw shape. Rows are packed in parallel.
            let (red, rest) = inp.split_at_mut(pth * ptw);
            let (green, blue) = rest.split_at_mut(pth * ptw);
            red.par_chunks_mut(ptw)
                .zip(green.par_chunks_mut(ptw))
                .zip(blue.par_chunks_mut(ptw))
                .enumerate()
                .for_each(|(yy, ((red, green), blue))| {
                    let sy = (y0 + yy.min(th - 1)).min(h - 1);
                    for xx in 0..ptw {
                        let sx = (x0 + xx.min(tw - 1)).min(w - 1);
                        let s = lin[sy * w + sx];
                        red[xx] = s[0];
                        green[xx] = s[1];
                        blue[xx] = s[2];
                    }
                });

            let mut blend_output = |ovals: &[f32]| -> Result<(), DenoiseRunError> {
                // UNet preserves spatial dims (input is padded to a stride
                // multiple), so the output is [1,3,pth,ptw]. Validate by
                // length rather than depending on the shape value's type.
                let (oh, ow) = (pth, ptw);
                if ovals.len() < 3 * oh * ow {
                    return Err(DenoiseRunError::Other(format!(
                        "output tensor too small: {} < {} (expected [1,3,{pth},{ptw}])",
                        ovals.len(),
                        3 * oh * ow
                    )));
                }
                // A tile adds once to each pixel it covers, so its rows blend
                // in parallel and every pixel still sums the tiles in order.
                acc[y0 * w..y1 * w]
                    .par_chunks_mut(w)
                    .zip(wsum[y0 * w..y1 * w].par_chunks_mut(w))
                    .enumerate()
                    .for_each(|(yy, (acc_row, wsum_row))| {
                        let wy = tri(yy, th, if y0 == 0 && y1 == h { 0 } else { overlap });
                        for xx in 0..tw {
                            let wx = tri(xx, tw, if x0 == 0 && x1 == w { 0 } else { overlap });
                            let wt = wx * wy;
                            let oi = yy * ow + xx;
                            let di = x0 + xx;
                            acc_row[di][0] += wt * ovals[oi];
                            acc_row[di][1] += wt * ovals[oh * ow + oi];
                            acc_row[di][2] += wt * ovals[2 * oh * ow + oi];
                            wsum_row[di] += wt;
                        }
                    });
                Ok(())
            };

            if tiles == 0 {
                if should_abort() {
                    return Err(DenoiseRunError::Other(CANCELLED.to_string()));
                }
                if let Some(timeout) = first_tile_timeout {
                    let ovals = run_denoise_probe_tile(session, &inp, pth, ptw, timeout)?;
                    if should_abort() {
                        return Err(DenoiseRunError::Other(CANCELLED.to_string()));
                    }
                    blend_output(&ovals)?;
                } else {
                    let tref = TensorRef::from_array_view(([1usize, 3, pth, ptw], inp.as_slice()))
                        .map_err(|e| DenoiseRunError::Other(format!("input tensor: {e}")))?;
                    let outputs = session.run(ort::inputs![tref]).map_err(|error| {
                        super::ai_denoise_provider::classify_run_error("inference", error)
                    })?;
                    if should_abort() {
                        return Err(DenoiseRunError::Other(CANCELLED.to_string()));
                    }
                    let (_oshape, ovals) = outputs[0]
                        .try_extract_tensor::<f32>()
                        .map_err(|e| DenoiseRunError::Other(format!("extract output: {e}")))?;
                    blend_output(ovals)?;
                }
            } else {
                if should_abort() {
                    return Err(DenoiseRunError::Other(CANCELLED.to_string()));
                }
                let tref = TensorRef::from_array_view(([1usize, 3, pth, ptw], inp.as_slice()))
                    .map_err(|e| DenoiseRunError::Other(format!("input tensor: {e}")))?;
                let outputs = session.run(ort::inputs![tref]).map_err(|error| {
                    super::ai_denoise_provider::classify_run_error("inference", error)
                })?;
                if should_abort() {
                    return Err(DenoiseRunError::Other(CANCELLED.to_string()));
                }
                let (_oshape, ovals) = outputs[0]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| DenoiseRunError::Other(format!("extract output: {e}")))?;
                blend_output(ovals)?;
            }
            tiles += 1;

            if x1 == w {
                break;
            }
            x0 += step;
        }
        if y1 == h {
            break;
        }
        y0 += step;
    }
    let inf_ms = t_inf.elapsed().as_secs_f64() * 1e3;

    // Resolve blended raw output, per pixel.
    acc.par_iter_mut().zip(wsum.par_iter()).for_each(|(a, &w)| {
        let s = if w > 0.0 { 1.0 / w } else { 0.0 };
        a[0] *= s;
        a[1] *= s;
        a[2] *= s;
    });

    Ok((acc, tiles, inf_ms))
}

// 3x3 inverse (f64 internally); None if singular/non-finite.
#[cfg(feature = "ai-denoise")]
fn inv3(m: &[[f32; 3]; 3]) -> Option<[[f32; 3]; 3]> {
    let a = [
        [m[0][0] as f64, m[0][1] as f64, m[0][2] as f64],
        [m[1][0] as f64, m[1][1] as f64, m[1][2] as f64],
        [m[2][0] as f64, m[2][1] as f64, m[2][2] as f64],
    ];
    let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let id = 1.0 / det;
    Some([
        [
            ((a[1][1] * a[2][2] - a[1][2] * a[2][1]) * id) as f32,
            ((a[0][2] * a[2][1] - a[0][1] * a[2][2]) * id) as f32,
            ((a[0][1] * a[1][2] - a[0][2] * a[1][1]) * id) as f32,
        ],
        [
            ((a[1][2] * a[2][0] - a[1][0] * a[2][2]) * id) as f32,
            ((a[0][0] * a[2][2] - a[0][2] * a[2][0]) * id) as f32,
            ((a[0][2] * a[1][0] - a[0][0] * a[1][2]) * id) as f32,
        ],
        [
            ((a[1][0] * a[2][1] - a[1][1] * a[2][0]) * id) as f32,
            ((a[0][1] * a[2][0] - a[0][0] * a[2][1]) * id) as f32,
            ((a[0][0] * a[1][1] - a[0][1] * a[1][0]) * id) as f32,
        ],
    ])
}

#[cfg(test)]
#[path = "ai_denoise_contract_tests.rs"]
mod contract_tests;

#[cfg(all(test, feature = "ai-denoise"))]
#[path = "ai_denoise_tests.rs"]
mod tests;
