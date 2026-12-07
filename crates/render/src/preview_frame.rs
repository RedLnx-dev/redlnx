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
// The frame a preview cut works on and the checkpoint it leaves behind.
//
// Pixels live where the last operator left them: a device run leaves its frame
// on the device; a CPU row asks for host pixels and only then pays the readback
// (or, from a shared host checkpoint, the copy). A checkpoint is never written
// in place: a cut starting from it copies what it writes, on the side it
// writes on.
//
// The preview base (host) and the edit are the authority; a checkpoint is
// recomputable cache. An external-compute pause can revoke a device frame
// parked between two leases, so a device-only frame lost before its host copy
// exists is reported as lost, never replaced, and the caller re-runs from the
// base.

use std::sync::Arc;

use crate::pipeline::LinearImage;

#[cfg(feature = "gpu")]
use crate::gpu::{
    context::{GpuContext, ResidentSlot},
    spatial::GpuImage,
};

/// How long a device step before a readback waits for device room before the
/// read goes through the host.
#[cfg(feature = "gpu")]
const DEVICE_STEP_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How a cut ended: its result, a newer request superseding it, or the loss of
/// a device-only frame that had no host copy yet (the caller re-runs from the
/// base, whose authority is intact).
pub enum CutOutcome<T> {
    Ready(T),
    Superseded,
    DeviceLost,
}

impl<T> CutOutcome<T> {
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> CutOutcome<U> {
        match self {
            Self::Ready(value) => CutOutcome::Ready(f(value)),
            Self::Superseded => CutOutcome::Superseded,
            Self::DeviceLost => CutOutcome::DeviceLost,
        }
    }
}

/// A develop checkpoint as the session cache and the next cut hold it: host
/// pixels, a device frame, or both, never written in place. A device-only
/// checkpoint is revocable cache; [`Self::is_available`] turns a revoked one
/// into a miss, recomputed from the base.
#[derive(Clone)]
pub struct PreviewCheckpoint {
    width: u32,
    height: u32,
    host: Option<Arc<LinearImage>>,
    #[cfg(feature = "gpu")]
    device: Option<Arc<ResidentSlot<GpuImage>>>,
    /// The haze-removal ambient a spatial checkpoint's run measured on its whole
    /// dehaze input, keyed by [`crate::param_hash::dehaze_input_params_hash`]:
    /// a region with the same input takes it instead of measuring its own.
    dehaze_ambient: Option<(u64, crate::operators::basic::dehaze::DehazeAmbient)>,
    /// The local tone statistics a tonescale checkpoint's mask row measured on
    /// its whole canvas: a region of the same edit at a higher tier maps them.
    #[cfg(feature = "gpu")]
    mask_tone: Option<Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>>,
}

impl PreviewCheckpoint {
    pub fn from_host(image: LinearImage) -> Self {
        Self::from_shared_host(Arc::new(image))
    }

    pub fn from_shared_host(image: Arc<LinearImage>) -> Self {
        Self {
            width: image.width,
            height: image.height,
            host: Some(image),
            #[cfg(feature = "gpu")]
            device: None,
            dehaze_ambient: None,
            #[cfg(feature = "gpu")]
            mask_tone: None,
        }
    }

    /// This checkpoint carrying the local tone statistics its mask row kept.
    #[cfg(feature = "gpu")]
    pub(crate) fn with_mask_tone(
        mut self,
        capture: Option<Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>>,
    ) -> Self {
        self.mask_tone = capture;
        self
    }

    #[cfg(feature = "gpu")]
    pub fn mask_tone(&self) -> Option<&Arc<crate::gpu::spatial::ops::masks::MaskToneCapture>> {
        self.mask_tone.as_ref()
    }

    /// The host side as a shared handle, without a copy.
    pub fn shared_host(&self) -> Option<&Arc<LinearImage>> {
        self.host.as_ref()
    }

