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
// Native-density material for interactive sharpening previews.
// The session owns residency; this module owns invalidation and composition.
// Native/export sharpening keeps the reference kernel and only publishes its
// luma, high-pass, and edge-mask planes for lower preview tiers. A device
// capture keeps those planes on the device and the material for a tier is
// built there; the host planes serve the CPU row and a device-less session.

use std::sync::{Arc, Mutex, RwLock};

use super::sharpening::{
    SharpeningParams, boost, detail_stops, halo_limit, masking_weight, native_radius,
};
use crate::filters::{gaussian_blur_cancellable, process_row_bands};
use crate::pipeline::{LinearImage, resize_max_dim};

#[derive(Clone, Debug)]
pub struct NativeDetailSource {
    pub width: u32,
    pub height: u32,
    pub luma: Vec<f32>,
    pub mask: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct NativeDetailBasis {
    pub width: u32,
    pub height: u32,
    pub radius: f32,
    pub highpass: Vec<f32>,
}

/// The three planes a device capture leaves where it computed them: the luma,
/// its edge mask and its high-pass at `radius`. Never read back.
#[cfg(feature = "gpu")]
#[derive(Clone, Debug)]
pub struct DeviceDetailPlanes {
    pub width: u32,
    pub height: u32,
    pub radius: f32,
    pub luma: Arc<wgpu::Buffer>,
    pub mask: Arc<wgpu::Buffer>,
    pub highpass: Arc<wgpu::Buffer>,
}

#[cfg(feature = "gpu")]
impl DeviceDetailPlanes {
    fn bytes(&self) -> usize {
        [&self.luma, &self.mask, &self.highpass]
            .into_iter()
            .map(|buffer| buffer.size() as usize)
            .sum()
    }
}

#[derive(Clone, Debug)]
pub enum CapturedNativeDetail {
    Host {
        source: NativeDetailSource,
        basis: NativeDetailBasis,
    },
    #[cfg(feature = "gpu")]
    Device(DeviceDetailPlanes),
}

/// The detail planes a preview tier composes, plain and edge-masked.
#[derive(Clone, Debug)]
pub enum MaterialPlanes {
    Host {
        plain: Vec<f32>,
        masked: Vec<f32>,
    },
    /// Built on the device from a device capture. A route holds these handles
    /// for the render it serves; the cache parks them in a slot between renders.
    #[cfg(feature = "gpu")]
    Device {
        plain: Arc<wgpu::Buffer>,
        masked: Arc<wgpu::Buffer>,
    },
}

#[derive(Clone, Debug)]
pub struct PreviewDetailMaterial {
    pub width: u32,
    pub height: u32,
    pub radius: f32,
    pub detail: f32,
    pub planes: MaterialPlanes,
}

impl PreviewDetailMaterial {
    pub fn resident_bytes(&self) -> usize {
        match &self.planes {
            MaterialPlanes::Host { plain, masked } => {
                std::mem::size_of_val(plain.as_slice()) + std::mem::size_of_val(masked.as_slice())
            }
            #[cfg(feature = "gpu")]
            MaterialPlanes::Device { plain, masked } => (plain.size() + masked.size()) as usize,
        }
    }

    fn matches(&self, radius: f32, detail: f32) -> bool {
        self.radius.to_bits() == radius.to_bits() && self.detail.to_bits() == detail.to_bits()
    }
}

#[derive(Clone, Debug, Default)]
pub struct NativeDetailCapture(Arc<Mutex<Option<CapturedNativeDetail>>>);

impl NativeDetailCapture {
    pub fn publish(&self, captured: CapturedNativeDetail) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(captured);
        }
    }

    pub fn take(&self) -> Option<CapturedNativeDetail> {
        self.0.lock().ok()?.take()
    }
}

#[derive(Clone, Debug, Default)]
pub enum NativeDetailRoute {
    #[default]
    Standard,
    Capture(NativeDetailCapture),
    Material(Arc<PreviewDetailMaterial>),
}

