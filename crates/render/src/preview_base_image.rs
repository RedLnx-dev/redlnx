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

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

#[cfg(feature = "gpu")]
use redlnx_core::RawLinearFrame;

#[cfg(feature = "gpu")]
use super::highlights;
use super::{PreviewCheckpoint, detail};
#[cfg(feature = "gpu")]
use crate::gpu::spatial::starved_chroma_gpu::Threshold as StarvedThreshold;
#[cfg(feature = "gpu")]
use crate::operators::demosaic;
use crate::operators::geometry::upright::UprightSolution;
use crate::pipeline::LinearImage;
use crate::{RenderError, Result};

/// Immutable preview pixels. Dimensions never materialize the host side;
/// consumers which need pixels explicitly cross that fallible boundary.
#[derive(Clone)]
pub struct PreviewBaseImage {
    pub width: u32,
    pub height: u32,
    pixels: Arc<BasePixels>,
}

struct BasePixels {
    host: OnceLock<Arc<LinearImage>>,
    checkpoint: Mutex<Option<PreviewCheckpoint>>,
    recovery: Option<Recovery>,
    admission: OnceLock<Option<detail::starved_chroma::Admission>>,
    /// Starved chroma's shrink thresholds measured on these pixels, each with
    /// the input it was measured for
    /// (`param_hash::starved_chroma_input_params_hash`).
    #[cfg(feature = "gpu")]
    starved_threshold: Mutex<StarvedThresholds>,
    /// The last automatic Upright answer on these pixels, with its
    /// `upright::analysis_key`; `None` inside = nothing to straighten.
    upright: Mutex<Option<(u64, Option<UprightSolution>)>>,
}

/// The whole frame's threshold, and the one the first region of an input
/// measured on its own pixels while the whole frame had none: every later
/// region of that input takes it, so its pans agree with each other.
#[cfg(feature = "gpu")]
#[derive(Default)]
struct StarvedThresholds {
    whole: Option<(u64, StarvedThreshold)>,
    region: Option<(u64, StarvedThreshold)>,
}

enum Recovery {
    #[cfg(feature = "gpu")]
    Raw(RawRecovery),
    #[cfg(feature = "gpu")]
    Camera {
        frame: RawLinearFrame,
        image: Arc<LinearImage>,
        max_dimension: Option<u32>,
    },
    Resize {
        source: PreviewBaseImage,
        max_dimension: u32,
    },
}

#[cfg(feature = "gpu")]
pub(super) struct RawRecovery {
    pub frame: RawLinearFrame,
    pub hl_recon_mode: highlights::HlReconMode,
    pub rebuild_highlights: bool,
    pub raw_ca: bool,
    pub hotpixels_before_highlights: bool,
    pub max_dimension: Option<u32>,
    /// The device stage's intent: a fast preview recovers through the same
    /// reduced kernel, DNG list-3 subset and bridge clip-to-white.
    pub demosaic_intent: demosaic::DemosaicIntent,
    /// TreeNet's camera RGB the device stage blended over the demosaic.
    #[cfg(feature = "ai-denoise")]
    pub model_rgb: Option<std::sync::Arc<crate::cfa_denoise::ModelRgb>>,
}

impl std::fmt::Debug for PreviewBaseImage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreviewBaseImage")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("resident_bytes", &self.resident_bytes())
            .finish()
    }
}

impl From<LinearImage> for PreviewBaseImage {
    fn from(image: LinearImage) -> Self {
        let (width, height) = (image.width, image.height);
        let host = Arc::new(image);
        Self {
            width,
            height,
            pixels: Arc::new(BasePixels {
                host: OnceLock::from(Arc::clone(&host)),
                checkpoint: Mutex::new(Some(PreviewCheckpoint::from_shared_host(host))),
                recovery: None,
                admission: OnceLock::new(),
                #[cfg(feature = "gpu")]
                starved_threshold: Mutex::default(),
                upright: Mutex::new(None),
            }),
        }
    }
}