    /// A checkpoint only the device holds, sharing `slot` with its twin.
    #[cfg(feature = "gpu")]
    pub(crate) fn device_only(slot: Arc<ResidentSlot<GpuImage>>, width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            host: None,
            device: Some(slot),
            dehaze_ambient: None,
            mask_tone: None,
        }
    }

    /// This checkpoint carrying the ambient its run measured on the dehaze
    /// input keyed by `input_hash`.
    pub(crate) fn with_dehaze_ambient(
        mut self,
        input_hash: u64,
        ambient: Option<crate::operators::basic::dehaze::DehazeAmbient>,
    ) -> Self {
        self.dehaze_ambient = ambient.map(|ambient| (input_hash, ambient));
        self
    }

    /// The ambient measured on a dehaze input keyed by `input_hash`, if this
    /// checkpoint's run measured it on that input.
    pub fn dehaze_ambient_for(
        &self,
        input_hash: u64,
    ) -> Option<crate::operators::basic::dehaze::DehazeAmbient> {
        self.dehaze_ambient
            .filter(|(hash, _)| *hash == input_hash)
            .map(|(_, ambient)| ambient)
    }

    /// Whether this checkpoint's run measured a haze ambient, on any input.
    pub fn has_dehaze_ambient(&self) -> bool {
        self.dehaze_ambient.is_some()
    }

    /// This checkpoint with `slot` as its device side too (a twin of the same
    /// pixels): the display tail reads it, a revocation leaves the host side.
    #[cfg(feature = "gpu")]
    pub(crate) fn with_device_slot(mut self, slot: Option<&Arc<ResidentSlot<GpuImage>>>) -> Self {
        self.device = slot.map(Arc::clone);
        self
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn with_device<R>(&self, read: impl FnOnce(&GpuImage) -> R) -> Option<R> {
        self.device.as_ref()?.map(read)
    }

    /// The host pixels when the checkpoint has them; a device-only checkpoint
    /// answers `None` and [`Self::to_host`] reads it back.
    pub fn host(&self) -> Option<&LinearImage> {
        self.host.as_deref()
    }

    /// Whether the pixels still exist on either side. A device-only checkpoint
    /// whose frame an external-compute pause revoked does not.
    pub fn is_available(&self) -> bool {
        if self.host.is_some() {
            return true;
        }
        #[cfg(feature = "gpu")]
        if let Some(slot) = &self.device {
            return slot.map(|_| ()).is_some();
        }
        false
    }

    pub fn host_bytes(&self) -> usize {
        self.host
            .as_deref()
            .map_or(0, |image| std::mem::size_of_val(image.pixels.as_slice()))
    }

    pub fn device_bytes(&self) -> usize {
        #[cfg(feature = "gpu")]
        if let Some(slot) = &self.device {
            return slot
                .map(|frame| frame.buf.size() as usize)
                .unwrap_or_default();
        }
        0
    }

    /// Host and device bytes together: both count against the session budget.
    pub fn resident_bytes(&self) -> usize {
        self.host_bytes() + self.device_bytes()
    }

    /// The host pixels to read: the host side itself, or the device frame read
    /// back when there is none (no copy of an existing host side). `None` = the
    /// device frame was revoked or its readback failed.
    pub fn read_host(&self) -> Option<Arc<LinearImage>> {
        match &self.host {
            Some(host) => Some(Arc::clone(host)),
            None => self.to_host().map(Arc::new),
        }
    }

    /// The host pixels as an owned image: a copy of the host side, or the
    /// device frame read back when there is none. `None` = the device frame was
    /// revoked or its readback failed.
    pub fn to_host(&self) -> Option<LinearImage> {
        if let Some(host) = &self.host {
            return Some(LinearImage::clone(host));
        }
        #[cfg(feature = "gpu")]
        if let Some(slot) = &self.device {
            let ctx = crate::gpu::context::current()?;
            return slot
                .map(|frame| frame.download(&ctx))?
                .map_err(|error| tracing::warn!(%error, "GPU checkpoint readback failed"))
                .ok();
        }
        None
    }

    /// The pixels fitted inside `max_dim` on the host: the host side resized,
    /// or a device-only frame resized on the device and read back at that
    /// size, never whole. `None` = the device frame was revoked or its resize
    /// or readback failed.
    pub fn read_host_fitted(&self, max_dim: u32) -> Option<LinearImage> {
        if let Some(host) = &self.host {
            return Some(crate::pipeline::resized_max_dim(host, max_dim));
        }
        // The resize only reads the checkpoint's frame, so a second handle on
        // it serves without a copy.
        #[cfg(feature = "gpu")]
        if let Some(ctx) = crate::gpu::context::current()
            && let Some(frame) = self.with_device(GpuImage::share)
        {
            return crate::gpu::spatial::resample_gpu::resize_resident(&ctx, frame, max_dim)
                .and_then(|(fitted, _)| fitted.download(&ctx))
                .map_err(|error| tracing::warn!(%error, "GPU checkpoint fitted readback failed"))
                .ok();
        }
        None
    }

    /// [`Self::read_host_fitted`] of the device frame with `step` run on the
    /// fitted frame before the readback, inside the device admission of that
    /// frame and a step's scratch of its size. A fit that keeps the size
    /// steps a copy: the checkpoint is never written. `None` = no device
    /// frame, no room within [`DEVICE_STEP_WAIT`], the wait aborted, or the
    /// fit, the step or the readback failed; the caller reads the host side
    /// and steps there.
    #[cfg(feature = "gpu")]
    pub(crate) fn read_device_fitted_with(
        &self,
        max_dim: u32,
        should_abort: impl Fn() -> bool,
        step: impl FnOnce(&GpuContext, &GpuImage) -> Result<(), String>,
    ) -> Option<LinearImage> {
        use crate::gpu::export_admission;
        use redlnx_common::resource_budget::need;
        let frame = self.with_device(GpuImage::share)?;
        let fitted_size = crate::pipeline::resize_dimensions(frame.width, frame.height, max_dim);
        let (width, height) = fitted_size.unwrap_or((frame.width, frame.height));
        let bytes = need::bytes(2 * need::FRAME, width, height);
        let started = std::time::Instant::now();
        let _residency =
            export_admission::enter(bytes, export_admission::interactive_part(bytes), || {
                should_abort() || started.elapsed() > DEVICE_STEP_WAIT
            })?;
        let ctx = crate::gpu::context::current()?;
        let fitted = match fitted_size {
            Some(_) => crate::gpu::spatial::resample_gpu::resize_resident(&ctx, frame, max_dim)
                .map(|(fitted, _)| fitted),
            None => frame.copy_checked(&ctx, width, height),
        };
        fitted
            .and_then(|fitted| {
                step(&ctx, &fitted)?;
                fitted.download(&ctx)
            })
            .map_err(|error| tracing::warn!(%error, "GPU checkpoint stepped readback failed"))
            .ok()
    }

    /// A frame the device holds for `region` of this checkpoint, cut on the
    /// device. `None` = no device frame (the caller cuts the host side).
    #[cfg(feature = "gpu")]
    pub(crate) fn crop_on_device(
        &self,
        ctx: &GpuContext,
        region: crate::frame_context::FrameRegion,
    ) -> Option<GpuImage> {
        self.device
            .as_ref()?
            .map(|frame| frame.crop(ctx, region))?
            .map_err(|error| tracing::warn!(%error, "GPU checkpoint crop failed"))
            .ok()
    }

    /// Host bytes this checkpoint shares with `other`: a cut that wrote
    /// nothing hands its input on, so two checkpoints can hold one
    /// allocation, and a budget counts it once.
    pub fn shared_host_bytes(&self, other: &Self) -> usize {
        match (&self.host, &other.host) {
            (Some(mine), Some(theirs)) if Arc::ptr_eq(mine, theirs) => self.host_bytes(),
            _ => 0,
        }
    }
}