impl NativeDetailRoute {
    pub fn capture(&self) -> Option<&NativeDetailCapture> {
        match self {
            Self::Capture(capture) => Some(capture),
            _ => None,
        }
    }
}

/// A device capture and the tier materials built from it, parked between
/// renders like every device allocation that outlives one: an external-compute
/// pause empties the slots, and an empty source reads as no capture at all.
#[cfg(feature = "gpu")]
struct DeviceDetail {
    source: crate::gpu::context::ResidentSlot<DeviceDetailPlanes>,
    materials: Vec<DeviceMaterial>,
}

#[cfg(feature = "gpu")]
struct DeviceMaterial {
    max_dim: u32,
    width: u32,
    height: u32,
    radius: f32,
    detail: f32,
    planes: crate::gpu::context::ResidentSlot<(Arc<wgpu::Buffer>, Arc<wgpu::Buffer>)>,
}

#[cfg(feature = "gpu")]
impl DeviceDetail {
    fn source(&self) -> Option<DeviceDetailPlanes> {
        self.source.map(DeviceDetailPlanes::clone)
    }

    fn bytes(&self) -> usize {
        self.source.map(DeviceDetailPlanes::bytes).unwrap_or(0)
            + self
                .materials
                .iter()
                .filter_map(|material| {
                    material
                        .planes
                        .map(|(plain, masked)| (plain.size() + masked.size()) as usize)
                })
                .sum::<usize>()
    }

    /// The live material of this tier, as the handles a route holds.
    fn material(&self, max_dim: u32, radius: f32, detail: f32) -> Option<PreviewDetailMaterial> {
        self.materials.iter().find_map(|material| {
            if material.max_dim != max_dim
                || material.radius.to_bits() != radius.to_bits()
                || material.detail.to_bits() != detail.to_bits()
            {
                return None;
            }
            let (plain, masked) = material.planes.map(Clone::clone)?;
            Some(PreviewDetailMaterial {
                width: material.width,
                height: material.height,
                radius,
                detail,
                planes: MaterialPlanes::Device { plain, masked },
            })
        })
    }

    fn remember(&mut self, max_dim: u32, material: &PreviewDetailMaterial) {
        let MaterialPlanes::Device { plain, masked } = &material.planes else {
            return;
        };
        let planes = crate::gpu::context::ResidentSlot::new();
        if planes
            .replace_or_keep((plain.clone(), masked.clone()), |_, _| false)
            .is_some()
        {
            return;
        }
        self.materials.retain(|entry| entry.max_dim != max_dim);
        self.materials.insert(
            0,
            DeviceMaterial {
                max_dim,
                width: material.width,
                height: material.height,
                radius: material.radius,
                detail: material.detail,
                planes,
            },
        );
        self.materials.truncate(3);
    }
}

#[derive(Default)]
struct CacheState {
    upstream_hash: Option<u64>,
    source: Option<Arc<NativeDetailSource>>,
    basis: Option<Arc<NativeDetailBasis>>,
    materials: Vec<(u32, Arc<PreviewDetailMaterial>)>,
    #[cfg(feature = "gpu")]
    device: Option<DeviceDetail>,
}

impl CacheState {
    /// Whether a capture of this upstream still answers: host planes, or device
    /// planes an external-compute pause has not revoked.
    fn has_live_source(&self) -> bool {
        #[cfg(feature = "gpu")]
        if self
            .device
            .as_ref()
            .is_some_and(|device| device.source.map(|_| ()).is_some())
        {
            return true;
        }
        self.source.is_some()
    }
}

/// Smallest render long side served by the native-detail material.
///
/// The material is native-radius detail resampled down: on a heavily reduced
/// preview the edge it was measured on is averaged away and it draws an outline.
/// Below this size the scale-aware kernel runs instead, a sub-pixel identity
/// (`detail::MIN_EFFECTIVE_PX`). Policy, not derived: the first tier at which
/// sharpening is meant to be judged.
pub const MATERIAL_MIN_LONG_SIDE: u32 = 2048;