impl PreviewBaseImage {
    #[cfg(feature = "gpu")]
    pub(super) fn from_camera(
        checkpoint: PreviewCheckpoint,
        frame: RawLinearFrame,
        image: LinearImage,
        max_dimension: Option<u32>,
    ) -> Self {
        let (width, height) = checkpoint.dimensions();
        Self {
            width,
            height,
            pixels: Arc::new(BasePixels {
                host: OnceLock::new(),
                checkpoint: Mutex::new(Some(checkpoint)),
                recovery: Some(Recovery::Camera {
                    frame,
                    image: Arc::new(image),
                    max_dimension,
                }),
                admission: OnceLock::new(),
                starved_threshold: Mutex::default(),
                upright: Mutex::new(None),
            }),
        }
    }
    #[cfg(feature = "gpu")]
    pub(super) fn from_device(checkpoint: PreviewCheckpoint, recovery: RawRecovery) -> Self {
        let (width, height) = checkpoint.dimensions();
        Self {
            width,
            height,
            pixels: Arc::new(BasePixels {
                host: OnceLock::new(),
                checkpoint: Mutex::new(Some(checkpoint)),
                recovery: Some(Recovery::Raw(recovery)),
                admission: OnceLock::new(),
                starved_threshold: Mutex::default(),
                upright: Mutex::new(None),
            }),
        }
    }

    pub fn read_host(&self) -> Result<Arc<LinearImage>> {
        if let Some(host) = self.pixels.host.get() {
            return Ok(Arc::clone(host));
        }
        let checkpoint = self.checkpoint()?;
        let host = match checkpoint.read_host() {
            Some(host) => host,
            None => {
                tracing::warn!(
                    "preview base device lost during readback; reconstructing its pixels"
                );
                Arc::new(self.recover_host()?)
            }
        };
        Ok(Arc::clone(self.pixels.host.get_or_init(|| host)))
    }

    pub fn to_host(&self) -> Result<LinearImage> {
        self.read_host().map(|image| (*image).clone())
    }

    /// The pixels fitted inside `max_dim`, owned: a larger device frame is
    /// resized and read back at that size. Unlike [`Self::read_host`], no host
    /// copy is kept.
    pub fn read_host_fitted(&self, max_dim: u32) -> Result<LinearImage> {
        let fits = crate::pipeline::resize_dimensions(self.width, self.height, max_dim).is_none();
        if fits && let Some(host) = self.pixels.host.get() {
            return Ok(LinearImage::clone(host));
        }
        let checkpoint = self.checkpoint()?;
        let read = if fits {
            checkpoint.to_host()
        } else {
            checkpoint.read_host_fitted(max_dim)
        };
        if let Some(image) = read {
            return Ok(image);
        }
        let host = self.read_host()?;
        Ok(if fits {
            LinearImage::clone(&host)
        } else {
            crate::pipeline::resized_max_dim(&host, max_dim)
        })
    }

    /// [`Self::read_host_fitted`] with a model input's lens correction run on
    /// the device first (`gpu::spatial::ops::lens`). `Ok(None)` when the pixels
    /// are not device-only or the device cannot take the step: the caller
    /// corrects the host read. `should_abort` ends the wait for device room.
    pub fn read_fitted_lens_corrected(
        &self,
        max_dim: u32,
        lens_profile: Option<&crate::operators::geometry::lens::ResolvedLensCorrection>,
        lens_corrections: &redlnx_common::LensCorrections,
        should_abort: impl Fn() -> bool,
    ) -> Result<Option<LinearImage>> {
        #[cfg(feature = "gpu")]
        if self.pixels.host.get().is_none() {
            let started = std::time::Instant::now();
            let read =
                self.checkpoint()?
                    .read_device_fitted_with(max_dim, should_abort, |ctx, frame| {
                        crate::gpu::spatial::lens_gpu::apply_input_resident(
                            ctx,
                            frame,
                            lens_profile,
                            lens_corrections,
                        )
                    });
            if let Some(image) = &read {
                redlnx_common::trace_event!(
                    "model_input_fitted",
                    "width={} height={} profile={} elapsed_ms={}",
                    image.width,
                    image.height,
                    lens_profile.is_some(),
                    started.elapsed().as_millis() as u64
                );
            }
            return Ok(read);
        }
        #[cfg(not(feature = "gpu"))]
        let _ = (max_dim, lens_profile, lens_corrections, should_abort);
        Ok(None)
    }