/// A canvas as the display-tail entry points read it: its extent always, its
/// host pixels only when the holder has them. A device-only checkpoint is a
/// canvas too — the device arms read its twin and never need the host side.
#[derive(Clone, Copy)]
pub enum CanvasRef<'a> {
    Host(&'a LinearImage),
    Checkpoint(&'a PreviewCheckpoint),
}

impl<'a> CanvasRef<'a> {
    pub fn extent(self) -> (u32, u32) {
        match self {
            Self::Host(image) => (image.width, image.height),
            Self::Checkpoint(checkpoint) => checkpoint.dimensions(),
        }
    }

    /// Host pixels without a readback; `None` for a device-only checkpoint.
    pub fn host(self) -> Option<&'a LinearImage> {
        match self {
            Self::Host(image) => Some(image),
            Self::Checkpoint(checkpoint) => checkpoint.host(),
        }
    }
}

impl<'a> From<&'a LinearImage> for CanvasRef<'a> {
    fn from(image: &'a LinearImage) -> Self {
        Self::Host(image)
    }
}

impl<'a> From<&'a PreviewCheckpoint> for CanvasRef<'a> {
    fn from(checkpoint: &'a PreviewCheckpoint) -> Self {
        Self::Checkpoint(checkpoint)
    }
}

enum Host {
    /// The device frame is newer: host pixels exist only after a readback.
    Stale,
    Shared(Arc<LinearImage>),
    Owned(LinearImage),
}

