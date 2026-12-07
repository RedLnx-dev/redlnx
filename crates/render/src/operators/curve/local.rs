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
// RedLnx-native local point curves. Selections are resolved in the scene
// mask stage and transported here; this module only consumes owned weights in
// display-linear space, after the global curve stack and before post LUTs.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use redlnx_common::{
    LocalCurvePayload, MaskAdjustments, PointCurve, RGBToneCurves, ToneCurvePoint,
    ToneCurveSettings,
};

use crate::operators::geometry::transform::ResolvedTransform;
use crate::pipeline::LinearImage;

#[derive(Clone, Debug)]
pub(crate) struct Layer {
    pub weights: Weights,
    pub tables: Option<[Vec<f32>; 3]>,
    pub refine_saturation: f32,
}

/// A layer's selection plane, one weight per pixel. The device mask row
/// leaves it on the device, where the device seam reads it; a CPU consumer
/// reads it back.
#[derive(Clone, Debug)]
pub(crate) enum Weights {
    Host(Arc<[f32]>),
    #[cfg(feature = "gpu")]
    Device {
        plane: Arc<wgpu::Buffer>,
        len: usize,
        /// The device the plane lives on (`context::generation`).
        generation: u64,
    },
}

impl Weights {
    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Host(weights) => weights.len(),
            #[cfg(feature = "gpu")]
            Self::Device { len, .. } => *len,
        }
    }

    /// Whether the plane lives on a device that was lost: nothing reads it.
    pub(crate) fn lost(&self) -> bool {
        match self {
            Self::Host(_) => false,
            #[cfg(feature = "gpu")]
            Self::Device { generation, .. } => *generation != crate::gpu::context::generation(),
        }
    }

    /// The weights on the host; `None` when a device plane cannot be read.
    pub(crate) fn host(&self) -> Option<Arc<[f32]>> {
        match self {
            Self::Host(weights) => Some(weights.clone()),
            #[cfg(feature = "gpu")]
            Self::Device { plane, len, .. } => {
                if self.lost() {
                    return None;
                }
                let ctx = crate::gpu::context::current()?;
                crate::gpu::spatial::plumbing::download_plane(&ctx, plane, *len)
                    .ok()
                    .map(Into::into)
            }
        }
    }
}

impl From<Vec<f32>> for Weights {
    fn from(weights: Vec<f32>) -> Self {
        Self::Host(weights.into())
    }
}

#[derive(Clone, Debug)]
pub struct Stack {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Luminance coefficients of the display-linear domain at this seam.
    pub(crate) luma: [f32; 3],
    /// Existing mask compositor order: bottom layer first, upper layers later.
    pub(crate) layers: Vec<Layer>,
}

impl Default for Stack {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            luma: super::LUMA,
            layers: Vec::new(),
        }
    }
}

impl Stack {
    pub fn is_active(&self) -> bool {
        self.layers.iter().any(|layer| layer.tables.is_some())
    }

