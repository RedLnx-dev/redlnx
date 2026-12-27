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
// The export's use of the GPU device: the CFA stage that produces the frame,
// and which develop rows a resident run then stands in for.
//
// One admission per photo, taken before the demosaic (`ExportDemosaic::enter`)
// and held until the develop chain is done, sized on the fixed device need of
// the stage and the chain (`resource_budget::need`), with the device's room
// read before the CFA upload: a run larger than that room develops in bands,
// as does a run the device refuses for memory. The stage (CFA plane in,
// OPPOSED rebuild, optional Bayer CA/hotpixels, demosaic, headroom, colour
// matrix) produces the frame on the device, so the chain's first run inherits
// it instead of uploading it.
//
// With AI denoise in the tail the stage stops at camera RGB and returns the
// grant before the ONNX run, whose device arena it never counted; the chain
// asks again after it.
//
// `pipeline::render_core` walks `op_table::OPERATOR_CHAIN` in ranges and asks
// `covers` before each row: `true` means a resident run already produced the
// row's pixels and the CPU row is skipped; anything else (no admission, an
// uncovered row, a failed run) is `false` and the CPU row runs.
//
// The row-name -> `ChainOpKind` map is the one place the table's vocabulary
// meets the chain's; a stale copy would silently make an export CPU-only.
//
// Planners, engagement gates and atomic fallback are the preview's
// (`gpu::spatial::chain`): this decides where to ask, not what a run does.
//
// Without the `gpu` feature it carries no state, `covers` is always false and
// the stage is the CPU demosaic.

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;

use crate::Result;
use crate::operators::demosaic::{self, DemosaicIntent};
use crate::pipeline::LinearImage;

#[cfg(feature = "gpu")]
use crate::gpu::spatial::chain::{ChainOpKind, PlannedChains};
#[cfg(feature = "gpu")]
use redlnx_common::resource_budget::need;

/// The export's CFA stage: the device grant, and the frame it leaves resident.
///
/// The GPU arm is all-or-nothing: it covers the raw-domain highlight rebuild,
/// the demosaic and the colour matrix, because only rows inert on a default
/// export sit between them (DNG list-3, the camera-linear dump, AI denoise);
/// stopping at the demosaic would pay a full-frame readback for a row the CPU
/// does in 0.83 ms/MP.
pub(crate) struct ExportDemosaic {
    #[cfg(feature = "gpu")]
    residency: Option<crate::gpu::export_admission::Residency>,
    /// The stage produced the pixels, so the colour matrix is already in them.
    /// Separate from `frame`, which an external-compute pause may take at any
    /// moment: re-running the row over an eviction would apply it twice.
    #[cfg(feature = "gpu")]
    stage_ran: bool,
    #[cfg(feature = "gpu")]
    frame: crate::gpu::context::ResidentSlot<crate::gpu::spatial::GpuImage>,
    #[cfg(feature = "gpu")]
    resize_timing: std::time::Duration,
    #[cfg(feature = "gpu")]
    p0_timing: std::time::Duration,
    #[cfg(feature = "gpu")]
    raw_corrections: Option<crate::gpu::spatial::ops::raw_corrections::Metrics>,
    #[cfg(feature = "gpu")]
    highlights: Option<crate::operators::highlights::HighlightOutcome>,
    #[cfg(feature = "gpu")]
    camera_linear_readback: bool,
    /// The colour matrix the host frame still lacks: the post-NR matrix ran on
    /// the device frame the chain adopts, and nothing has read it back.
    #[cfg(feature = "gpu")]
    matrix_pending: Option<HostMatrix>,
}

#[cfg(feature = "gpu")]
#[derive(Default)]
struct ReferenceTimings {
    cfa_upload: std::time::Duration,
    raw: std::time::Duration,
    demosaic: std::time::Duration,
    opcodes: std::time::Duration,
    matrix: std::time::Duration,
    readback: std::time::Duration,
    dispatch: crate::gpu::spatial::plumbing::DispatchTimings,
}

#[cfg(feature = "gpu")]
type HostMatrix = Box<dyn Fn([f32; 3]) -> [f32; 3] + Send + Sync>;

/// Whether the stage may run at all for this photo, decided before the
/// demosaic because the admission below is sized on its answer.
///
/// `tail_inert`: every row between the demosaic and the colour matrix is a
/// no-op here, so the frame can cross them on the device. The highlight
/// headroom is not among them: the stage applies it itself
/// (`highlights_p0_gpu::apply_headroom`) at the CPU row's position.
#[cfg(feature = "gpu")]
fn stage_is_eligible(tail_inert: bool, camera_linear_readback: bool) -> bool {
    tail_inert || camera_linear_readback
}

/// The camera RGB of one decoded photo after the stage's demosaic and highlight
/// headroom, kept on the device for the next develop of the same decode. Up to
/// there the stage reads only the RAW, so a caller developing one photo several
/// times (`DecodedExportSource::reuse_demosaic`) pays the demosaic once. The kept
/// frame is device memory the admission does not count: the caller bounds how
/// many it holds.
#[derive(Default)]
pub(crate) struct CameraRgbReuse {
    #[cfg(feature = "gpu")]
    slot: std::sync::Mutex<Option<(StageKey, crate::gpu::spatial::GpuImage)>>,
}

/// What, besides the RAW, the stage's output up to the headroom depends on.
#[cfg(feature = "gpu")]
#[derive(Clone, Copy, PartialEq, Eq)]
struct StageKey {
    target_long: Option<u32>,
    rebuild_highlights: bool,
    raw_ca: bool,
    hotpixels_before_highlights: bool,
    /// The device the kept frame lives on (`context::generation`).
    generation: u64,
}

#[cfg(feature = "gpu")]
impl CameraRgbReuse {
    /// A handle on the kept frame; the stage writes in place, so it copies first.
    fn get(&self, key: StageKey) -> Option<crate::gpu::spatial::GpuImage> {
        let slot = self.slot.lock().ok()?;
        slot.as_ref()
            .filter(|(kept, _)| *kept == key)
            .map(|(_, frame)| frame.share())
    }

    fn put(&self, key: StageKey, frame: crate::gpu::spatial::GpuImage) {
        if let Ok(mut slot) = self.slot.lock() {
            *slot = Some((key, frame));
        }
    }
}

thread_local! {
    static CAMERA_RGB_REUSE: std::cell::RefCell<Option<std::sync::Arc<CameraRgbReuse>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run `develop` with `reuse` offered to the export CFA stage it reaches on
/// this thread; the previous offer comes back after it, also on a panic.
pub(crate) fn with_camera_rgb_reuse<R>(
    reuse: Option<&std::sync::Arc<CameraRgbReuse>>,
    develop: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<std::sync::Arc<CameraRgbReuse>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            CAMERA_RGB_REUSE.with(|cell| *cell.borrow_mut() = previous);
        }
    }
    let _restore = Restore(CAMERA_RGB_REUSE.with(|cell| cell.replace(reuse.cloned())));
    develop()
}

impl ExportDemosaic {
    pub(crate) fn stage3_applied(&self) -> bool {
        #[cfg(feature = "gpu")]
        {
            self.stage_ran
        }
        #[cfg(not(feature = "gpu"))]
        {
            false
        }
    }