#[cfg(feature = "gpu")]
enum Device {
    Absent,
    /// A checkpoint's frame: read or copied, never written.
    Shared(Arc<ResidentSlot<GpuImage>>),
    /// This cut's own working frame, parked between leases.
    Owned(ResidentSlot<GpuImage>),
}

/// Where a device run's working frame came from, which decides what a failed
/// run leaves behind.
#[cfg(feature = "gpu")]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum WorkingSource {
    /// The cut's own device frame, consumed: a failure leaves no device copy.
    Owned,
    /// A device copy of a checkpoint frame: the checkpoint is untouched.
    Copied,
    /// Uploaded from the host side, which stays valid.
    Uploaded,
}

#[cfg(feature = "gpu")]
pub(crate) enum Working {
    Frame(GpuImage, WorkingSource),
    /// No device frame could be made; the host side is intact and the CPU row
    /// runs instead.
    Refused(String),
    /// Neither side holds the pixels any more.
    Lost,
}

/// The working frame of one preview cut. See the module header.
pub(crate) struct CutFrame {
    width: u32,
    height: u32,
    host: Host,
    #[cfg(feature = "gpu")]
    device: Device,
    lost: bool,
    /// Wall time spent materializing host pixels: copies of an immutable host
    /// image and readbacks of the device frame. Reported by the cut.
    host_copy: std::time::Duration,
    readback: std::time::Duration,
}

impl CutFrame {
    /// Start from an immutable host image (the preview base): the first host
    /// write clones it, a device run uploads straight from it.
    fn with_host(width: u32, height: u32, host: Host) -> Self {
        Self {
            width,
            height,
            host,
            #[cfg(feature = "gpu")]
            device: Device::Absent,
            lost: false,
            host_copy: std::time::Duration::ZERO,
            readback: std::time::Duration::ZERO,
        }
    }

    pub(crate) fn owned(image: LinearImage) -> Self {
        Self::with_host(image.width, image.height, Host::Owned(image))
    }

    pub(crate) fn from_checkpoint(checkpoint: &PreviewCheckpoint) -> Self {
        #[cfg_attr(not(feature = "gpu"), allow(unused_mut))]
        let mut cut = Self::with_host(
            checkpoint.width,
            checkpoint.height,
            checkpoint
                .host
                .as_ref()
                .map_or(Host::Stale, |image| Host::Shared(Arc::clone(image))),
        );
        #[cfg(feature = "gpu")]
        {
            cut.device = checkpoint
                .device
                .as_ref()
                .map_or(Device::Absent, |slot| Device::Shared(Arc::clone(slot)));
        }
        cut
    }

    /// Start from a host image someone else keeps alive: the first host write
    /// copies it, so the keeper can re-run the cut from it.
    pub(crate) fn shared(image: Arc<LinearImage>) -> Self {
        Self::with_host(image.width, image.height, Host::Shared(image))
    }

    /// Host pixels plus a device frame known to hold the same pixels. A frame
    /// of other dimensions is not a mirror and is dropped.
    #[cfg(feature = "gpu")]
    pub(crate) fn owned_with_device(image: LinearImage, device: GpuImage) -> Self {
        let mut cut = Self::owned(image);
        cut.adopt_mirror(device);
        cut
    }

    /// [`Self::shared`] plus a device frame known to hold the same pixels.
    #[cfg(feature = "gpu")]
    pub(crate) fn shared_with_device(image: Arc<LinearImage>, device: Option<GpuImage>) -> Self {
        let mut cut = Self::shared(image);
        if let Some(device) = device {
            cut.adopt_mirror(device);
        }
        cut
    }

    #[cfg(feature = "gpu")]
    fn adopt_mirror(&mut self, device: GpuImage) {
        if (device.width, device.height) == self.dimensions() {
            let slot = ResidentSlot::new();
            if slot.replace_or_keep(device, |_, _| false).is_none() {
                self.device = Device::Owned(slot);
            }
        }
    }

    /// A frame only the device holds (a region cut from a device checkpoint).
    #[cfg(feature = "gpu")]
    pub(crate) fn from_device(frame: GpuImage) -> Self {
        let mut cut = Self::with_host(frame.width, frame.height, Host::Stale);
        cut.commit_device(frame);
        cut
    }

    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn is_lost(&self) -> bool {
        self.lost
    }