    /// Real allocations only; reading the budget cannot trigger a readback.
    /// Derived tiers retain their source for eviction recovery, so include it.
    pub fn resident_bytes(&self) -> usize {
        self.bytes_beside(None)
    }

    /// The bytes this image adds beside `counted`, which the caller already
    /// counts: none for the same pixels, and a tier derived from `counted`
    /// keeps it as its retained source without adding it again.
    pub fn resident_bytes_beside(&self, counted: &Self) -> usize {
        if Arc::ptr_eq(&self.pixels, &counted.pixels) {
            return 0;
        }
        self.bytes_beside(Some(counted))
    }

    fn bytes_beside(&self, counted: Option<&Self>) -> usize {
        let host = self
            .pixels
            .host
            .get()
            .map_or(0, |image| std::mem::size_of_val(image.pixels.as_slice()));
        let device = self
            .pixels
            .checkpoint
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or(0, PreviewCheckpoint::device_bytes);
        let retained = match &self.pixels.recovery {
            Some(Recovery::Resize { source, .. })
                if counted.is_some_and(|counted| Arc::ptr_eq(&counted.pixels, &source.pixels)) =>
            {
                0
            }
            Some(Recovery::Resize { source, .. }) => source.bytes_beside(counted),
            #[cfg(feature = "gpu")]
            Some(Recovery::Camera { image, .. }) => std::mem::size_of_val(image.pixels.as_slice()),
            #[cfg(feature = "gpu")]
            Some(Recovery::Raw(recovery)) => std::mem::size_of_val(recovery.frame.data()),
            _ => 0,
        };
        host.saturating_add(device).saturating_add(retained)
    }

    pub(super) fn resized(&self, max_dimension: u32) -> Self {
        let Some((width, height)) =
            crate::pipeline::resize_dimensions(self.width, self.height, max_dimension)
        else {
            return self.clone();
        };
        Self {
            width,
            height,
            pixels: Arc::new(BasePixels {
                host: OnceLock::new(),
                checkpoint: Mutex::new(None),
                recovery: Some(Recovery::Resize {
                    source: self.clone(),
                    max_dimension,
                }),
                admission: OnceLock::new(),
                #[cfg(feature = "gpu")]
                starved_threshold: Mutex::default(),
                upright: Mutex::new(None),
            }),
        }
    }

    pub(super) fn checkpoint(&self) -> Result<PreviewCheckpoint> {
        let mut cached = self
            .pixels
            .checkpoint
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(checkpoint) = cached.as_ref().filter(|value| value.is_available()) {
            return Ok(checkpoint.clone());
        }
        if let Some(host) = self.pixels.host.get() {
            let checkpoint = PreviewCheckpoint::from_shared_host(Arc::clone(host));
            *cached = Some(checkpoint.clone());
            return Ok(checkpoint);
        }
        #[cfg(feature = "gpu")]
        if let Some(Recovery::Resize {
            source,
            max_dimension,
        }) = &self.pixels.recovery
            && let Some(ctx) = crate::gpu::context::current()
        {
            let result = (|| -> std::result::Result<_, String> {
                let source = source.checkpoint().map_err(|error| error.to_string())?;
                let (width, height) = source.dimensions();
                let bytes = redlnx_common::resource_budget::need::bytes(
                    redlnx_common::resource_budget::need::CHAIN,
                    width,
                    height,
                );
                let _residency = crate::gpu::export_admission::enter(
                    bytes,
                    crate::gpu::export_admission::interactive_part(bytes),
                    || false,
                )
                .ok_or_else(|| "derived base device admission refused".to_string())?;
                let frame = match source
                    .with_device(|frame| frame.copy_checked(&ctx, frame.width, frame.height))
                    .transpose()?
                {
                    Some(frame) => frame,
                    None => crate::gpu::spatial::GpuImage::upload(
                        &ctx,
                        source
                            .host()
                            .ok_or_else(|| "derived source was revoked".to_string())?,
                    )?,
                };
                let (frame, _) = crate::gpu::spatial::resample_gpu::resize_resident(
                    &ctx,
                    frame,
                    *max_dimension,
                )?;
                let slot = Arc::new(crate::gpu::context::ResidentSlot::new());
                slot.park(frame);
                Ok(PreviewCheckpoint::device_only(
                    slot,
                    self.width,
                    self.height,
                ))
            })();
            match result {
                Ok(checkpoint) => {
                    *cached = Some(checkpoint.clone());
                    return Ok(checkpoint);
                }
                Err(error) => {
                    tracing::warn!(%error, "GPU derived base failed; recovering from source")
                }
            }
        }
        let host = Arc::new(self.recover_host()?);
        let host = Arc::clone(self.pixels.host.get_or_init(|| host));
        let checkpoint = PreviewCheckpoint::from_shared_host(host);
        *cached = Some(checkpoint.clone());
        Ok(checkpoint)
    }

