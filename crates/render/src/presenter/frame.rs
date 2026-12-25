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
// The typed presenter contract. `DisplayReadyGpuFrame` is the only way a
// resident frame reaches presentation, and its constructor needs a
// [`TerminalStageProof`] only the display-tail executor mints, so a pre-CAM or
// pre-look buffer cannot be presented. Stale generations/tiers are rejected by
// key comparison at present time.

use crate::color::OutputProfile;
use crate::gpu::context::{GpuContext, ResidentSlot};
use crate::gpu::spatial::GpuImage;

/// Where a presented frame comes from, observable in every report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSource {
    /// The render left the frame on the device; zero downloads/uploads paid.
    Resident,
    /// A CPU-produced (or read-back) LinearImage uploaded exactly once.
    HostUpload,
}

impl FrameSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Resident => "resident",
            Self::HostUpload => "host-upload",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewBackend {
    NativeGpu,
    CompressedFrame,
}

impl PreviewBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NativeGpu => "native",
            Self::CompressedFrame => "compressed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewTier {
    Thumbnail,
    Progressive2048,
    Full,
}

impl PreviewTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumbnail",
            Self::Progressive2048 => "progressive",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentReason {
    NoGpuContext,
    SurfaceUnavailable,
    SurfaceTransient,
    SurfaceLostTwice,
    SurfaceValidation,
    /// `Surface::configure` failed: the surface is configured again before
    /// it is next acquired.
    SurfaceConfigure,
    /// The backend refused the display shader or its pipeline.
    PipelineUnavailable,
    DeviceLost,
    OutOfMemory,
    FormatUnsupported,
    CostRefused,
    KeyStale,
    RouteChanged,
    NativeDisabledThisSession,
}

/// Identity of one preview frame: photo + render generation + tier + geometry.
/// A presenter keeps at most current + outgoing + one pending; anything else is
/// dropped as stale.
///
/// `width`/`height` are the buffer's extent; `canvas` is the stage canvas it is
/// cut from and `region` its rectangle there. A whole-frame render has
/// `canvas == (width, height)`; a viewport refinement carries its canvas so the
/// presenter can place it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewFrameKey {
    pub photo_id: String,
    pub generation: u64,
    pub coherence_id: u64,
    pub tier: PreviewTier,
    pub width: u32,
    pub height: u32,
    pub canvas: (u32, u32),
    pub region: crate::frame_context::FrameRegion,
    /// Long side of the whole base the canvas was cut from. A crop or a
    /// straighten fit makes the canvas smaller than its base; without one the
    /// two are equal.
    pub base_long: u32,
}

impl PreviewFrameKey {
    /// The ordinary whole-frame key: the buffer covers the whole canvas.
    pub fn full(
        photo_id: String,
        generation: u64,
        coherence_id: u64,
        tier: PreviewTier,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            photo_id,
            generation,
            coherence_id,
            tier,
            width,
            height,
            canvas: (width, height),
            region: crate::frame_context::FrameRegion::full((width, height)),
            base_long: width.max(height),
        }
    }

    /// The long side of the base this key's canvas was cut from.
    pub fn with_base_long(mut self, base_long: u32) -> Self {
        self.base_long = base_long;
        self
    }

    /// Narrow the key's buffer to `region` of `canvas`, keeping the identity
    /// and tier of the canvas render it was cut from.
    pub fn with_region(
        mut self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        self.canvas = canvas;
        self.region = region;
        self.width = region.width;
        self.height = region.height;
        self
    }

    pub fn is_full_canvas(&self) -> bool {
        self.region.is_full_canvas(self.canvas)
    }
}

/// Minted only where the display tail ran through its last engaged row.
/// Zero-sized; not constructible outside the crate.
#[derive(Clone, Copy, Debug)]
pub struct TerminalStageProof {
    _priv: (),
}

impl TerminalStageProof {
    pub(crate) fn mint() -> Self {
        Self { _priv: () }
    }
}

/// A device-resident frame proven to be display-ready: every engaged row of
/// the display seam applied, CAM/look state final for `key`.
pub struct DisplayReadyGpuFrame {
    frame: ResidentSlot<GpuImage>,
    key: PreviewFrameKey,
    source_quad: Option<[[f32; 2]; 4]>,
    display_profile: OutputProfile,
}

impl DisplayReadyGpuFrame {
    pub fn new(frame: GpuImage, key: PreviewFrameKey, _proof: TerminalStageProof) -> Self {
        let slot = ResidentSlot::new();
        slot.park(frame);
        Self {
            frame: slot,
            key,
            source_quad: None,
            display_profile: OutputProfile::Srgb,
        }
    }

    pub fn with_source_quad(mut self, quad: Option<[[f32; 2]; 4]>) -> Self {
        self.source_quad = quad;
        self
    }

    /// The primaries the display tail closed the frame on.
    pub fn with_display_profile(mut self, profile: OutputProfile) -> Self {
        self.display_profile = profile;
        self
    }

    pub fn key(&self) -> &PreviewFrameKey {
        &self.key
    }

    pub fn into_presented(self) -> Option<PresentedGpuFrame> {
        self.frame.take().map(|image| PresentedGpuFrame {
            image,
            key: self.key,
            source_quad: self.source_quad,
            display_profile: self.display_profile,
        })
    }
}

/// The host twin: pixels already in system memory, uploaded exactly once by
/// the presenter. Same proof requirement — no pre-display buffer qualifies.
pub struct DisplayReadyHostFrame {
    image: crate::pipeline::LinearImage,
    key: PreviewFrameKey,
    source_quad: Option<[[f32; 2]; 4]>,
    display_profile: OutputProfile,
}