    /// Whether the frame is plain owned host pixels with no device side (the
    /// CPU path, where an identity row costs nothing). Otherwise a row the
    /// device plan does not engage is skipped: the planner guarantees it is the
    /// identity, and running it would cost a copy or a readback.
    pub(crate) fn host_only(&self) -> bool {
        #[cfg(feature = "gpu")]
        if !matches!(self.device, Device::Absent) {
            return false;
        }
        matches!(self.host, Host::Owned(_))
    }

    /// Push the host materialization cost of this cut into the timing sink.
    pub(crate) fn fold_timings(&self, timings: &mut Vec<(&'static str, u128)>) {
        if !self.host_copy.is_zero() {
            timings.push(("cut_host_copy", self.host_copy.as_micros()));
        }
        if !self.readback.is_zero() {
            timings.push(("cut_readback", self.readback.as_micros()));
        }
    }

    fn host_view(&self) -> Option<&LinearImage> {
        match &self.host {
            Host::Stale => None,
            Host::Shared(image) => Some(image),
            Host::Owned(image) => Some(image),
        }
    }

    /// Host pixels to write. Materializes them (copy of a shared
    /// image, readback of the device frame) and drops the device frame, which
    /// the write makes stale. `None` = the pixels were lost.
    pub(crate) fn host_mut(&mut self) -> Option<&mut LinearImage> {
        self.materialize()?;
        #[cfg(feature = "gpu")]
        {
            self.device = Device::Absent;
        }
        let started = std::time::Instant::now();
        self.host = match std::mem::replace(&mut self.host, Host::Stale) {
            Host::Shared(image) => Host::Owned(Arc::unwrap_or_clone(image)),
            other => other,
        };
        self.host_copy += started.elapsed();
        match &mut self.host {
            Host::Owned(image) => Some(image),
            _ => None,
        }
    }

    /// Host pixels to read, keeping the device frame as a valid mirror.
    pub(crate) fn host_ref(&mut self) -> Option<&LinearImage> {
        self.materialize()?;
        self.host_view()
    }

    /// Read this cut's own device frame back when it is the only copy, keeping
    /// it as the mirror: a device run consumes and overwrites that frame, so a
    /// run refused midway can restart only from the host. A checkpoint's frame
    /// needs nothing (a run copies it). `None` = the pixels were lost.
    #[cfg(feature = "gpu")]
    pub(crate) fn keep_host(&mut self) -> Option<()> {
        if matches!(self.device, Device::Owned(_)) && matches!(self.host, Host::Stale) {
            self.materialize()?;
        }
        Some(())
    }

    /// Make sure the host side exists, reading the device frame back when it
    /// is the only copy.
    fn materialize(&mut self) -> Option<()> {
        if self.lost {
            return None;
        }
        if !matches!(self.host, Host::Stale) {
            return Some(());
        }
        #[cfg(feature = "gpu")]
        {
            let started = std::time::Instant::now();
            let image = self.read_device();
            self.readback += started.elapsed();
            if let Some(image) = image {
                self.host = Host::Owned(image);
                return Some(());
            }
        }
        self.lost = true;
        None
    }

    #[cfg(feature = "gpu")]
    fn read_device(&self) -> Option<LinearImage> {
        let ctx = crate::gpu::context::current()?;
        let read = |frame: &GpuImage| frame.download(&ctx);
        let image = match &self.device {
            Device::Absent => return None,
            Device::Shared(slot) => slot.map(read)?,
            Device::Owned(slot) => slot.map(read)?,
        };
        image
            .map_err(|error| tracing::warn!(%error, "GPU cut frame readback failed"))
            .ok()
    }

    /// Device bytes of the frame [`Self::working`] hands a run without a new
    /// allocation: this cut's own device frame, which the run's need counts.
    #[cfg(feature = "gpu")]
    pub(crate) fn owned_device_bytes(&self) -> u64 {
        match &self.device {
            Device::Owned(slot) => slot
                .map(|frame| frame.buf.size())
                .filter(|_| !self.lost)
                .unwrap_or(0),
            Device::Shared(_) | Device::Absent => 0,
        }
    }

    /// The frame a device run writes: this cut's own device frame, a device
    /// copy of a checkpoint frame, or an upload of the host side.
    #[cfg(feature = "gpu")]
    pub(crate) fn working(&mut self, ctx: &GpuContext) -> Working {
        if self.lost {
            return Working::Lost;
        }
        let dims = (self.width, self.height);
        let mut copy_error = None;
        match std::mem::replace(&mut self.device, Device::Absent) {
            Device::Owned(slot) => {
                if let Some(frame) = slot.take()
                    && (frame.width, frame.height) == dims
                {
                    return Working::Frame(frame, WorkingSource::Owned);
                }
            }
            Device::Shared(slot) => {
                let copy = slot.map(|frame| frame.copy_checked(ctx, dims.0, dims.1));
                match copy {
                    Some(Ok(frame)) => {
                        self.device = Device::Shared(slot);
                        return Working::Frame(frame, WorkingSource::Copied);
                    }
                    Some(Err(error)) => {
                        self.device = Device::Shared(slot);
                        copy_error = Some(error);
                    }
                    None => {}
                }
            }
            Device::Absent => {}
        }
        match self.host_view() {
            Some(image) => match GpuImage::upload(ctx, image) {
                Ok(frame) => Working::Frame(frame, WorkingSource::Uploaded),
                Err(error) => Working::Refused(error),
            },
            None => match copy_error {
                Some(error) => Working::Refused(error),
                None => {
                    self.lost = true;
                    Working::Lost
                }
            },
        }
    }

    /// A device run finished: its frame is now the only current copy.
    #[cfg(feature = "gpu")]
    pub(crate) fn commit_device(&mut self, frame: GpuImage) {
        self.width = frame.width;
        self.height = frame.height;
        self.host = Host::Stale;
        let slot = ResidentSlot::new();
        if slot.replace_or_keep(frame, |_, _| false).is_some() {
            self.device = Device::Absent;
            self.lost = true;
            return;
        }
        self.device = Device::Owned(slot);
    }

    /// A device run failed or was cancelled after taking its working frame.
    /// Only a consumed own frame with no host copy loses the pixels.
    #[cfg(feature = "gpu")]
    pub(crate) fn abandon_run(&mut self, source: WorkingSource) {
        if source == WorkingSource::Owned && matches!(self.host, Host::Stale) {
            self.lost = true;
        }
    }

    /// The checkpoint this frame leaves: whatever sides are current, no copy.
    pub(crate) fn into_checkpoint(self) -> PreviewCheckpoint {
        let host = match self.host {
            Host::Stale => None,
            Host::Shared(image) => Some(image),
            Host::Owned(image) => Some(Arc::new(image)),
        };
        PreviewCheckpoint {
            width: self.width,
            height: self.height,
            host,
            #[cfg(feature = "gpu")]
            device: match self.device {
                Device::Absent => None,
                Device::Shared(slot) => Some(slot),
                Device::Owned(slot) => Some(Arc::new(slot)),
            },
            dehaze_ambient: None,
            #[cfg(feature = "gpu")]
            mask_tone: None,
        }
    }

    /// The host pixels, materialized, plus the current device frame when one
    /// exists (the device twin of a Tonescale checkpoint). A shared checkpoint
    /// frame is returned as a second handle on the same allocation.
    #[cfg(feature = "gpu")]
    pub(crate) fn into_host_and_device(mut self) -> Option<(LinearImage, Option<GpuImage>)> {
        self.materialize()?;
        let device = match &self.device {
            Device::Absent => None,
            Device::Shared(slot) => slot.map(GpuImage::share),
            Device::Owned(slot) => slot.take(),
        };
        let host = match self.host {
            Host::Stale => return None,
            Host::Shared(image) => Arc::unwrap_or_clone(image),
            Host::Owned(image) => image,
        };
        Some((host, device))
    }

    /// The sides that are current, with no readback and no copy of a device
    /// frame: `(host, device)`, a shared checkpoint frame as a second handle
    /// on its allocation. Both `None` = the pixels were lost.
    #[cfg(feature = "gpu")]
    pub(crate) fn into_current_parts(self) -> (Option<Arc<LinearImage>>, Option<GpuImage>) {
        if self.lost {
            return (None, None);
        }
        let device = match &self.device {
            Device::Absent => None,
            Device::Shared(slot) => slot.map(GpuImage::share),
            Device::Owned(slot) => slot.take(),
        };
        let host = match self.host {
            Host::Stale => None,
            Host::Shared(image) => Some(image),
            Host::Owned(image) => Some(Arc::new(image)),
        };
        (host, device)
    }

    /// The host pixels, materialized; the device frame is dropped.
    pub(crate) fn into_host(mut self) -> Option<LinearImage> {
        self.materialize()?;
        match self.host {
            Host::Stale => None,
            Host::Shared(image) => Some(Arc::unwrap_or_clone(image)),
            Host::Owned(image) => Some(image),
        }
    }
}