    fn recover_host(&self) -> Result<LinearImage> {
        match &self.pixels.recovery {
            #[cfg(feature = "gpu")]
            Some(Recovery::Raw(recovery)) => recovery.prepare(),
            #[cfg(feature = "gpu")]
            Some(Recovery::Camera {
                frame,
                image,
                max_dimension,
            }) => {
                let mut image = (**image).clone();
                demosaic::apply_colour_matrix(frame, &mut image)?;
                if let Some(target) = max_dimension {
                    crate::pipeline::resize_max_dim(&mut image, *target);
                }
                Ok(image)
            }
            Some(Recovery::Resize {
                source,
                max_dimension,
            }) => {
                let source = source.read_host()?;
                Ok(crate::pipeline::resized_max_dim(&source, *max_dimension))
            }
            None => Err(RenderError::Pipeline(
                "preview base has no recoverable pixels".to_string(),
            )),
        }
    }

    /// The starved-chroma admission of these pixels, once: on the device when
    /// it holds them, where it is submitted and never waited for; probed on
    /// the host otherwise. `Ready(None)` = the row is a no-op.
    pub(super) fn starved_chroma_admission(
        &self,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Result<detail::starved_chroma::PlanProbe<Option<detail::starved_chroma::Admission>>> {
        use detail::starved_chroma::{Admission, PlanProbe};
        if should_abort() {
            return Ok(PlanProbe::Aborted);
        }
        if let Some(admission) = self.pixels.admission.get() {
            return Ok(PlanProbe::Ready(admission.clone()));
        }
        #[cfg(feature = "gpu")]
        let checkpoint = self.checkpoint()?;
        #[cfg(feature = "gpu")]
        if let Some(ctx) = crate::gpu::context::current()
            && let Some(result) = checkpoint.with_device(|frame| {
                crate::gpu::spatial::starved_chroma_gpu::admit_resident(&ctx, frame)
            })
        {
            match result {
                Ok(stats) => {
                    let admission = self
                        .pixels
                        .admission
                        .get_or_init(|| Some(Admission::Device(stats)));
                    return Ok(PlanProbe::Ready(admission.clone()));
                }
                Err(error) => {
                    tracing::warn!(%error, "GPU base admission failed; recovering host probe")
                }
            }
        }
        let host = self.read_host()?;
        Ok(
            match detail::starved_chroma::plan_cancellable(&host, should_abort) {
                PlanProbe::Ready(plan) => {
                    let admission = self
                        .pixels
                        .admission
                        .get_or_init(|| plan.map(Admission::Host));
                    PlanProbe::Ready(admission.clone())
                }
                PlanProbe::Aborted => PlanProbe::Aborted,
            },
        )
    }

    /// Starved chroma's shrink threshold kept on these pixels for the input
    /// keyed `input`, what a region of them takes: the whole frame's, else the
    /// first region's.
    #[cfg(feature = "gpu")]
    pub(super) fn starved_threshold(&self, input: u64) -> Option<StarvedThreshold> {
        let kept = self
            .pixels
            .starved_threshold
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        [&kept.whole, &kept.region]
            .into_iter()
            .flatten()
            .find_map(|(key, threshold)| (*key == input).then(|| threshold.clone()))
    }

    /// Keep a threshold measured for the input keyed `input`: the whole
    /// frame's replaces any kept, a region's is kept only as the first of its
    /// input.
    #[cfg(feature = "gpu")]
    pub(super) fn keep_starved_threshold(
        &self,
        input: u64,
        threshold: StarvedThreshold,
        whole_frame: bool,
    ) {
        let mut kept = self
            .pixels
            .starved_threshold
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if whole_frame {
            kept.whole = Some((input, threshold));
        } else if kept.region.as_ref().is_none_or(|(key, _)| *key != input) {
            kept.region = Some((input, threshold));
        }
    }

    /// The automatic Upright answer keyed `key` on these pixels, from
    /// `analyse` only when the key changed. A derived tier asks the base it
    /// was cut from, so a drag tier and its base show one geometry.
    pub(super) fn upright_answer(
        &self,
        key: u64,
        analyse: impl FnOnce(&Self) -> Result<Option<UprightSolution>>,
    ) -> Result<Option<UprightSolution>> {
        if let Some(Recovery::Resize { source, .. }) = &self.pixels.recovery {
            return source.upright_answer(key, analyse);
        }
        let mut kept = self
            .pixels
            .upright
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((kept_key, answer)) = *kept
            && kept_key == key
        {
            return Ok(answer);
        }
        let answer = analyse(self)?;
        *kept = Some((key, answer));
        Ok(answer)
    }
}

#[cfg(feature = "gpu")]
impl RawRecovery {
    fn prepare(&self) -> Result<LinearImage> {
        let mut raw = std::borrow::Cow::Borrowed(&self.frame);
        if self.hotpixels_before_highlights {
            crate::operators::apply_hotpixels_copy_on_write(&mut raw);
        }
        let outcome = if self.rebuild_highlights {
            highlights::apply_with_outcome(raw.to_mut(), self.hl_recon_mode)
        } else {
            highlights::HighlightOutcome::UNCHANGED
        };
        if self.raw_ca {
            let mut adjustments = redlnx_common::DevelopSettings::default();
            adjustments
                .lens_corrections
                .chromatic_aberration
                .remove_chromatic_aberration = true;
            crate::op_table::run_raw_pre_demosaic(raw.to_mut(), &adjustments);
            crate::operators::apply_hotpixels_copy_on_write(&mut raw);
        }
        let preview_quality = self.demosaic_intent == demosaic::DemosaicIntent::FastPreview;
        let mut image =
            demosaic::demosaic_to_camera_linear(&raw, self.demosaic_intent, self.max_dimension)?;
        if outcome.headroom > 1.0 {
            for pixel in &mut image.pixels {
                for value in pixel {
                    *value *= outcome.headroom;
                }
            }
        }
        #[cfg(feature = "ai-denoise")]
        if let Some(rgb) = &self.model_rgb {
            crate::cfa_denoise::blend_model_rgb(&mut image, rgb)
                .map_err(crate::RenderError::AiDenoise)?;
        }
        crate::operators::pipeline_core::dng_opcode::apply_stage3(
            &mut image,
            &raw,
            preview_quality,
        );
        if preview_quality && !raw.is_rendered_source() {
            highlights::bridge_clip_to_white(&mut image.pixels, raw.wb_coeffs());
        }
        demosaic::apply_colour_matrix(&raw, &mut image)?;
        if let Some(max_dimension) = self.max_dimension {
            crate::pipeline::resize_max_dim(&mut image, max_dimension);
        }
        Ok(image)
    }
}