    pub(crate) fn apply_stage3(
        &self,
        raw: &RawLinearFrame,
        image: &mut LinearImage,
        preview_quality: bool,
    ) {
        if self.stage3_applied() {
            return;
        }
        crate::operators::pipeline_core::dng_opcode::apply_stage3_accelerated(
            image,
            raw,
            preview_quality,
        );
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn try_preview_after_nr(
        &mut self,
        raw: &RawLinearFrame,
        image: &LinearImage,
        target_long: Option<u32>,
        nr: bool,
    ) -> Option<crate::preview_frame::PreviewCheckpoint> {
        let ctx = crate::gpu::context::current()?;
        let _residency = admit(need::bytes(need::CHAIN, image.width, image.height), true)?;
        let result = (|| -> std::result::Result<_, String> {
            let started = std::time::Instant::now();
            let mut frame = crate::gpu::spatial::GpuImage::upload(&ctx, image)?;
            let reupload = started.elapsed();
            let started = std::time::Instant::now();
            apply_colour_matrix_resident(&ctx, &frame, raw)?;
            let matrix = started.elapsed();
            let mut resize = std::time::Duration::ZERO;
            if let Some(target) = target_long {
                (frame, resize) =
                    crate::gpu::spatial::resample_gpu::resize_resident(&ctx, frame, target)?;
            }
            redlnx_common::trace_event!(
                "preview_post_nr_device",
                "reupload_us={} matrix_us={} resize_us={} camera_boundary={}",
                reupload.as_micros(),
                matrix.as_micros(),
                resize.as_micros(),
                if nr {
                    "host-ort-no-shared-device-buffer"
                } else {
                    "host-camera-recovery"
                }
            );
            let (width, height) = (frame.width, frame.height);
            let slot = std::sync::Arc::new(crate::gpu::context::ResidentSlot::new());
            slot.park(frame);
            Ok(crate::preview_frame::PreviewCheckpoint::device_only(
                slot, width, height,
            ))
        })();
        result.map_err(|error| tracing::warn!(%error, "post-NR preview GPU stage failed; atomic CPU recovery")).ok()
    }
    #[cfg(feature = "gpu")]
    pub(crate) fn try_preview_stage(
        &mut self,
        raw: &RawLinearFrame,
        target_long: Option<u32>,
        rebuild_highlights: bool,
        raw_ca: bool,
        hotpixels_before_highlights: bool,
        intent: DemosaicIntent,
    ) -> Option<crate::preview_frame::PreviewCheckpoint> {
        self.residency.as_ref()?;
        let cfa = raw.cfa().filter(|cfa| cfa.is_rgb())?;
        let method = demosaic::resolved_method(raw, intent, target_long)?;
        let kernel = resident_demosaic(method)?;
        let ctx = crate::gpu::context::current()?;
        #[cfg(feature = "ai-denoise")]
        let model_rgb = crate::cfa_denoise::offered_model_rgb();
        #[cfg(not(feature = "ai-denoise"))]
        let model_rgb: Option<std::sync::Arc<ModelRgb>> = None;
        // A device lost midway is replaced and the stage runs once more on
        // the new one.
        let result = crate::gpu::context::retry_on_loss(ctx, |ctx| {
            resident_stage(
                ctx,
                raw,
                cfa,
                kernel,
                raw.width as u32,
                raw.height as u32,
                target_long,
                rebuild_highlights,
                raw_ca,
                hotpixels_before_highlights,
                true,
                false,
                None,
                model_rgb.as_deref(),
                intent == DemosaicIntent::FastPreview,
            )
        });
        match result {
            Ok(output) => {
                #[cfg(feature = "ai-denoise")]
                if model_rgb.is_some() {
                    crate::cfa_denoise::take_model_rgb();
                }
                let (width, height) = (output.frame.width, output.frame.height);
                let timings = &output.timings;
                redlnx_common::trace_event!(
                    "preview_reference_stages",
                    "route={:?} width={} height={} cfa_upload_us={} raw_corrections_us={} demosaic_us={} pipeline_us={} submit_us={} wait_us={} stage3_us={} matrix_us={} resize_us={} readback_us={} frame_readback_bytes={} cpu_post_us={} reupload_us={} nr_boundary={}",
                    method,
                    width,
                    height,
                    timings.cfa_upload.as_micros(),
                    timings.raw.as_micros(),
                    timings.demosaic.as_micros(),
                    timings.dispatch.pipeline.as_micros(),
                    timings.dispatch.submit.as_micros(),
                    timings.dispatch.wait.as_micros(),
                    timings.opcodes.as_micros(),
                    timings.matrix.as_micros(),
                    output.resize_timing.as_micros(),
                    timings.readback.as_micros(),
                    0_u64,
                    0_u64,
                    0_u64,
                    "none"
                );
                let slot = std::sync::Arc::new(crate::gpu::context::ResidentSlot::new());
                slot.park(output.frame);
                self.residency = None;
                Some(crate::preview_frame::PreviewCheckpoint::device_only(
                    slot, width, height,
                ))
            }
            Err(error) => {
                log_stage_failure(&error);
                None
            }
        }
    }
    /// Take the device before the demosaic, only for a photo the stage can
    /// serve. Otherwise the grant is left to `ExportChains::plan`, which asks at
    /// the chain's working size (a downscaled export charged at native size
    /// would admit fewer photos). An `interactive` stage draws on the editor's
    /// part when it fits there.
    #[cfg(feature = "gpu")]
    pub(crate) fn enter(
        width: u32,
        height: u32,
        tail_inert: bool,
        target_long: Option<u32>,
        camera_linear_readback: bool,
        interactive: bool,
    ) -> Self {
        let residency = stage_is_eligible(tail_inert, camera_linear_readback)
            .then(|| admit(stage_need(width, height, target_long), interactive))
            .flatten();
        Self {
            residency,
            stage_ran: false,
            frame: crate::gpu::context::ResidentSlot::new(),
            resize_timing: std::time::Duration::ZERO,
            p0_timing: std::time::Duration::ZERO,
            raw_corrections: None,
            highlights: None,
            camera_linear_readback,
            matrix_pending: None,
        }
    }

    #[cfg(not(feature = "gpu"))]
    pub(crate) fn enter(
        _width: u32,
        _height: u32,
        _tail_inert: bool,
        _target_long: Option<u32>,
        _camera_linear_readback: bool,
        _interactive: bool,
    ) -> Self {
        Self {}
    }

    /// The stage, or nothing. `None` hands the whole span back to the CPU —
    /// the caller runs the highlight rebuild, optional raw corrections and
    /// demosaic on its own frame, in that order.
    ///
    /// `rebuild_highlights` is the caller's `pre_demosaic_needs_owned`: the
    /// stage stands in for `highlights::apply_if_enabled`, which routes every
    /// mode to the single OPPOSED implementation.
    pub(crate) fn try_stage_with_raw_ca(
        &mut self,
        raw: &RawLinearFrame,
        target_long: Option<u32>,
        rebuild_highlights: bool,
        raw_ca: bool,
        hotpixels_before_highlights: bool,
    ) -> Option<LinearImage> {
        #[cfg(feature = "gpu")]
        {
            let staged = self.try_resident_stage(
                raw,
                target_long,
                rebuild_highlights,
                raw_ca,
                hotpixels_before_highlights,
            );
            // A camera-linear readback leaves nothing on the device for the
            // ONNX run that follows, and that run's arena is device memory the
            // grant never counted: the chain asks again after it.
            if self.camera_linear_readback {
                self.residency = None;
            }
            staged
        }
        #[cfg(not(feature = "gpu"))]
        {
            let _ = (
                raw,
                target_long,
                rebuild_highlights,
                raw_ca,
                hotpixels_before_highlights,
            );
            None
        }
    }

    pub(crate) fn release_before_nr(&mut self) {
        #[cfg(feature = "gpu")]
        if self.camera_linear_readback {
            self.residency = None;
        }
    }

    pub(crate) fn raw_correction_timings(
        &self,
        timings: &mut Vec<(&'static str, u128)>,
    ) -> Option<(usize, u128)> {
        #[cfg(feature = "gpu")]
        if let Some(metrics) = &self.raw_corrections {
            metrics.fold(timings);
            return Some((metrics.fixes, metrics.elapsed().as_micros()));
        }
        let _ = timings;
        None
    }

    /// What the stage's highlight rebuild found, for the NR Bayer admission;
    /// the device carried the headroom itself. `None` = no rebuild on a
    /// camera-linear stage.
    pub(crate) fn highlight_outcome(
        &self,
    ) -> Option<crate::operators::highlights::HighlightOutcome> {
        #[cfg(feature = "gpu")]
        {
            self.highlights
        }
        #[cfg(not(feature = "gpu"))]
        None
    }

    /// The CPU arm of [`Self::try_stage_with_raw_ca`], called by the frame's
    /// owner once the stage has declined.
    pub(crate) fn cpu_demosaic(
        raw: &RawLinearFrame,
        target_long: Option<u32>,
    ) -> Result<LinearImage> {
        demosaic::demosaic_to_camera_linear(raw, DemosaicIntent::Reference, target_long)
    }

    /// The colour-matrix row. Already applied by the resident stage, or the CPU
    /// operator — the two never both run.
    pub(crate) fn colour_matrix(
        &self,
        raw: &RawLinearFrame,
        image: &mut LinearImage,
    ) -> Result<()> {
        #[cfg(feature = "gpu")]
        if self.stage_ran {
            return Ok(());
        }
        demosaic::apply_colour_matrix(raw, image)
    }

    /// After ONNX, upload the host frame for the GPU matrix and optional resize.
    /// A resized frame comes back down at once; a full-size one stays on the
    /// device alone, and the host keeps the camera RGB until the chain's first
    /// readback or a reader that needs it first ([`ExportChains`]). The host
    /// frame changes only after the whole GPU span succeeds.
    pub(crate) fn colour_matrix_after_nr(
        &mut self,
        raw: &RawLinearFrame,
        image: &mut LinearImage,
        target_long: Option<u32>,
    ) -> Result<bool> {
        #[cfg(feature = "gpu")]
        if self.camera_linear_readback && self.try_colour_matrix_resident(raw, image, target_long) {
            return Ok(true);
        }
        #[cfg(not(feature = "gpu"))]
        let _ = target_long;
        self.colour_matrix(raw, image)?;
        Ok(false)
    }

    /// The starved-chroma admission on the frame leaving the colour matrix: on
    /// the device frame when the stage left it there, submitted and never
    /// waited for; probed on the host otherwise, also when only the device
    /// frame has the matrix: then the probe applies the same per-pixel matrix
    /// to the pixels it samples.
    pub(crate) fn starved_chroma_plan(
        &self,
        image: &LinearImage,
    ) -> Option<crate::operators::detail::starved_chroma::Admission> {
        use crate::operators::detail::starved_chroma::{self, Admission};
        #[cfg(feature = "gpu")]
        if let Some(ctx) = crate::gpu::context::current()
            && let Some(admitted) = self
                .frame
                .map(|frame| {
                    ((frame.width, frame.height) == (image.width, image.height)).then(|| {
                        crate::gpu::spatial::starved_chroma_gpu::admit_resident(&ctx, frame)
                    })
                })
                .flatten()
        {
            match admitted {
                Ok(stats) => return Some(Admission::Device(stats)),
                Err(error) => {
                    tracing::warn!(%error, "GPU starved chroma admission failed; probing the host frame")
                }
            }
        }
        #[cfg(feature = "gpu")]
        if let Some(matrix) = &self.matrix_pending {
            return starved_chroma::plan_mapped(image, matrix).map(Admission::Host);
        }
        starved_chroma::plan(image).map(Admission::Host)
    }

    /// The frame leaving the colour matrix, fitted inside `max_dim` and
    /// lens-corrected as the lens rows will correct it: the copy an automatic
    /// Upright is analysed on. Fitted and corrected on the device when the
    /// device holds the frame; on the host otherwise.
    pub(crate) fn fitted_lens_corrected(
        &self,
        image: &LinearImage,
        max_dim: u32,
        profile: Option<&crate::operators::geometry::lens::ResolvedLensCorrection>,
        lc: &redlnx_common::LensCorrections,
    ) -> LinearImage {
        #[cfg(feature = "gpu")]
        if let Some(ctx) = crate::gpu::context::current()
            && let Some(frame) = self.frame.map(crate::gpu::spatial::GpuImage::share)
        {
            let (width, height) =
                crate::pipeline::resize_dimensions(frame.width, frame.height, max_dim)
                    .unwrap_or((frame.width, frame.height));
            // Never waits: the export may already hold the render part, and the
            // host frame serves when the device has no room beside it.
            let read =
                redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Render)
                    .try_acquire(need::bytes(2 * need::FRAME, width, height))
                    .ok_or_else(|| "no device room".to_owned())
                    .and_then(|_permit| {
                        let fitted = if (width, height) == (frame.width, frame.height) {
                            frame.copy_checked(&ctx, width, height)?
                        } else {
                            crate::gpu::spatial::resample_gpu::resize_resident(
                                &ctx, frame, max_dim,
                            )?
                            .0
                        };
                        crate::gpu::spatial::lens_gpu::apply_input_resident(
                            &ctx, &fitted, profile, lc,
                        )?;
                        fitted.download(&ctx)
                    });
            match read {
                Ok(fitted) => return fitted,
                Err(error) => {
                    tracing::warn!(%error, "Upright analysis copy failed on the device; fitting the host frame")
                }
            }
        }
        let mut fitted = crate::pipeline::resized_max_dim(image, max_dim);
        #[cfg(feature = "gpu")]
        if let Some(matrix) = &self.matrix_pending {
            fitted.pixels.iter_mut().for_each(|px| *px = matrix(*px));
        }
        crate::operators::geometry::lens::apply_input(&mut fitted, profile, lc);
        fitted
    }

    #[cfg(feature = "gpu")]
    fn try_colour_matrix_resident(
        &mut self,
        raw: &RawLinearFrame,
        image: &mut LinearImage,
        target_long: Option<u32>,
    ) -> bool {
        use crate::gpu::spatial::{GpuImage, resample_gpu};

        self.residency = None;
        let Some(ctx) = crate::gpu::context::current() else {
            return false;
        };
        let Some(residency) = admit(need::bytes(need::CHAIN, image.width, image.height), false)
        else {
            return false;
        };
        let result = (|| -> std::result::Result<_, String> {
            let mut frame = GpuImage::upload(&ctx, image)?;
            apply_colour_matrix_resident(&ctx, &frame, raw)?;
            let Some(target_long) = target_long else {
                return Ok((None, frame, std::time::Duration::ZERO));
            };
            let resize_timing;
            (frame, resize_timing) = resample_gpu::resize_resident(&ctx, frame, target_long)?;
            let mut output = LinearImage {
                width: frame.width,
                height: frame.height,
                pixels: vec![[0.0; 3]; (frame.width as usize) * (frame.height as usize)],
            };
            frame.download_into(&ctx, &mut output)?;
            Ok((Some(output), frame, resize_timing))
        })();
        match result {
            Ok((output, frame, resize_timing)) => {
                match output {
                    Some(output) => *image = output,
                    None => {
                        self.matrix_pending = Some(Box::new(demosaic::colour_matrix_pixel(raw)));
                    }
                }
                self.resize_timing = resize_timing;
                self.frame.park(frame);
                self.residency = Some(residency);
                true
            }
            Err(err) => {
                tracing::warn!("post-NR GPU colour matrix failed ({err}); falling back to CPU");
                false
            }
        }
    }

    #[cfg(feature = "gpu")]
    fn try_resident_stage(
        &mut self,
        raw: &RawLinearFrame,
        target_long: Option<u32>,
        rebuild_highlights: bool,
        raw_ca: bool,
        hotpixels_before_highlights: bool,
    ) -> Option<LinearImage> {
        // A grant exists only when `stage_is_eligible` said yes.
        self.residency.as_ref()?;
        let cfa = raw.cfa()?;
        if !cfa.is_rgb() {
            return None;
        }
        let method = demosaic::resolved_method(raw, DemosaicIntent::Reference, target_long)?;
        let kernel = resident_demosaic(method)?;
        let ctx = crate::gpu::context::current()?;
        let (width, height) = (raw.width as u32, raw.height as u32);
        // A camera-linear stage feeds AI denoise, which the reuse never serves.
        let reuse = (!self.camera_linear_readback)
            .then(|| CAMERA_RGB_REUSE.with(|cell| cell.borrow().clone()))
            .flatten();
        #[cfg(feature = "ai-denoise")]
        let model_rgb = (!self.camera_linear_readback)
            .then(crate::cfa_denoise::offered_model_rgb)
            .flatten();
        #[cfg(not(feature = "ai-denoise"))]
        let model_rgb: Option<std::sync::Arc<ModelRgb>> = None;
        // A device lost midway is replaced and the stage runs once more on
        // the new one.
        match crate::gpu::context::retry_on_loss(ctx, |ctx| {
            resident_stage(
                ctx,
                raw,
                cfa,
                kernel,
                width,
                height,
                target_long,
                rebuild_highlights,
                raw_ca,
                hotpixels_before_highlights,
                !self.camera_linear_readback,
                true,
                reuse.as_deref(),
                model_rgb.as_deref(),
                false,
            )
        }) {
            Ok(StageOutput {
                image,
                frame,
                resize_timing,
                p0_timing,
                raw_corrections,
                clipped,
                ..
            }) => {
                #[cfg(feature = "ai-denoise")]
                if model_rgb.is_some() {
                    crate::cfa_denoise::take_model_rgb();
                }
                self.stage_ran = !self.camera_linear_readback;
                self.resize_timing = resize_timing;
                self.p0_timing = p0_timing;
                self.raw_corrections = raw_corrections;
                // The CPU operator writes only when something clipped, so the
                // tally alone answers both of the admission's questions.
                self.highlights =
                    clipped.map(|clipped| crate::operators::highlights::HighlightOutcome {
                        headroom: 1.0,
                        changed: clipped > 0,
                        clipped,
                    });
                if !self.camera_linear_readback {
                    self.frame.park(frame);
                }
                image
            }
            Err(err) => {
                log_stage_failure(&err);
                None
            }
        }
    }
}

/// The device kernel a resolved demosaic method reaches, and `None` for the
/// ones with no port here (the dual, the sub-margin bilinear, the 3-pass
/// X-Trans): an unported method must never be silently swapped for one that
/// does exist.
#[cfg(feature = "gpu")]
type ResidentDemosaic = fn(
    &crate::gpu::GpuContext,
    &crate::gpu::spatial::GpuPlane,
    &rawler::CFA,
    [f32; 4],
) -> std::result::Result<crate::gpu::spatial::GpuImage, String>;

#[cfg(feature = "gpu")]
fn resident_demosaic(
    method: crate::operators::demosaic::DemosaicMethod,
) -> Option<ResidentDemosaic> {
    use crate::gpu::spatial::{demosaic_markesteijn_gpu, demosaic_rcd_gpu, demosaic_reduced_gpu};
    use crate::operators::demosaic::DemosaicMethod;

    match method {
        DemosaicMethod::BayerRcd => Some(demosaic_rcd_gpu::demosaic_resident),
        DemosaicMethod::XtransDt1 => {
            Some(|ctx, plane, cfa, _| demosaic_markesteijn_gpu::demosaic_resident(ctx, plane, cfa))
        }
        DemosaicMethod::BayerHalfSize => Some(|ctx, plane, cfa, _| {
            demosaic_reduced_gpu::bayer_half_size_resident(ctx, plane, cfa)
        }),
        DemosaicMethod::XtransThirdSize => Some(|ctx, plane, cfa, _| {
            demosaic_reduced_gpu::xtrans_third_size_resident(ctx, plane, cfa)
        }),
        _ => None,
    }
}

#[cfg(feature = "gpu")]
struct StageOutput {
    image: Option<LinearImage>,
    frame: crate::gpu::spatial::GpuImage,
    resize_timing: std::time::Duration,
    p0_timing: std::time::Duration,
    raw_corrections: Option<crate::gpu::spatial::ops::raw_corrections::Metrics>,
    /// Clipped photosites the highlight rebuild found, on a camera-linear stage.
    clipped: Option<usize>,
    timings: ReferenceTimings,
}

#[cfg(all(feature = "gpu", feature = "ai-denoise"))]
use crate::cfa_denoise::ModelRgb;
#[cfg(all(feature = "gpu", not(feature = "ai-denoise")))]
type ModelRgb = std::convert::Infallible;

/// CFA -> highlights -> optional Bayer CA/hotpixels -> demosaic -> headroom ->
/// optional TreeNet RGB -> optional colour matrix -> readback; a
/// `preview_quality` stage takes the preview's DNG list-3 subset and the
/// bridge's clip-to-white before the matrix, as the CPU preview does. The
/// export arm keeps the device copy; AI NR stops at camera RGB and releases it before
/// ONNX. `image` is built here and returned only on success, so a failure
/// leaves the caller nothing to undo.
#[cfg(feature = "gpu")]
#[allow(clippy::too_many_arguments)] // the stage's inputs, each one a gate of its own
fn resident_stage(
    ctx: &crate::gpu::GpuContext,
    raw: &RawLinearFrame,
    cfa: &rawler::CFA,
    kernel: ResidentDemosaic,
    width: u32,
    height: u32,
    target_long: Option<u32>,
    rebuild_highlights: bool,
    raw_ca: bool,
    hotpixels_before_highlights: bool,
    apply_colour_matrix: bool,
    readback: bool,
    reuse: Option<&CameraRgbReuse>,
    model_rgb: Option<&ModelRgb>,
    preview_quality: bool,
) -> std::result::Result<StageOutput, String> {
    use crate::gpu::spatial::{GpuPlane, highlights_p0_gpu};

    let dispatch_before = crate::gpu::spatial::plumbing::DispatchTimings::snapshot();
    let mut timings = ReferenceTimings::default();
    let key = StageKey {
        target_long,
        rebuild_highlights,
        raw_ca,
        hotpixels_before_highlights,
        generation: ctx.generation,
    };
    let mut raw_corrections = None;
    let mut p0_timing = std::time::Duration::ZERO;
    let mut headroom = None;
    let mut frame = if let Some(kept) = reuse.and_then(|reuse| reuse.get(key)) {
        let started = std::time::Instant::now();
        let frame = kept.copy_checked(ctx, kept.width, kept.height)?;
        timings.cfa_upload = started.elapsed();
        frame
    } else {
        let started = std::time::Instant::now();
        let values = crate::operators::demosaic::input::active_cfa(raw);
        let mut plane = GpuPlane::upload(ctx, values.as_ref(), width, height)?;
        timings.cfa_upload = started.elapsed();
        let started = std::time::Instant::now();
        // Without raw CA the order is hotpixels -> highlights; with CA it is
        // highlights -> CA -> hotpixels. Both stay inside atomic recovery.
        if hotpixels_before_highlights {
            raw_corrections = Some(crate::gpu::spatial::ops::raw_corrections::apply_hotpixels(
                ctx, &plane, cfa,
            )?);
        }
        if rebuild_highlights {
            let started = std::time::Instant::now();
            let outcome = highlights_p0_gpu::rebuild_resident(ctx, &plane, raw)?;
            p0_timing = started.elapsed();
            if let Some((rebuilt, carry)) = outcome {
                // The uploaded plane goes here: only one of the two is bound for
                // the demosaic, and the stage peaks at the size of one.
                plane = rebuilt;
                headroom = Some(carry);
            }
        }
        if raw_ca {
            let (corrected, metrics) =
                crate::gpu::spatial::ops::raw_corrections::apply(ctx, plane, raw)?;
            plane = corrected;
            raw_corrections = Some(metrics);
        }
        timings.raw = started.elapsed();
        let started = std::time::Instant::now();
        let frame = kernel(ctx, &plane, cfa, raw.wb_coeffs())?;
        timings.demosaic = started.elapsed();
        drop(plane);
        if let Some(carry) = &headroom {
            highlights_p0_gpu::apply_headroom(ctx, &frame, carry)?;
        }
        if let Some(reuse) = reuse {
            reuse.put(key, frame.copy_checked(ctx, frame.width, frame.height)?);
        }
        frame
    };
    if let Some(rgb) = model_rgb {
        #[cfg(feature = "ai-denoise")]
        crate::cfa_denoise::blend_rgb_resident(ctx, &frame, rgb)?;
        #[cfg(not(feature = "ai-denoise"))]
        match *rgb {}
    }
    if apply_colour_matrix {
        let started = std::time::Instant::now();
        frame =
            crate::gpu::spatial::ops::dng_opcode::apply_resident(ctx, frame, raw, preview_quality)?;
        if preview_quality {
            crate::gpu::spatial::demosaic_reduced_gpu::bridge_clip_to_white_resident(
                ctx,
                &frame,
                raw.wb_coeffs(),
            )?;
        }
        timings.opcodes = started.elapsed();
        let started = std::time::Instant::now();
        apply_colour_matrix_resident(ctx, &frame, raw)?;
        timings.matrix = started.elapsed();
    }
    let mut resize_timing = std::time::Duration::ZERO;
    if let Some(target_long) = target_long {
        (frame, resize_timing) =
            crate::gpu::spatial::resample_gpu::resize_resident(ctx, frame, target_long)?;
    }
    let image = if readback {
        let started = std::time::Instant::now();
        let image = frame.download(ctx)?;
        timings.readback = started.elapsed();
        Some(image)
    } else {
        None
    };
    // AI NR's Bayer admission reads the clipped tally: only the camera-linear
    // stage it follows pays that readback, after the frame's own.
    let clipped = (rebuild_highlights && !apply_colour_matrix)
        .then(|| headroom.as_ref().map_or(Ok(0), |carry| carry.clipped(ctx)))
        .transpose()?;
    timings.dispatch =
        crate::gpu::spatial::plumbing::DispatchTimings::snapshot().since(dispatch_before);
    Ok(StageOutput {
        image,
        frame,
        resize_timing,
        p0_timing,
        raw_corrections,
        clipped,
        timings,
    })
}

#[cfg(feature = "gpu")]
fn apply_colour_matrix_resident(
    ctx: &crate::gpu::GpuContext,
    frame: &crate::gpu::spatial::GpuImage,
    raw: &RawLinearFrame,
) -> std::result::Result<(), String> {
    use crate::gpu::spatial::cam_matrix_gpu;

    let (cam_to_working, scene_grey_gain) = demosaic::colour_matrix_terms(raw);
    cam_matrix_gpu::apply_resident_compressing(
        ctx,
        frame,
        &cam_to_working,
        scene_grey_gain,
        !raw.is_rendered_source(),
    )
}

/// The CFA stage of a `width`×`height` RAW and a chain run at the size it
/// develops to, whichever is larger.
#[cfg(feature = "gpu")]
fn stage_need(width: u32, height: u32, target_long: Option<u32>) -> u64 {
    let (target_width, target_height) = target_long
        .and_then(|target| crate::pipeline::resize_dimensions(width, height, target))
        .unwrap_or((width, height));
    need::bytes(need::CFA_STAGE, width, height).max(need::bytes(
        need::CHAIN,
        target_width,
        target_height,
    ))
}

/// Wait for `need` bytes of device: the render part for an export, the
/// editor's part for an interactive frame that fits it. `None` = GPU export
/// off, no device, or the export was cancelled while waiting.
#[cfg(feature = "gpu")]
fn wait_device(need: u64, interactive: bool) -> Option<crate::gpu::export_admission::Residency> {
    use crate::gpu::export_admission::{enabled, enter, interactive_part};
    if !enabled() || crate::gpu::context::current().is_none() {
        return None;
    }
    // An interactive stage asks where its job already holds the device.
    let part = if interactive {
        crate::gpu::export_admission::job_part().unwrap_or_else(|| interactive_part(need))
    } else {
        redlnx_common::resource_budget::Part::Render
    };
    let cancel = crate::export_cancel::current();
    enter(need, part, || crate::export_cancel::raised(&cancel))
}

/// [`wait_device`], then read the room the device has for `need` before the
/// photo allocates there.
#[cfg(feature = "gpu")]
fn admit(need: u64, interactive: bool) -> Option<crate::gpu::export_admission::Residency> {
    let mut residency = wait_device(need, interactive)?;
    residency.measure(need);
    Some(residency)
}

/// The device admission of a photo whose sensor denoiser runs before its CFA
/// stage, taken in the photo's job before the denoiser's first device stage
/// and held until the develop ends: the denoiser's stages, on whichever
/// thread the job is carried to, the CFA stage and the chain are served from
/// it (`resource_budget::Pool::within_job`) instead of each queueing for the
/// part again behind other photos. Sized as the CFA stage asks; the room is
/// read by the stage itself, before its upload. `None` = GPU export off, no
/// device, or cancelled.
#[cfg(feature = "gpu")]
pub(crate) fn admit_photo(
    width: u32,
    height: u32,
    target_long: Option<u32>,
    interactive: bool,
) -> Option<crate::gpu::export_admission::Residency> {
    let need = stage_need(width, height, target_long);
    let residency = wait_device(need, interactive);
    redlnx_common::trace_event!(
        "photo_device_admission",
        "need_mib={} granted_mib={} interactive={interactive}",
        need >> 20,
        residency
            .as_ref()
            .map_or(0, |residency| residency.bytes() >> 20)
    );
    residency
}

#[cfg(feature = "gpu")]
fn log_stage_failure(err: &str) {
    use std::sync::OnceLock;
    static LOGGED: OnceLock<()> = OnceLock::new();
    if LOGGED.set(()).is_ok() {
        tracing::warn!("export CFA stage failed ({err}); the demosaic falls back to CPU");
    } else {
        redlnx_common::trace_event!(
            "export_cfa_stage_failed",
            "msg=\"export CFA stage failed again ({err}), CPU fallback\""
        );
    }
}

#[cfg(feature = "gpu")]
pub(crate) struct ExportChains {
    chains: Option<Chains>,
    /// The stage's [`ExportDemosaic::matrix_pending`], applied to the host
    /// frame the first time a CPU row, a band or a released frame needs it
    /// before a run has read the device frame back.
    matrix_pending: Option<HostMatrix>,
    /// The tail's first run may start on the adopted device frame instead of
    /// the host one.
    device_frame_stands_in: bool,
}

#[cfg(feature = "gpu")]
struct Chains {
    tail: PlannedChains,
    display: Option<PlannedChains>,
    breaks_before: Vec<&'static str>,
    /// The planner walked the rows, so one it neither runs nor breaks on is
    /// the identity; off for a canvas too small to plan.
    rows_planned: bool,
    cam_odt: crate::gpu::spatial::chain::ChainTimings,
    resize_timing: std::time::Duration,
    p0_timing: std::time::Duration,
}

#[cfg(feature = "gpu")]
impl ExportChains {
    pub(crate) fn plan(
        adj: &DevelopSettings,
        ctx: &crate::op_table::OpCtx,
        width: u32,
        height: u32,
        stage: ExportDemosaic,
    ) -> Self {
        use crate::gpu::spatial::chain::{
            EconomicCtx, ResidentLifetime, plan_export_tail, plans_canvas,
        };

        let ExportDemosaic {
            residency,
            frame,
            resize_timing,
            p0_timing,
            matrix_pending,
            ..
        } = stage;
        // The CFA stage or post-NR matrix passes its grant along with its frame.
        // Otherwise the ask lands here at the chain's actual dimensions.
        let Some(residency) =
            residency.or_else(|| admit(need::bytes(need::CHAIN, width, height), false))
        else {
            let reason = if crate::gpu::export_admission::enabled()
                && (crate::gpu::context::current().is_some()
                    || crate::gpu::context::external_compute_paused())
            {
                crate::gpu::spatial::chain::GpuRoutingReason::AdmissionRefused
            } else {
                crate::gpu::spatial::chain::GpuRoutingReason::NoDevice
            };
            crate::gpu::spatial::chain::record_routing(reason, "export-chain");
            return Self {
                chains: None,
                matrix_pending,
                device_frame_stands_in: false,
            };
        };
        // The export chain is full-frame only; this rebuild would flatten a
        // carried region into the output's extent. The display-tail regional
        // route never plans through here, so a region is a wiring mistake.
        debug_assert!(
            ctx.frame.is_full_frame(),
            "export chain is full-frame-only: canvas {:?} region {:?}",
            ctx.frame.canvas(),
            ctx.frame.region()
        );
        let economic_ctx = EconomicCtx {
            demosaic_sharpen: ctx.demosaic_sharpen,
            lens_profile: ctx.lens_profile,
            detail_scale: ctx.detail_scale.factor(),
            camera_make: ctx.camera_make,
            camera_model: ctx.camera_model,
            iso: ctx.iso,
            sensor_to_buffer: ctx.sensor_to_buffer,
            as_shot_cct: ctx.as_shot_cct,
            as_shot_tint: ctx.as_shot_tint,
            capture_white: ctx.capture_white,
            camera_hue_sat: ctx.camera_hue_sat,
            exif_orientation: ctx.exif_orientation,
            starved_chroma: ctx.starved_chroma,
            frame: crate::frame_context::FrameContext::full_frame(
                ctx.frame.native(),
                (width, height),
            ),
        };
        let (mut runs, breaks_before) = plan_export_tail(adj, &economic_ctx).into_parts();
        for run in &mut runs {
            run.bind_mask_rasters(ctx.rasters);
            run.bind_local_curves(ctx.local_curves.clone());
            run.bind_output_scale(ctx.output_scale);
        }
        let mut tail = PlannedChains::new(runs, ResidentLifetime::Caller);
        // An op declaring more than the chain row asks again, after letting go
        // of the frame and the grant: waiting while holding them could wait on
        // another photo doing the same.
        let need = tail.device_need(width, height);
        let part =
            redlnx_common::resource_budget::vram(redlnx_common::resource_budget::Part::Render)
                .capacity_bytes();
        let residency = if need.min(part) > residency.bytes() {
            drop(frame.take());
            drop(residency);
            match admit(need, false) {
                Some(residency) => residency,
                None => {
                    crate::gpu::spatial::chain::record_routing(
                        crate::gpu::spatial::chain::GpuRoutingReason::Cancelled,
                        "export-chain",
                    );
                    return Self {
                        chains: None,
                        matrix_pending,
                        device_frame_stands_in: false,
                    };
                }
            }
        } else {
            residency
        };
        let banded = residency.planned_bands(need);
        if let Some(budget) = banded {
            crate::gpu::export_admission::notice(format!(
                "{width}x{height} needs {need} device bytes, more than the device holds ({budget}): developed in bands"
            ));
        }
        let banded = banded.is_some();
        tail.attach_residency(residency);
        // Each run keeps its result as mapped host memory and the repack waits
        // for a reader, when the RAM render part spares that frame beside the
        // image; otherwise each run repacks as it ends. Bands read the image.
        if !banded
            && let Some(held) =
                redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Render)
                    .try_acquire(need::bytes(need::FRAME, width, height))
        {
            tail.defer_host(held);
        }
        let frame = frame
            .take()
            .filter(|frame| frame.width == width && frame.height == height);
        // Bands read the host frame, so only an unbanded run can start on the
        // device frame in its place.
        let device_frame_stands_in = frame.is_some() && !banded;
        if let Some(frame) = frame {
            tail.adopt_resident(frame);
        }
        Self {
            chains: Some(Chains {
                tail,
                display: None,
                breaks_before,
                rows_planned: plans_canvas(width, height),
                cam_odt: crate::gpu::spatial::chain::ChainTimings::default(),
                resize_timing,
                p0_timing,
            }),
            matrix_pending,
            device_frame_stands_in,
        }
    }