impl DisplayReadyHostFrame {
    pub fn new(
        image: crate::pipeline::LinearImage,
        key: PreviewFrameKey,
    ) -> Result<Self, PresentReason> {
        if image.width != key.width || image.height != key.height {
            return Err(PresentReason::KeyStale);
        }
        Ok(Self {
            image,
            key,
            source_quad: None,
            display_profile: OutputProfile::Srgb,
        })
    }

    pub fn with_source_quad(mut self, quad: Option<[[f32; 2]; 4]>) -> Self {
        self.source_quad = quad;
        self
    }

    /// The primaries the display tail closed the frame on.
    pub fn with_display_profile(mut self, profile: OutputProfile) -> Self {
        self.display_profile = profile;
        self
    }

    pub fn key(&self) -> &PreviewFrameKey {
        &self.key
    }

    pub fn image(&self) -> &crate::pipeline::LinearImage {
        &self.image
    }

    pub fn upload(self, ctx: &GpuContext) -> Result<PresentedGpuFrame, String> {
        let image = GpuImage::upload(ctx, &self.image)?;
        Ok(PresentedGpuFrame {
            image,
            key: self.key,
            source_quad: self.source_quad,
            display_profile: self.display_profile,
        })
    }
}

pub struct PresentedGpuFrame {
    image: GpuImage,
    key: PreviewFrameKey,
    source_quad: Option<[[f32; 2]; 4]>,
    display_profile: OutputProfile,
}

impl PresentedGpuFrame {
    pub fn device_bytes(&self) -> u64 {
        self.image.buf.size()
    }

    pub fn source_quad(&self) -> Option<[[f32; 2]; 4]> {
        self.source_quad
    }
    pub fn display_profile(&self) -> OutputProfile {
        self.display_profile
    }
    pub fn key(&self) -> &PreviewFrameKey {
        &self.key
    }

    pub fn image(&self) -> &GpuImage {
        &self.image
    }

    /// The frame fitted inside each of `max_dims` in turn, every size resampled
    /// on the device from the one before it and read back once.
    pub fn download_fitted(
        &self,
        ctx: &GpuContext,
        max_dims: &[u32],
    ) -> Result<Vec<crate::pipeline::LinearImage>, String> {
        let mut current = GpuImage {
            buf: self.image.buf.clone(),
            width: self.image.width,
            height: self.image.height,
        };
        let mut images = Vec::with_capacity(max_dims.len());
        for &max_dim in max_dims {
            current = crate::gpu::spatial::resample_gpu::resize_resident(ctx, current, max_dim)?.0;
            let mut image = crate::pipeline::LinearImage {
                width: current.width,
                height: current.height,
                pixels: vec![[0.0; 3]; (current.width * current.height) as usize],
            };
            current.download_into(ctx, &mut image)?;
            images.push(image);
        }
        Ok(images)
    }

    /// A second handle on the same device allocation, for a reader that must
    /// not hold the presenter.
    pub fn share(&self) -> Self {
        Self {
            image: self.image.share(),
            key: self.key.clone(),
            source_quad: self.source_quad,
            display_profile: self.display_profile,
        }
    }

    /// The frame resampled on the device to fit inside `max_dim`, under the
    /// key of the canvas it holds; the same pixels when it already fits.
    pub fn fitted(&self, ctx: &GpuContext, max_dim: u32) -> Result<Self, String> {
        let frame = self.share();
        let image =
            crate::gpu::spatial::resample_gpu::resize_resident(ctx, frame.image, max_dim)?.0;
        Ok(Self { image, ..frame })
    }

    pub fn scope_tap(&self) -> ScopeTapFrame {
        ScopeTapFrame {
            image: GpuImage {
                buf: self.image.buf.clone(),
                width: self.image.width,
                height: self.image.height,
            },
            key: self.key.clone(),
        }
    }
}

pub struct ScopeTapFrame {
    pub(crate) image: GpuImage,
    pub(crate) key: PreviewFrameKey,
}

/// What the presenter accepts per request. Exactly one variant carries a
/// frame; the counters prove which transport served it.
pub enum DisplayFrameSource {
    Resident(DisplayReadyGpuFrame),
    Host(DisplayReadyHostFrame),
}

impl DisplayFrameSource {
    pub fn source(&self) -> FrameSource {
        match self {
            Self::Resident(_) => FrameSource::Resident,
            Self::Host(_) => FrameSource::HostUpload,
        }
    }

    pub fn key(&self) -> &PreviewFrameKey {
        match self {
            Self::Resident(f) => f.key(),
            Self::Host(f) => f.key(),
        }
    }
}

/// Transport counters of one presented frame
/// (`download/upload/jpeg/channel/decode`). A resident fast path reports
/// upload, jpeg and channel 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransportCounters {
    pub full_readback: u32,
    pub present_upload: u32,
    pub jpeg_encode: u32,
    pub channel_frames: u32,
    pub browser_decode: u32,
}

pub const fn transport_counters(source: FrameSource, full_readback: bool) -> TransportCounters {
    match source {
        FrameSource::Resident => TransportCounters {
            full_readback: 0,
            present_upload: 0,
            jpeg_encode: 0,
            channel_frames: 0,
            browser_decode: 0,
        },
        FrameSource::HostUpload => TransportCounters {
            full_readback: full_readback as u32,
            present_upload: 1,
            jpeg_encode: 0,
            channel_frames: 0,
            browser_decode: 0,
        },
    }
}