#[derive(Default)]
pub struct NativeDetailCache(RwLock<CacheState>);

impl NativeDetailCache {
    pub fn clear(&self) {
        if let Ok(mut state) = self.0.write() {
            *state = CacheState::default();
        }
    }

    pub fn resident_bytes(&self) -> usize {
        let Ok(state) = self.0.read() else {
            return 0;
        };
        let source = state.source.as_ref().map_or(0, |source| {
            std::mem::size_of_val(source.luma.as_slice())
                + std::mem::size_of_val(source.mask.as_slice())
        });
        let basis = state
            .basis
            .as_ref()
            .map_or(0, |basis| std::mem::size_of_val(basis.highpass.as_slice()));
        #[cfg(feature = "gpu")]
        let device = state.device.as_ref().map_or(0, DeviceDetail::bytes);
        #[cfg(not(feature = "gpu"))]
        let device = 0;
        source
            + basis
            + device
            + state
                .materials
                .iter()
                .map(|(_, material)| material.resident_bytes())
                .sum::<usize>()
    }

    pub fn has_source(&self, upstream_hash: u64) -> bool {
        self.0.read().is_ok_and(|state| {
            state.upstream_hash == Some(upstream_hash) && state.has_live_source()
        })
    }

    pub fn route(
        &self,
        upstream_hash: u64,
        params: &SharpeningParams,
        max_dim: u32,
        native: bool,
        should_abort: &(dyn Fn() -> bool + Sync),
    ) -> Option<NativeDetailRoute> {
        if params.amount <= 0.0 {
            return Some(NativeDetailRoute::Standard);
        }
        if self.0.read().is_ok_and(|state| {
            state
                .upstream_hash
                .is_some_and(|hash| hash != upstream_hash)
        }) {
            self.clear();
        }
        // A device capture a pause revoked is no capture: the next native
        // render captures again instead of trusting an empty slot.
        #[cfg(feature = "gpu")]
        if let Ok(mut state) = self.0.write()
            && state
                .device
                .as_ref()
                .is_some_and(|device| device.source.map(|_| ()).is_none())
        {
            state.device = None;
        }
        // Invalidation above still runs for every tier; only the material is
        // withheld, so a later native or 2048 render finds the cache coherent.
        if !native && max_dim < MATERIAL_MIN_LONG_SIDE {
            return Some(NativeDetailRoute::Standard);
        }
        let detail = params.detail.clamp(0.0, 1.0);
        let radius = native_radius(params);
        let (live, source, basis, material) = {
            let state = self.0.read().ok()?;
            if state.upstream_hash != Some(upstream_hash) {
                (false, None, None, None)
            } else {
                let material = state
                    .materials
                    .iter()
                    .find(|(dim, material)| *dim == max_dim && material.matches(radius, detail))
                    .map(|(_, material)| material.clone());
                #[cfg(feature = "gpu")]
                let material = material.or_else(|| {
                    state
                        .device
                        .as_ref()
                        .and_then(|device| device.material(max_dim, radius, detail))
                        .map(Arc::new)
                });
                (
                    state.has_live_source(),
                    state.source.clone(),
                    state.basis.clone(),
                    material,
                )
            }
        };
        if native {
            return Some(if live {
                NativeDetailRoute::Standard
            } else {
                NativeDetailRoute::Capture(NativeDetailCapture::default())
            });
        }
        if let Some(material) = material {
            return Some(NativeDetailRoute::Material(material));
        }
        #[cfg(feature = "gpu")]
        if let Some(material) = self.build_device_material(upstream_hash, params, max_dim) {
            return Some(NativeDetailRoute::Material(material));
        }
        let Some(source) = source else {
            return Some(NativeDetailRoute::Standard);
        };
        let basis = match basis.filter(|basis| basis.radius.to_bits() == radius.to_bits()) {
            Some(basis) => basis,
            None => Arc::new(build_basis(&source, params, should_abort)?),
        };
        let material = Arc::new(build_material(
            &source,
            &basis,
            params,
            max_dim,
            should_abort,
        )?);
        if should_abort() {
            return None;
        }
        if let Ok(mut state) = self.0.write()
            && state.upstream_hash == Some(upstream_hash)
        {
            state.basis = Some(basis);
            state.materials.retain(|(dim, _)| *dim != max_dim);
            state.materials.insert(0, (max_dim, material.clone()));
            state.materials.truncate(3);
        }
        Some(NativeDetailRoute::Material(material))
    }