    fn release_at_break(&mut self, row: &str) {
        if let Some(chains) = self.chains.as_mut()
            && chains.breaks_before.contains(&row)
        {
            chains.tail.release_resident();
        }
    }

    /// Give the host frame the colour matrix the device frame already has.
    fn settle_host(&mut self, image: &mut LinearImage) {
        use rayon::prelude::*;
        if let Some(matrix) = self.matrix_pending.take() {
            image.pixels.par_iter_mut().for_each(|px| *px = matrix(*px));
        }
    }

    pub(crate) fn covers(
        &mut self,
        row: &str,
        image: &mut LinearImage,
        timings: &mut Vec<(&'static str, u128)>,
    ) -> bool {
        // A row the planner neither carries in a run nor breaks on is the
        // identity by its contract: nothing runs, and the host frame need not
        // be brought up to date for it. A canvas the planner did not walk has
        // no such contract: its rows run on the CPU.
        if let Some(chains) = self.chains.as_ref()
            && chains.rows_planned
            && let Some((kind, _)) = chain_row(row)
            && !chains.tail.plans(kind)
            && !chains.breaks_before.contains(&row)
        {
            return true;
        }
        // The device frame stands in for the host one only while it is parked
        // and no break releases it; past the chain's first run the host has
        // been read back.
        if !self.device_frame_stands_in
            || self.chains.as_ref().is_none_or(|chains| {
                chains.breaks_before.contains(&row) || !chains.tail.holds_resident()
            })
        {
            self.settle_host(image);
        }
        self.release_at_break(row);
        let covered = self.advance_tail(row, image, timings);
        if covered {
            self.matrix_pending = None;
        } else {
            self.settle_host(image);
        }
        covered
    }

    fn advance_tail(
        &mut self,
        row: &str,
        image: &mut LinearImage,
        timings: &mut Vec<(&'static str, u128)>,
    ) -> bool {
        let Some(chains) = self.chains.as_mut() else {
            return false;
        };
        let Some((kind, timing_row)) = chain_row(row) else {
            return false;
        };
        let starts_run = chains.tail.starts_run(kind);
        let started = std::time::Instant::now();
        let mut covered = chains.tail.advance(kind, image);
        // The device refused the run whole for memory: it runs again in bands
        // on its input, the host frame with the stage's colour matrix.
        if starts_run && !covered && chains.tail.refused() {
            if let Some(matrix) = self.matrix_pending.take() {
                use rayon::prelude::*;
                image.pixels.par_iter_mut().for_each(|px| *px = matrix(*px));
            }
            chains.tail.settle_host(image);
            covered = chains.tail.retry_refused(kind, image);
        }
        timings.push((timing_row, started.elapsed().as_micros()));
        crate::phase_marks::mark(timing_row);
        if starts_run && !covered {
            chains.tail.release_resident();
        }
        covered
    }

    pub(crate) fn release_resident(&mut self, image: &mut LinearImage) {
        debug_assert!(
            self.matrix_pending.is_none(),
            "the develop rows settle the host frame before the chain lets go of the device one"
        );
        if let Some(chains) = self.chains.as_mut() {
            chains.tail.settle_host(image);
            chains.tail.release_resident();
        }
    }

    /// Bring the image up to the last develop run's result before a CPU row
    /// that writes reads it.
    pub(crate) fn settle(&mut self, image: &mut LinearImage) {
        if let Some(chains) = self.chains.as_mut() {
            chains.tail.settle_host(image);
        }
    }

    /// The image the develop runs left is the frame: `false` = a deferred
    /// checkpoint was lost and the render must fail rather than encode it.
    pub(crate) fn host_intact(&self) -> bool {
        self.chains.as_ref().is_none_or(|chains| {
            !chains.tail.host_lost()
                && !chains
                    .display
                    .as_ref()
                    .is_some_and(crate::gpu::spatial::chain::PlannedChains::host_lost)
        })
    }

    /// Plan the display tail and run it resident, starting at its first real op
    /// (with neutral tone levers, the chroma map or the CAM ODT). `true` means
    /// the run covered its span: every CPU row it stands for (tone levers,
    /// chroma map, CAM ODT, curves, look LUTs) is covered or an exact no-op.
    #[allow(clippy::too_many_arguments)] // the whole display seam, resolved at one point
    pub(crate) fn display_run(
        &mut self,
        image: &mut LinearImage,
        params: crate::gpu::spatial::tone_log_gpu::ToneLogParams,
        curve: &crate::operators::colour::tone_curve_lut::UnifiedToneCurve,
        chroma_scale: crate::operators::colour::chroma_lever::ChromaScaleParams,
        tables: &crate::operators::curve::DisplayCurveTables,
        post_luts: &[crate::PostLut],
        odt: crate::color::OutputProfile,
        local_curves: Option<&crate::operators::curve::local::Stack>,
    ) -> bool {
        use crate::gpu::spatial::chain::{PlannedChains, ResidentLifetime, plan_display_tail};

        self.settle_host(image);
        let Some(chains) = self.chains.as_mut() else {
            return false;
        };
        let run = plan_display_tail(
            params,
            curve,
            chroma_scale,
            tables,
            post_luts,
            odt,
            local_curves,
        );
        // A frame still parked by the last develop run holds the host pixels:
        // every row that writes in between releases it at its break, and the
        // run read its result back. The display run starts on it instead of
        // uploading the host frame again.
        let parked = chains.tail.take_resident();
        let Some(first) = run.kinds().first().copied() else {
            chains.tail.settle_host(image);
            return false;
        };
        // A deferred checkpoint leaves the image at the extent of an earlier
        // run: the display run reads the parked frame and writes the image
        // whole. Without a parked frame it reads the image.
        if parked.is_none() {
            chains.tail.settle_host(image);
        } else if let Some((width, height)) = chains.tail.host_extent() {
            image.width = width;
            image.height = height;
            image
                .pixels
                .resize((width as usize) * (height as usize), [0.0; 3]);
        }
        // The photo's grant moves to the display seam with the frame it covers.
        let mut display = PlannedChains::new(vec![run], ResidentLifetime::Run);
        if let Some(residency) = chains.tail.take_residency() {
            display.attach_residency(residency);
        }
        if let Some(frame) = parked {
            display.adopt_resident(frame);
            display.adopt_host_from(&mut chains.tail);
        }
        let covered = display.advance(first, image);
        if covered {
            // A banded display run splits off an unbandable seam (such as
            // LocalCurves) into subsequent runs; advance them in order and
            // stop on the first refusal so CPU recovery keeps pipeline order.
            while let Some(next) = display.next_pending_start() {
                if !display.advance(next, image) {
                    break;
                }
            }
            // The image is the display run's result now, past the checkpoint.
            display.discard_host();
            chains.tail.discard_host();
        } else {
            display.settle_host(image);
            chains.tail.settle_host(image);
        }
        chains.display = Some(display);
        covered
    }

    /// Which rows of the display seam the run already applied, for
    /// `apply_display_referred_seam`, whose CPU arm would otherwise apply them
    /// twice.
    ///
    /// The curve stack answers as one row, as the planner treats it: a run that
    /// carries any of the three carries every non-identity one.
    pub(crate) fn display_seam_covered(&self) -> crate::pipeline::DisplaySeamCovered {
        let Some(display) = self
            .chains
            .as_ref()
            .and_then(|chains| chains.display.as_ref())
        else {
            return crate::pipeline::DisplaySeamCovered::default();
        };
        crate::pipeline::DisplaySeamCovered {
            curves: display.done(ChainOpKind::ProfileCurve)
                || display.done(ChainOpKind::ToneCurve)
                || display.done(ChainOpKind::PointCurves),
            post_luts: display.done(ChainOpKind::PostLut),
            local_curves: display.done(ChainOpKind::LocalCurves),
        }
    }

    pub(crate) fn cam_odt(
        &mut self,
        image: &mut LinearImage,
        curve: &crate::operators::colour::tone_curve_lut::UnifiedToneCurve,
        chroma_scales: Option<&[f32]>,
        odt: crate::color::OutputProfile,
    ) -> bool {
        self.settle_host(image);
        let Some(chains) = self.chains.as_mut() else {
            return false;
        };
        chains.tail.settle_host(image);
        chains.tail.release_resident();
        if chains
            .display
            .as_ref()
            .is_some_and(|display| display.done(ChainOpKind::CamOdt))
        {
            return true;
        }
        let (covered, timings, _) =
            crate::gpu::spatial::chain::try_apply_cam_odt(image, curve, chroma_scales, odt);
        if covered {
            chains.cam_odt.accumulate(timings);
        }
        covered
    }

    /// Add the transport/execution split of the runs that ran to the export's
    /// per-operator breakdown, showing how much GPU time was the bus.
    pub(crate) fn fold_timings(&self, timings: &mut Vec<(&'static str, u128)>) {
        let Some(chains) = self.chains.as_ref() else {
            return;
        };
        if !chains.p0_timing.is_zero() {
            timings.push(("highlights_p0_gpu", chains.p0_timing.as_micros()));
        }
        if !chains.resize_timing.is_zero() {
            timings.push(("resize_gpu", chains.resize_timing.as_micros()));
        }
        let mut split = chains.tail.timings();
        if let Some(display) = chains.display.as_ref() {
            split.accumulate(display.timings());
        }
        split.accumulate(chains.cam_odt);
        split.fold_into(timings);
    }

    pub(crate) fn develop_chain_gpu_executed(&self) -> bool {
        self.chains
            .as_ref()
            .is_some_and(|chains| !chains.tail.timings().is_zero())
    }
}

#[cfg(feature = "gpu")]
pub(crate) fn chain_row(row: &str) -> Option<(ChainOpKind, &'static str)> {
    match row {
        "demosaic_sharpen" => Some((ChainOpKind::DemosaicSharpen, "demosaic_sharpen_gpu")),
        "masks" => Some((ChainOpKind::Masks, "masks_gpu")),
        "capture_sharpen_early" | "capture_sharpen_late" => {
            Some((ChainOpKind::CaptureSharpen, "capture_sharpen_gpu"))
        }
        "noise_reduction" => Some((ChainOpKind::Nr, "noise_reduction_gpu")),
        "lens_profile" => Some((ChainOpKind::LensProfile, "lens_profile_gpu")),
        "lens_manual_vignette" => {
            Some((ChainOpKind::LensManualVignette, "lens_manual_vignette_gpu"))
        }
        "lens_distortion_ca" => Some((ChainOpKind::LensCa, "lens_distortion_ca_gpu")),
        "film_negative" => Some((ChainOpKind::FilmNegative, "film_negative_gpu")),
        "white_balance" => Some((ChainOpKind::WhiteBalance, "white_balance_gpu")),
        "camera_profile_baseline" => Some((ChainOpKind::CameraProfile, "camera_profile_gpu")),
        "starved_chroma" => Some((ChainOpKind::StarvedChroma, "starved_chroma_gpu")),
        "defringe" => Some((ChainOpKind::Defringe, "defringe_gpu")),
        "lc_texture_clarity" => Some((ChainOpKind::Clarity, "lc_texture_clarity_gpu")),
        "lc_dehaze" => Some((ChainOpKind::Dehaze, "lc_dehaze_gpu")),
        "contrast_eq" => Some((ChainOpKind::ContrastEqualizer, "contrast_eq_gpu")),
        "spot_retouch" => Some((ChainOpKind::Retouch, "spot_retouch_gpu")),
        "camera_profile_lightness" => Some((
            ChainOpKind::ProfileLightness,
            "camera_profile_lightness_gpu",
        )),
        "vibrance_sat" => Some((ChainOpKind::VibranceSaturation, "vibrance_sat_gpu")),
        "hsl" => Some((ChainOpKind::Hsl, "hsl_gpu")),
        "calibration" => Some((ChainOpKind::Calibration, "calibration_gpu")),
        "colorist" => Some((ChainOpKind::Colorist, "colorist_gpu")),
        "color_grading" => Some((ChainOpKind::ColorGrading, "color_grading_gpu")),
        "point_color" => Some((ChainOpKind::PointColor, "point_color_gpu")),
        "film_sim" => Some((ChainOpKind::FilmSimulation, "film_sim_gpu")),
        "soften" => Some((ChainOpKind::Soften, "soften_gpu")),
        "lens_blur" => Some((ChainOpKind::LensBlur, "lens_blur_gpu")),
        "bloom" => Some((ChainOpKind::Bloom, "bloom_gpu")),
        "halation" => Some((ChainOpKind::Halation, "halation_gpu")),
        "anamorphic" => Some((ChainOpKind::Anamorphic, "anamorphic_gpu")),
        "pro_mist" => Some((ChainOpKind::ProMist, "pro_mist_gpu")),
        "dark_orton" => Some((ChainOpKind::DarkOrton, "dark_orton_gpu")),
        "crisp" => Some((ChainOpKind::Crisp, "crisp_gpu")),
        "light_wrap" => Some((ChainOpKind::LightWrap, "light_wrap_gpu")),
        "grain" => Some((ChainOpKind::Grain, "grain_gpu")),
        "sharpening" => Some((ChainOpKind::Sharpen, "sharpening_gpu")),
        "orientation" => Some((ChainOpKind::Orientation, "orientation_gpu")),
        "transform" => Some((ChainOpKind::Transform, "transform_gpu")),
        "output_sharpen" => Some((ChainOpKind::OutputSharpen, "output_sharpen_gpu")),
        "vignette" => Some((ChainOpKind::Vignette, "vignette_gpu")),
        _ => None,
    }
}

#[cfg(not(feature = "gpu"))]
pub(crate) struct ExportChains;

#[cfg(not(feature = "gpu"))]
impl ExportChains {
    pub(crate) fn plan(
        _adj: &DevelopSettings,
        _ctx: &crate::op_table::OpCtx,
        _width: u32,
        _height: u32,
        _stage: ExportDemosaic,
    ) -> Self {
        Self
    }

    pub(crate) fn covers(
        &mut self,
        _row: &str,
        _image: &mut LinearImage,
        _timings: &mut Vec<(&'static str, u128)>,
    ) -> bool {
        false
    }

    pub(crate) fn release_resident(&mut self, _image: &mut LinearImage) {}

    pub(crate) fn settle(&mut self, _image: &mut LinearImage) {}

    pub(crate) fn host_intact(&self) -> bool {
        true
    }

    pub(crate) fn display_seam_covered(&self) -> crate::pipeline::DisplaySeamCovered {
        crate::pipeline::DisplaySeamCovered::default()
    }

    pub(crate) fn cam_odt(
        &mut self,
        _image: &mut LinearImage,
        _curve: &crate::operators::colour::tone_curve_lut::UnifiedToneCurve,
        _chroma_scales: Option<&[f32]>,
        _odt: crate::color::OutputProfile,
    ) -> bool {
        false
    }

    pub(crate) fn fold_timings(&self, _timings: &mut Vec<(&'static str, u128)>) {}

    pub(crate) fn develop_chain_gpu_executed(&self) -> bool {
        false
    }
}

#[cfg(all(test, feature = "gpu"))]
#[path = "export_chain_tests.rs"]
mod tests;