    /// Host bytes of the selections; a device selection counts against the
    /// device.
    pub fn host_bytes(&self) -> usize {
        self.layers
            .iter()
            .filter(|layer| matches!(layer.weights, Weights::Host(_)))
            .map(|layer| {
                layer
                    .weights
                    .len()
                    .saturating_mul(std::mem::size_of::<f32>())
            })
            .sum()
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Whether a selection lives on a device that was lost: the checkpoint
    /// holding the stack is rendered again instead of read.
    pub fn lost(&self) -> bool {
        self.layers.iter().any(|layer| layer.weights.lost())
    }
}

/// Per-render selection carrier. The mask row fills it; the display seam reads
/// the snapshot. `begin` makes filling it a transaction: a resident run that
/// fails halfway is recovered by re-running the whole row on the CPU, and the
/// layers of the abandoned attempt must not survive into that retry.
/// Public because the public `OpCtx` names it; its internals stay private.
#[derive(Debug)]
pub struct Capture {
    active: bool,
    source: (u32, u32),
    /// True native extent of the frame the selection was measured on, so the
    /// device transport resolves the same crop spans the frame did.
    native: Option<(u32, u32)>,
    stack: Mutex<Stack>,
    /// The geometry the frame's transform row resolved this render, if it ran on
    /// the CPU arm. The GPU arm publishes nothing: its plan is a pure function
    /// of the same settings, so the device transport re-resolves the identical
    /// geometry without a handoff.
    resolved: Mutex<Option<ResolvedTransform>>,
}

impl Capture {
    pub fn new(
        masks: &[redlnx_common::Mask],
        width: u32,
        height: u32,
        native: Option<(u32, u32)>,
    ) -> Self {
        let active = masks
            .iter()
            .any(|mask| resolve(mask_adjustments(mask)).is_some());
        Self {
            active,
            source: (width, height),
            native,
            stack: Mutex::new(Stack {
                width,
                height,
                ..Stack::default()
            }),
            resolved: Mutex::new(None),
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Open a fresh transaction for one execution of the mask row.
    pub fn begin(&self) {
        if !self.active {
            return;
        }
        let mut stack = self.lock();
        stack.layers.clear();
        (stack.width, stack.height) = self.source;
        *self.resolved.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub fn push(&self, adjustments: &MaskAdjustments, weights: Vec<f32>) {
        self.push_weights(adjustments, weights.into());
    }

    /// [`Self::push`] for a selection plane of `len` weights the device mask
    /// row computed: it stays on the device.
    #[cfg(feature = "gpu")]
    pub(crate) fn push_device(
        &self,
        ctx: &crate::gpu::context::GpuContext,
        adjustments: &MaskAdjustments,
        plane: Arc<wgpu::Buffer>,
        len: usize,
    ) {
        self.push_weights(
            adjustments,
            Weights::Device {
                plane,
                len,
                generation: ctx.generation,
            },
        );
    }

    fn push_weights(&self, adjustments: &MaskAdjustments, weights: Weights) {
        if !self.active {
            return;
        }
        let resolved = resolve(adjustments);
        self.lock().layers.push(Layer {
            weights,
            tables: resolved.as_ref().map(|(tables, _)| tables.clone()),
            refine_saturation: resolved.map_or(100.0, |(_, refine)| refine),
        });
    }

    pub fn snapshot(&self) -> Option<Stack> {
        self.active.then(|| self.lock().clone())
    }

    /// Record the geometry the frame's transform row resolved, so the
    /// selections cross the same transform instead of re-solving it. Called on
    /// the CPU arm, the arm that runs whenever the correction is solved from the
    /// frame's pixels (Upright auto).
    pub(crate) fn publish_geometry(&self, plan: ResolvedTransform) {
        if !self.active {
            return;
        }
        *self.resolved.lock().unwrap_or_else(PoisonError::into_inner) = Some(plan);
    }

    fn resolved_geometry(&self) -> Option<ResolvedTransform> {
        self.resolved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn dimensions(&self) -> (u32, u32) {
        let stack = self.lock();
        (stack.width, stack.height)
    }

    /// Carry the captured selections through the same geometry the frame took
    /// between the mask row and the display seam. The device arm runs the
    /// existing orientation/transform kernels; the CPU kernels are the atomic
    /// fallback for exactly the cases where the frame itself took them (no
    /// device, refused admission, upright-needs-pixels).
    pub fn apply_geometry(
        &self,
        orientation: Option<u16>,
        transform: &redlnx_common::TransformSettings,
        scale: crate::operators::detail::DetailScale,
    ) -> crate::Result<()> {
        if !self.active {
            return Ok(());
        }
        let resolved = self.resolved_geometry();
        // The frame's plan is already post-EXIF and carries the transposed native
        // extent; the capture's own copy is the raw extent, transposed here once.
        // The GPU arm never publishes a plan, so its fallback must transpose too.
        let native = resolved
            .as_ref()
            .and_then(ResolvedTransform::native)
            .or_else(|| {
                crate::operators::geometry::transform::transform_native(self.native, orientation)
            });
        #[cfg(feature = "gpu")]
        if self.transport_on_device(orientation, transform, scale, native) {
            return Ok(());
        }
        // A plan is usable only on the post-EXIF extent it was resolved against.
        // Preflight before any weight moves, so a refusal leaves the stack untouched.
        let (width, height) = self.dimensions();
        let post_exif = match orientation {
            Some(tag) => crate::operators::orientation::display_dimensions(width, height, tag),
            None => (width, height),
        };
        let plan = resolved.filter(|plan| plan.source_dimensions() == post_exif);
        if plan.is_none() && crate::operators::geometry::transform::upright_needs_pixels(transform)
        {
            return Err(crate::RenderError::Pipeline(
                "local curve selection transport: the frame's Upright-auto solution was not \
                 available, and re-solving it on the weight raster would misalign the selection"
                    .to_string(),
            ));
        }
        if let Some(tag) = orientation {
            self.map_weights(|image| crate::operators::orientation::apply(image, tag))?;
        }
        if let Some(plan) = plan {
            // Reuse the transform the frame resolved on its own buffer.
            self.map_weights(|image| {
                if transform.flip_horizontal {
                    crate::operators::orientation::apply(image, 2);
                }
                if transform.flip_vertical {
                    crate::operators::orientation::apply(image, 4);
                }
                plan.apply_warp_crop(image);
            })?;
            return Ok(());
        }
        // No usable frame plan. A manual transform is fully parameter-determined,
        // so re-resolving it on the weights is exact. Upright auto is not: re-solving
        // it on a grayscale weight raster would estimate a different geometry; the
        // preflight above already refused that case.
        self.map_weights(|image| {
            let _ = crate::operators::geometry::transform::apply_scaled_resolved(
                image, transform, scale, native,
            );
        })
    }

    /// `true` once every plane has been transported by the device kernels.
    /// Nothing is committed until all of them succeed, so a refusal leaves the
    /// pre-geometry selections intact for the CPU arm.
    #[cfg(feature = "gpu")]
    fn transport_on_device(
        &self,
        orientation: Option<u16>,
        transform: &redlnx_common::TransformSettings,
        scale: crate::operators::detail::DetailScale,
        native: Option<(u32, u32)>,
    ) -> bool {
        let Some(ctx) = crate::gpu::context::current() else {
            return false;
        };
        let mut stack = self.lock();
        let Some(runs) = crate::gpu::spatial::chain::plan_selection_geometry(
            orientation,
            transform,
            stack.width,
            stack.height,
            scale,
            native,
        ) else {
            return false;
        };
        if runs.is_empty() || stack.layers.is_empty() {
            return true;
        }
        let mut transported = Vec::with_capacity(stack.layers.len());
        let mut dimensions = (stack.width, stack.height);
        for layer in &stack.layers {
            match crate::gpu::spatial::ops::local_curves::transport_plane(
                &ctx,
                &layer.weights,
                (stack.width, stack.height),
                &runs,
            ) {
                Ok((plane, extent)) => {
                    dimensions = extent;
                    transported.push(Weights::Device {
                        plane,
                        len: extent.0 as usize * extent.1 as usize,
                        generation: ctx.generation,
                    });
                }
                Err(error) => {
                    redlnx_common::trace_event!(
                        "local_curve_selection_transport",
                        "error={}",
                        redlnx_common::trace::quoted(&error)
                    );
                    return false;
                }
            }
        }
        for (layer, weights) in stack.layers.iter_mut().zip(transported) {
            layer.weights = weights;
        }
        (stack.width, stack.height) = dimensions;
        true
    }

    fn lock(&self) -> MutexGuard<'_, Stack> {
        self.stack.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn map_weights(&self, apply: impl Fn(&mut LinearImage)) -> crate::Result<()> {
        let mut stack = self.lock();
        let hosts = stack
            .layers
            .iter()
            .map(|layer| layer.weights.host())
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                crate::RenderError::Pipeline(
                    "local curve selection transport: a device selection could not be read"
                        .to_string(),
                )
            })?;
        let (width, height) = (stack.width, stack.height);
        let mut output_dimensions = (width, height);
        for (layer, weights) in stack.layers.iter_mut().zip(hosts) {
            let mut image = LinearImage {
                width,
                height,
                pixels: weights.iter().map(|&weight| [weight; 3]).collect(),
            };
            apply(&mut image);
            output_dimensions = (image.width, image.height);
            layer.weights = Weights::Host(image.pixels.into_iter().map(|pixel| pixel[0]).collect());
        }
        (stack.width, stack.height) = output_dimensions;
        Ok(())
    }
}

fn mask_adjustments(mask: &redlnx_common::Mask) -> &MaskAdjustments {
    match mask {
        redlnx_common::Mask::Radial(mask) => &mask.adjustments,
        redlnx_common::Mask::Linear(mask) => &mask.adjustments,
        redlnx_common::Mask::Range(mask) => &mask.adjustments,
        redlnx_common::Mask::DepthRange(mask) => &mask.adjustments,
        redlnx_common::Mask::Brush(mask) => &mask.adjustments,
        redlnx_common::Mask::Combined(mask) => &mask.adjustments,
        redlnx_common::Mask::Subject(mask) => &mask.adjustments,
        redlnx_common::Mask::Sky(mask) => &mask.adjustments,
        redlnx_common::Mask::Background(mask) => &mask.adjustments,
    }
}

pub(crate) fn resolve(adjustments: &MaskAdjustments) -> Option<([Vec<f32>; 3], f32)> {
    let settings = settings(adjustments.curves.as_ref()?)?;
    let tables = super::point_curves::baked_channel_luts(&settings)?;
    Some((
        tables,
        adjustments.curve_refine_saturation.clamp(0.0, 100.0),
    ))
}

fn settings(payload: &LocalCurvePayload) -> Option<ToneCurveSettings> {
    let main = points(&payload.main);
    let red = points(&payload.red);
    let green = points(&payload.green);
    let blue = points(&payload.blue);
    if main.len() < 2 && red.len() < 2 && green.len() < 2 && blue.len() < 2 {
        return None;
    }
    let mut settings = ToneCurveSettings::default();
    if main.len() >= 2 {
        settings.point_curve = PointCurve {
            points: main,
            ..PointCurve::default()
        };
        settings.use_point_curve = true;
    }
    settings.rgb_curves = RGBToneCurves {
        red: channel_or_identity(red),
        green: channel_or_identity(green),
        blue: channel_or_identity(blue),
        link_channels: false,
    };
    Some(settings)
}

fn points(values: &[String]) -> Vec<ToneCurvePoint> {
    values
        .iter()
        .filter_map(|value| {
            let mut fields = value.split(',').map(str::trim);
            let x = fields.next()?.parse::<f32>().ok()?;
            let y = fields.next()?.parse::<f32>().ok()?;
            (x.is_finite() && y.is_finite()).then(|| ToneCurvePoint::new(x / 255.0, y / 255.0))
        })
        .collect()
}

fn channel_or_identity(points: Vec<ToneCurvePoint>) -> Vec<ToneCurvePoint> {
    if points.len() >= 2 {
        points
    } else {
        RGBToneCurves::default().red
    }
}

/// Whether the stack can be applied to `image` as it stands. A selection whose
/// geometry does not match the frame is a transport bug, not a silent partial
/// application: the whole row is refused before the first pixel moves.
pub(crate) fn engages(image: &LinearImage, stack: &Stack) -> bool {
    engages_extent(image.width, image.height, stack)
}

/// [`engages`] for a frame known by its extent: only the geometry decides.
pub(crate) fn engages_extent(width: u32, height: u32, stack: &Stack) -> bool {
    let pixel_count = (width as usize) * (height as usize);
    if !stack.is_active() || pixel_count == 0 {
        return false;
    }
    if (width, height) != (stack.width, stack.height)
        || stack
            .layers
            .iter()
            .any(|layer| layer.weights.len() != pixel_count)
    {
        tracing::warn!(
            frame = ?(width, height),
            selection = ?(stack.width, stack.height),
            "local curve selection geometry does not match the display seam; local curves skipped"
        );
        return false;
    }
    true
}

pub(crate) fn apply(image: &mut LinearImage, stack: &Stack) {
    if !engages(image, stack) {
        return;
    }
    let Some(weights) = stack
        .layers
        .iter()
        .map(|layer| layer.weights.host())
        .collect::<Option<Vec<_>>>()
    else {
        tracing::warn!("local curve selection could not be read; local curves skipped");
        return;
    };
    let base = image.clone();
    for (layer, weights) in stack.layers.iter().zip(&weights) {
        let mut candidate = base.clone();
        if let Some(tables) = &layer.tables {
            super::point_curves::apply_baked_channel_luts(&mut candidate, tables, false);
            let refine = layer.refine_saturation / 100.0;
            for ((pixel, original), &weight) in candidate
                .pixels
                .iter_mut()
                .zip(&base.pixels)
                .zip(weights.iter())
            {
                let weight = weight.clamp(0.0, 1.0);
                if weight <= 0.0 {
                    *pixel = *original;
                    continue;
                }
                let curved = refine_chroma(*original, *pixel, refine, stack.luma);
                for channel in 0..3 {
                    // The partial weight is spent here, once. The compositor
                    // below only decides how much of the lower stack survives.
                    pixel[channel] = if weight == 1.0 {
                        curved[channel]
                    } else {
                        original[channel] + weight * (curved[channel] - original[channel])
                    };
                }
            }
        }
        for (((out, original), curved), &weight) in image
            .pixels
            .iter_mut()
            .zip(&base.pixels)
            .zip(&candidate.pixels)
            .zip(weights.iter())
        {
            let weight = weight.clamp(0.0, 1.0);
            if weight <= 0.0 {
                continue;
            }
            for channel in 0..3 {
                // Same ordered layer compositor as scene-local masks. A neutral
                // upper mask therefore occludes a lower local curve.
                out[channel] =
                    curved[channel] + (1.0 - weight) * (out[channel] - original[channel]);
            }
        }
    }
}

fn refine_chroma(original: [f32; 3], curved: [f32; 3], amount: f32, luma: [f32; 3]) -> [f32; 3] {
    if amount >= 1.0 {
        return curved;
    }
    let original_y = original[0] * luma[0] + original[1] * luma[1] + original[2] * luma[2];
    let curved_y = curved[0] * luma[0] + curved[1] * luma[1] + curved[2] * luma[2];
    let delta = curved_y - original_y;
    let preserved = original.map(|channel| channel + delta);
    std::array::from_fn(|channel| {
        preserved[channel] + amount * (curved[channel] - preserved[channel])
    })
}

#[cfg(test)]
#[path = "local_tests.rs"]
mod tests;