    /// The tier material of a device capture, built on the device. A radius
    /// the capture was not taken at rebuilds the high-pass there and keeps it
    /// for the next tier, as the host basis does. `None` = no live device
    /// capture, no device, or a device refusal: the caller keeps its host or
    /// reference route.
    #[cfg(feature = "gpu")]
    fn build_device_material(
        &self,
        upstream_hash: u64,
        params: &SharpeningParams,
        max_dim: u32,
    ) -> Option<Arc<PreviewDetailMaterial>> {
        let planes = {
            let state = self.0.read().ok()?;
            if state.upstream_hash != Some(upstream_hash) {
                return None;
            }
            state.device.as_ref()?.source()?
        };
        let ctx = crate::gpu::context::current()?;
        let built = crate::gpu::spatial::sharpen_gpu::build_material_resident(
            &ctx, &planes, params, max_dim,
        );
        let (planes, material) = match built {
            Ok(built) => built,
            Err(error) => {
                tracing::warn!(%error, "device sharpening material refused; host route kept");
                return None;
            }
        };
        if let Ok(mut state) = self.0.write()
            && state.upstream_hash == Some(upstream_hash)
            && let Some(device) = state.device.as_mut()
        {
            let _ = device.source.replace_or_keep(planes, |_, _| false);
            device.remember(max_dim, &material);
        }
        Some(Arc::new(material))
    }

    pub fn commit_capture(&self, upstream_hash: u64, capture: &NativeDetailCapture) -> bool {
        let Some(captured) = capture.take() else {
            return false;
        };
        let mut state = match self.0.write() {
            Ok(state) => state,
            Err(_) => return false,
        };
        match captured {
            CapturedNativeDetail::Host { source, basis } => {
                *state = CacheState {
                    upstream_hash: Some(upstream_hash),
                    source: Some(Arc::new(source)),
                    basis: Some(Arc::new(basis)),
                    ..CacheState::default()
                };
            }
            #[cfg(feature = "gpu")]
            CapturedNativeDetail::Device(planes) => {
                let source = crate::gpu::context::ResidentSlot::new();
                if source.replace_or_keep(planes, |_, _| false).is_some() {
                    return false;
                }
                *state = CacheState {
                    upstream_hash: Some(upstream_hash),
                    device: Some(DeviceDetail {
                        source,
                        materials: Vec::new(),
                    }),
                    ..CacheState::default()
                };
            }
        }
        true
    }
}

pub fn build_basis(
    source: &NativeDetailSource,
    params: &SharpeningParams,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<NativeDetailBasis> {
    let radius = native_radius(params);
    let blurred = gaussian_blur_cancellable(
        &source.luma,
        source.width as usize,
        source.height as usize,
        radius,
        should_abort,
    )?;
    let mut highpass = vec![0.0_f32; source.luma.len()];
    if !process_row_bands(
        &mut highpass,
        source.width as usize,
        should_abort,
        |y, row| {
            let start = y * source.width as usize;
            for (index, value) in row.iter_mut().enumerate() {
                *value = source.luma[start + index] - blurred[start + index];
            }
        },
    ) {
        return None;
    }
    Some(NativeDetailBasis {
        width: source.width,
        height: source.height,
        radius,
        highpass,
    })
}

pub fn build_material(
    source: &NativeDetailSource,
    basis: &NativeDetailBasis,
    params: &SharpeningParams,
    max_dim: u32,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<PreviewDetailMaterial> {
    if (source.width, source.height) != (basis.width, basis.height)
        || source.mask.len() != basis.highpass.len()
    {
        return None;
    }
    let limit = halo_limit(params.detail);
    let mut packed = LinearImage {
        width: source.width,
        height: source.height,
        pixels: vec![[0.0; 3]; basis.highpass.len()],
    };
    if !process_row_bands(
        &mut packed.pixels,
        source.width as usize,
        should_abort,
        |y, row| {
            let start = y * source.width as usize;
            for (index, pixel) in row.iter_mut().enumerate() {
                let detail = detail_stops(
                    source.luma[start + index],
                    basis.highpass[start + index],
                    limit,
                );
                pixel[0] = detail;
                pixel[1] = source.mask[start + index];
            }
        },
    ) {
        return None;
    }
    resize_max_dim(&mut packed, max_dim);
    let mut plain = Vec::with_capacity(packed.pixels.len());
    let mut masked = Vec::with_capacity(packed.pixels.len());
    for pixel in packed.pixels {
        plain.push(pixel[0]);
        masked.push(pixel[1]);
    }
    Some(PreviewDetailMaterial {
        width: packed.width,
        height: packed.height,
        radius: basis.radius,
        detail: params.detail.clamp(0.0, 1.0),
        planes: MaterialPlanes::Host { plain, masked },
    })
}

/// A device-built material read back for the CPU row, which serves it only
/// when the device refused the row. `None` = the planes cannot be read.
#[cfg(feature = "gpu")]
fn read_device_material(
    plain: &wgpu::Buffer,
    masked: &wgpu::Buffer,
    len: usize,
) -> Option<(Vec<f32>, Vec<f32>)> {
    let ctx = crate::gpu::context::current()?;
    let plain = crate::gpu::spatial::plumbing::download_plane(&ctx, plain, len).ok()?;
    let masked = crate::gpu::spatial::plumbing::download_plane(&ctx, masked, len).ok()?;
    Some((plain, masked))
}

/// Compose the material on the CPU. `None` = a device-built material whose
/// planes cannot be read; the caller then keeps the reference kernel.
pub fn apply_material_cancellable(
    image: &mut LinearImage,
    material: &PreviewDetailMaterial,
    params: &SharpeningParams,
    should_abort: &(dyn Fn() -> bool + Sync),
) -> Option<bool> {
    let pixels = image.pixels.len();
    if (image.width, image.height) != (material.width, material.height) {
        return Some(false);
    }
    let (plain, masked) = match &material.planes {
        MaterialPlanes::Host { plain, masked } => (
            std::borrow::Cow::Borrowed(plain.as_slice()),
            std::borrow::Cow::Borrowed(masked.as_slice()),
        ),
        #[cfg(feature = "gpu")]
        MaterialPlanes::Device { plain, masked } => {
            let (plain, masked) = read_device_material(plain, masked, pixels)?;
            (
                std::borrow::Cow::Owned(plain),
                std::borrow::Cow::Owned(masked),
            )
        }
    };
    if pixels != plain.len() || plain.len() != masked.len() {
        return Some(false);
    }
    let amount = params.amount;
    let masking = params.masking.clamp(0.0, 1.0);
    Some(process_row_bands(
        &mut image.pixels,
        image.width as usize,
        should_abort,
        |y, row| {
            let start = y * image.width as usize;
            for (index, pixel) in row.iter_mut().enumerate() {
                let i = start + index;
                let detail = plain[i] * masking_weight(masking, masked[i]);
                *pixel = boost(*pixel, detail * amount);
            }
        },
    ))
}
