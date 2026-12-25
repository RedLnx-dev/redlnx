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
// The display tail is shared by offscreen goldens and the native surface.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use wgpu::util::DeviceExt;

use super::dither::DitherMode;
use super::frame::PresentReason;
use crate::gpu::context::GpuContext;
use crate::soft_proof::{self, ProofTable};

/// Image placement in physical pixels. Pixels inside [`ClipRect`] but outside
/// this rectangle use the draw's backdrop; pixels outside the clip stay clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImagePlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ImagePlacement {
    /// A placement no pixel falls in: a base draw with it is its backdrop
    /// alone, under overlays that each bring their own photograph.
    pub const NONE: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Opaque encoded-sRGB viewer fill. Surface clear remains the only transparent
/// state, so a backdrop cannot expose another window inside the viewer clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewerBackdrop {
    srgb8: [u8; 3],
}

impl ViewerBackdrop {
    pub const fn from_srgb8(srgb8: [u8; 3]) -> Self {
        Self { srgb8 }
    }

    fn encoded(self) -> [f32; 3] {
        self.srgb8.map(|channel| f32::from(channel) / 255.0)
    }
}

/// Which clipped pixels the draw marks. The frame, its scopes and exports are
/// untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClippingWarning {
    pub highlights: bool,
    pub shadows: bool,
}

/// Everything one draw needs beside the frame itself.
#[derive(Clone, Copy)]
pub struct SurfaceDraw<'a> {
    /// Clockwise photo footprint in frame-normalized coordinates, for crop editing.
    /// Pixels outside it use the viewer backdrop without altering the image buffer.
    pub source_quad: Option<[[f32; 2]; 4]>,
    pub placement: ImagePlacement,
    pub clip: ClipRect,
    pub surface_width: u32,
    pub surface_height: u32,
    /// Ephemeral viewer rotation: only the surface sampling turns, the resident
    /// frame stays, so rotating never re-renders the pipeline.
    pub rotation_degrees: f32,
    pub dither: DitherMode,
    pub cm: Option<[[f32; 3]; 3]>,
    pub backdrop: Option<ViewerBackdrop>,
    pub clipping: ClippingWarning,
    /// The soft proof table of the base frame's primaries.
    pub proof: Option<&'a ProofTable>,
    /// Width in surface pixels of the stripes the marks are drawn in.
    pub stripe: u32,
}

/// A device texture drawn over the base frame in the same pass, in order. Used
/// for a viewport refinement: the base is the full canvas at the resident tier,
/// the overlay its region, so the small buffer is never stretched over the
/// whole photo. Pixels outside the overlay's placement are discarded, not
/// filled with the backdrop.
#[derive(Clone, Copy)]
pub struct OverlayDraw<'a> {
    pub frame: &'a crate::gpu::spatial::GpuImage,
    pub placement: ImagePlacement,
    /// Scissor for this layer alone, intersected with the draw's clip; `None`
    /// keeps the draw's clip. A before/after split or side-by-side pane shows
    /// the layer on one side.
    pub clip: Option<ClipRect>,
    /// This layer's monitor matrix: each layer may carry its own primaries.
    pub cm: Option<[[f32; 3]; 3]>,
    /// This layer's soft proof table, for the same primaries.
    pub proof: Option<&'a ProofTable>,
}

impl OverlayDraw<'_> {
    fn scissor(&self, clip: ClipRect) -> Option<ClipRect> {
        let Some(own) = self.clip else {
            return Some(clip);
        };
        let x0 = clip.x.max(own.x);
        let y0 = clip.y.max(own.y);
        let x1 = (clip.x + clip.width).min(own.x.saturating_add(own.width));
        let y1 = (clip.y + clip.height).min(own.y.saturating_add(own.height));
        (x1 > x0 && y1 > y0).then(|| ClipRect {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuParams {
    frame_w: u32,
    frame_h: u32,
    dither_mode: u32,
    cm_present: u32,
    surface_w: u32,
    surface_h: u32,
    img_x: i32,
    img_y: i32,
    img_w: u32,
    img_h: u32,
    m00: f32,
    m01: f32,
    m02: f32,
    m10: f32,
    m11: f32,
    m12: f32,
    m20: f32,
    m21: f32,
    m22: f32,
    /// 1 = overlay layer: outside the placement rect the pixel is discarded so
    /// the base beneath survives. 0 = the ordinary frame, backdrop outside.
    overlay: u32,
    rotation: [f32; 4],
    backdrop: [f32; 4],
    source_quad: [[f32; 4]; 4],
    clipping: [u32; 4],
}

impl GpuParams {
    fn new(frame: (u32, u32), draw: &SurfaceDraw<'_>, overlay: bool) -> Self {
        let (cm_present, m) = match draw.cm {
            Some(m) => (1_u32, m),
            None => (0_u32, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
        };
        let radians = draw.rotation_degrees.to_radians();
        let thresholds = crate::scope_readout::srgb_code_thresholds();
        Self {
            frame_w: frame.0,
            frame_h: frame.1,
            dither_mode: match draw.dither {
                DitherMode::Off => 0,
                DitherMode::InterleavedGradient => 1,
                DitherMode::OrderedBayer8 => 2,
            },
            cm_present,
            surface_w: draw.surface_width,
            surface_h: draw.surface_height,
            img_x: draw.placement.x,
            img_y: draw.placement.y,
            img_w: draw.placement.width,
            img_h: draw.placement.height,
            m00: m[0][0],
            m01: m[0][1],
            m02: m[0][2],
            m10: m[1][0],
            m11: m[1][1],
            m12: m[1][2],
            m20: m[2][0],
            m21: m[2][1],
            m22: m[2][2],
            overlay: u32::from(overlay),
            source_quad: draw.source_quad.unwrap_or([[0.0, 0.0]; 4]).map(|p| {
                [
                    p[0],
                    p[1],
                    if draw.source_quad.is_some() { 1.0 } else { 0.0 },
                    0.0,
                ]
            }),
            rotation: [
                radians.cos(),
                radians.sin(),
                thresholds[usize::from(crate::scope_readout::BLACK_CODE)],
                thresholds[254],
            ],
            backdrop: draw
                .backdrop
                .map(ViewerBackdrop::encoded)
                .map(|rgb| [rgb[0], rgb[1], rgb[2], 1.0])
                .unwrap_or([0.0; 4]),
            clipping: [
                u32::from(draw.clipping.highlights),
                u32::from(draw.clipping.shadows),
                u32::from(draw.proof.is_some()),
                draw.stripe.max(1),
            ],
        }
    }
}

/// The 8-bit UNORM formats the presenter accepts, in preference order. Both
/// are non-sRGB: the OETF lives in the shader, exactly once.
pub const SURFACE_FORMATS: [wgpu::TextureFormat; 2] = [
    wgpu::TextureFormat::Bgra8Unorm,
    wgpu::TextureFormat::Rgba8Unorm,
];

/// Deterministic pick from the surface's real capability list: the first of
/// [`SURFACE_FORMATS`] the surface advertises. `None` requests typed fallback.
pub fn choose_surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    SURFACE_FORMATS
        .iter()
        .find(|f| formats.contains(f))
        .copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceConfig {
    pub format: wgpu::TextureFormat,
    pub present_mode: wgpu::PresentMode,
    pub alpha_mode: wgpu::CompositeAlphaMode,
}

pub fn choose_surface_config(caps: &wgpu::SurfaceCapabilities) -> Option<SurfaceConfig> {
    let format = choose_surface_format(&caps.formats)?;
    let present_mode = [
        wgpu::PresentMode::Fifo,
        wgpu::PresentMode::AutoVsync,
        wgpu::PresentMode::Mailbox,
        wgpu::PresentMode::Immediate,
    ]
    .into_iter()
    .find(|mode| caps.present_modes.contains(mode))?;
    let alpha_mode = [
        wgpu::CompositeAlphaMode::Opaque,
        wgpu::CompositeAlphaMode::PreMultiplied,
        wgpu::CompositeAlphaMode::PostMultiplied,
        wgpu::CompositeAlphaMode::Auto,
    ]
    .into_iter()
    .find(|mode| caps.alpha_modes.contains(mode))?;
    Some(SurfaceConfig {
        format,
        present_mode,
        alpha_mode,
    })
}

struct DisplayPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// Bound where the draw proofs nothing; never sampled.
    no_proof: wgpu::TextureView,
    proof_sampler: wgpu::Sampler,
}

static DISPLAY_PIPELINES: crate::gpu::context::DeviceCell<
    Mutex<HashMap<wgpu::TextureFormat, &'static DisplayPipeline>>,
> = crate::gpu::context::DeviceCell::new();
static DISPLAY_WARMED: crate::gpu::context::DeviceCell<bool> =
    crate::gpu::context::DeviceCell::new();

/// Compile the display pipeline of a surface format, or the reason the driver
/// refused it: a surface without one can only show its clear colour.
pub fn ensure_pipeline(ctx: &GpuContext, format: wgpu::TextureFormat) -> Result<(), String> {
    pipeline(ctx, format).map(|_| ())
}

/// A refused pipeline is not cached: the next request compiles it again.
fn pipeline(
    ctx: &GpuContext,
    format: wgpu::TextureFormat,
) -> Result<&'static DisplayPipeline, String> {
    let cache = DISPLAY_PIPELINES.get_or_init(ctx, || Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = map.get(&format).copied() {
        return Ok(found);
    }
    let built = &*Box::leak(Box::new(build_pipeline(ctx, format)?));
    map.insert(format, built);
    Ok(built)
}

fn build_pipeline(
    ctx: &GpuContext,
    format: wgpu::TextureFormat,
) -> Result<DisplayPipeline, String> {
    // wgpu hands back an invalid pipeline when the backend refuses it and
    // reports the reason here only; a backend compile failure is `Internal`.
    let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let oom_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Internal);
    let module = ctx
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("redlnx-presenter-display"),
            source: wgpu::ShaderSource::Wgsl(
                super::display_transform_wgsl(include_str!("display.wgsl")).into(),
            ),
        });
    let bgl = ctx
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("redlnx-presenter-display-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
    let pl = ctx
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("redlnx-presenter-display-pl"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
    let pipeline = ctx
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("redlnx-presenter-display-rp"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
    let no_proof = ctx
        .device
        .create_texture(&soft_proof::texture_descriptor(1))
        .create_view(&wgpu::TextureViewDescriptor::default());
    let proof_sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("redlnx-soft-proof-sampler"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    // Scopes pop in reverse order. A refused shader also fails validation of
    // the pipeline built on it, so the validation error is named last.
    let internal = pollster::block_on(internal_scope.pop());
    let oom = pollster::block_on(oom_scope.pop());
    let validation = pollster::block_on(validation_scope.pop());
    if let Some(error) = internal.or(oom).or(validation) {
        return Err(format!("display pipeline refused for {format:?}: {error}"));
    }
    Ok(DisplayPipeline {
        pipeline,
        layout: bgl,
        no_proof,
        proof_sampler,
    })
}

/// Warm the display pipelines at startup so the first slider never compiles
/// WGSL: both accepted surface formats plus the offscreen golden target.
pub fn warm(ctx: &GpuContext) -> bool {
    *DISPLAY_WARMED.get_or_init(ctx, || warm_inner(ctx))
}

fn warm_inner(ctx: &GpuContext) -> bool {
    let image = crate::pipeline::LinearImage {
        width: 1,
        height: 1,
        pixels: vec![[0.0, 0.0, 0.0]],
    };
    let frame = match crate::gpu::spatial::GpuImage::upload(ctx, &image) {
        Ok(frame) => frame,
        Err(error) => {
            tracing::warn!("display pipeline warm upload failed: {error}");
            return false;
        }
    };
    let draw = SurfaceDraw {
        source_quad: None,
        placement: ImagePlacement {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        clip: ClipRect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        surface_width: 1,
        surface_height: 1,
        rotation_degrees: 0.0,
        dither: DitherMode::Off,
        cm: None,
        backdrop: None,
        clipping: ClippingWarning::default(),
        proof: None,
        stripe: 1,
    };
    for format in SURFACE_FORMATS {
        if let Err(error) = render_offscreen_format(ctx, &frame, format, &draw) {
            tracing::warn!("display pipeline warm submit failed for {format:?}: {error}");
            return false;
        }
    }
    true
}

/// Each overlay's bind group and scissor; a layer whose scissor misses the
/// draw's clip is skipped.
fn overlay_binds(
    ctx: &GpuContext,
    own: &DisplayPipeline,
    overlays: &[OverlayDraw<'_>],
    draw: &SurfaceDraw<'_>,
) -> Vec<(wgpu::BindGroup, ClipRect)> {
    overlays
        .iter()
        .filter_map(|layer| {
            let scissor = layer.scissor(draw.clip)?;
            let mut layer_draw = *draw;
            layer_draw.placement = layer.placement;
            layer_draw.source_quad = None;
            layer_draw.cm = layer.cm;
            layer_draw.proof = layer.proof;
            Some((
                bind_group(
                    ctx,
                    own,
                    layer.frame,
                    &GpuParams::new((layer.frame.width, layer.frame.height), &layer_draw, true),
                    layer.proof,
                ),
                scissor,
            ))
        })
        .collect()
}

fn bind_group(
    ctx: &GpuContext,
    own: &DisplayPipeline,
    frame: &crate::gpu::spatial::GpuImage,
    params: &GpuParams,
    proof: Option<&ProofTable>,
) -> wgpu::BindGroup {
    let proof = proof.map(|table| table.view(ctx));
    let uniforms = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("redlnx-presenter-display-params"),
            contents: bytemuck::bytes_of(params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("redlnx-presenter-display-bg"),
        layout: &own.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(
                    proof.as_ref().unwrap_or(&own.no_proof),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&own.proof_sampler),
            },
        ],
    })
}

/// Render the frame through the surface's fragment path into an offscreen
/// Rgba8Unorm target covering the whole surface; read back as RGBA8 (golden
/// harness).
pub fn render_offscreen(
    ctx: &GpuContext,
    frame: &crate::gpu::spatial::GpuImage,
    dither: DitherMode,
    cm: Option<[[f32; 3]; 3]>,
) -> Result<Vec<u8>, String> {
    let (width, height) = (frame.width, frame.height);
    let draw = SurfaceDraw {
        source_quad: None,
        placement: ImagePlacement {
            x: 0,
            y: 0,
            width,
            height,
        },
        clip: ClipRect {
            x: 0,
            y: 0,
            width,
            height,
        },
        surface_width: width,
        surface_height: height,
        rotation_degrees: 0.0,
        dither,
        cm,
        backdrop: None,
        clipping: ClippingWarning::default(),
        proof: None,
        stripe: 1,
    };
    render_offscreen_format(ctx, frame, wgpu::TextureFormat::Rgba8Unorm, &draw)
}

pub fn render_offscreen_format(
    ctx: &GpuContext,
    frame: &crate::gpu::spatial::GpuImage,
    format: wgpu::TextureFormat,
    draw: &SurfaceDraw<'_>,
) -> Result<Vec<u8>, String> {
    render_offscreen_format_layered(ctx, frame, &[], format, draw)
}

/// [`render_offscreen_format`] with overlays drawn over the base frame — the
/// offscreen window onto the same layered pass the surface runs.
pub fn render_offscreen_format_layered(
    ctx: &GpuContext,
    frame: &crate::gpu::spatial::GpuImage,
    overlays: &[OverlayDraw<'_>],
    format: wgpu::TextureFormat,
    draw: &SurfaceDraw<'_>,
) -> Result<Vec<u8>, String> {
    let own = pipeline(ctx, format)?;
    let base_bind = bind_group(
        ctx,
        own,
        frame,
        &GpuParams::new((frame.width, frame.height), draw, false),
        draw.proof,
    );
    let overlay_binds = overlay_binds(ctx, own, overlays, draw);
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("redlnx-presenter-display-target"),
        size: wgpu::Extent3d {
            width: draw.surface_width,
            height: draw.surface_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-presenter-display-encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("redlnx-presenter-display-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&own.pipeline);
        pass.set_bind_group(0, &base_bind, &[]);
        pass.set_scissor_rect(draw.clip.x, draw.clip.y, draw.clip.width, draw.clip.height);
        pass.draw(0..3, 0..1);
        for (bind, scissor) in &overlay_binds {
            pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    let bytes_per_row = draw.surface_width * 4;
    let padded = bytes_per_row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("redlnx-presenter-display-staging"),
        size: (padded * draw.surface_height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(draw.surface_height),
            },
        },
        wgpu::Extent3d {
            width: draw.surface_width,
            height: draw.surface_height,
            depth_or_array_layers: 1,
        },
    );
    ctx.queue.submit(Some(encoder.finish()));
    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    crate::gpu::context::wait_for_device(&ctx.device)?;
    let data = slice
        .get_mapped_range()
        .map_err(|error| format!("display readback range failed: {error}"))?
        .to_vec();
    staging.unmap();
    let mut logical = if padded == bytes_per_row {
        data
    } else {
        data.chunks_exact(padded as usize)
            .flat_map(|row| &row[..bytes_per_row as usize])
            .copied()
            .collect()
    };
    if format == wgpu::TextureFormat::Bgra8Unorm {
        for pixel in logical.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    Ok(logical)
}

/// Read a bounded rectangle of the display-ready frame through the same
/// CM/OETF/dither shader as the surface. Target and staging are at most 15×15:
/// no full-window allocation or download on pointer movement.
pub fn render_roi_format_layered(
    ctx: &GpuContext,
    frame: &crate::gpu::spatial::GpuImage,
    overlays: &[OverlayDraw<'_>],
    format: wgpu::TextureFormat,
    draw: &SurfaceDraw<'_>,
    origin: (u32, u32),
    extent: (u32, u32),
) -> Result<Vec<u8>, String> {
    if extent.0 == 0
        || extent.1 == 0
        || extent.0 > 15
        || extent.1 > 15
        || origin.0 > i32::MAX as u32
        || origin.1 > i32::MAX as u32
        || origin
            .0
            .checked_add(extent.0)
            .is_none_or(|end| end > draw.surface_width)
        || origin
            .1
            .checked_add(extent.1)
            .is_none_or(|end| end > draw.surface_height)
    {
        return Err("display ROI must fit the surface and be at most 15×15".into());
    }
    let shift = |placement: ImagePlacement| -> Result<ImagePlacement, String> {
        Ok(ImagePlacement {
            x: placement
                .x
                .checked_sub(origin.0 as i32)
                .ok_or("ROI X placement overflow")?,
            y: placement
                .y
                .checked_sub(origin.1 as i32)
                .ok_or("ROI Y placement overflow")?,
            ..placement
        })
    };
    // The clear outside the viewer clip is part of the display reference;
    // an ROI at the clip boundary must not paint those pixels as image/backdrop.
    let clipped_axis = |start: u32, size: u32, roi: u32, span: u32| {
        let end = roi + span;
        let lo = start.max(roi).min(end);
        let hi = start.saturating_add(size).min(end);
        (lo - roi, hi.saturating_sub(lo))
    };
    let (clip_x, clip_w) = clipped_axis(draw.clip.x, draw.clip.width, origin.0, extent.0);
    let (clip_y, clip_h) = clipped_axis(draw.clip.y, draw.clip.height, origin.1, extent.1);
    if clip_w == 0 || clip_h == 0 {
        return Ok(vec![0; (extent.0 * extent.1 * 4) as usize]);
    }
    let local = SurfaceDraw {
        placement: shift(draw.placement)?,
        clip: ClipRect {
            x: clip_x,
            y: clip_y,
            width: clip_w,
            height: clip_h,
        },
        surface_width: extent.0,
        surface_height: extent.1,
        ..*draw
    };
    let shifted_overlays = overlays
        .iter()
        .map(|layer| {
            shift(layer.placement).map(|placement| OverlayDraw {
                frame: layer.frame,
                placement,
                cm: layer.cm,
                proof: layer.proof,
                clip: layer.clip.map(|clip| {
                    let (x, width) = clipped_axis(clip.x, clip.width, origin.0, extent.0);
                    let (y, height) = clipped_axis(clip.y, clip.height, origin.1, extent.1);
                    ClipRect {
                        x,
                        y,
                        width,
                        height,
                    }
                }),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    render_offscreen_format_layered(ctx, frame, &shifted_overlays, format, &local)
}

/// The outcome of one surface draw. `Presented` is the only success; every
/// other variant is a typed downgrade reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceDrawOutcome {
    Presented,
    Refused(PresentReason),
}

fn configure_surface(
    ctx: &GpuContext,
    surface: &wgpu::Surface<'static>,
    config: &mut SurfaceConfig,
    width: u32,
    height: u32,
    reason: &'static str,
) -> Result<(), PresentReason> {
    let caps = surface.get_capabilities(&ctx.adapter);
    let Some(selected) = choose_surface_config(&caps) else {
        tracing::warn!(
            "presenter surface configure refused reason={} dimensions={}x{} alpha_modes={:?} config=none",
            reason,
            width.max(1),
            height.max(1),
            caps.alpha_modes,
        );
        return Err(PresentReason::FormatUnsupported);
    };
    redlnx_common::trace_event!(
        "presenter_surface_configure_reason",
        "msg=\"presenter surface configure reason={} dimensions={}x{} alpha_modes={:?} config={:?}\"",
        reason,
        width.max(1),
        height.max(1),
        caps.alpha_modes,
        selected
    );
    let validation_scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    surface.configure(
        &ctx.device,
        &wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: selected.format,
            width: width.max(1),
            height: height.max(1),
            present_mode: selected.present_mode,
            alpha_mode: selected.alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
            color_space: wgpu::SurfaceColorSpace::Auto,
        },
    );
    // Native error scopes resolve synchronously: the pop adds no GPU wait.
    if let Some(error) = pollster::block_on(validation_scope.pop()) {
        // A configure racing in-flight GPU work fails; the frame is refused and
        // the caller configures again before its next acquire. Logged once per
        // failing streak.
        if !CONFIGURE_FAILING.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "presenter surface configure failed reason={} dimensions={}x{}: {}",
                reason,
                width.max(1),
                height.max(1),
                error,
            );
        }
        return Err(PresentReason::SurfaceConfigure);
    }
    CONFIGURE_FAILING.store(false, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    tag_layer_srgb(surface);
    *config = selected;
    Ok(())
}

static CONFIGURE_FAILING: AtomicBool = AtomicBool::new(false);

/// wgpu leaves the CAMetalLayer colorspace nil for an sRGB surface, which turns
/// Core Animation colour matching off: the sRGB frame would reach a P3 screen as
/// P3 values. Tagged sRGB, ColorSync converts it to the screen's profile. Every
/// configure resets the colorspace, so this follows each one.
#[cfg(target_os = "macos")]
fn tag_layer_srgb(surface: &wgpu::Surface<'static>) {
    use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
    // SAFETY: the layer is retained by the wgpu surface and only its
    // colorspace changes; no handle escapes the guard.
    let Some(hal) = (unsafe { surface.as_hal::<wgpu::hal::api::Metal>() }) else {
        return;
    };
    // SAFETY: a CoreGraphics constant, valid for the process lifetime.
    let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
    hal.render_layer().lock().setColorspace(srgb.as_deref());
}

fn acquire_surface(
    ctx: &GpuContext,
    surface: &wgpu::Surface<'static>,
    config: &mut SurfaceConfig,
    width: u32,
    height: u32,
    configure_first: bool,
) -> Result<wgpu::SurfaceTexture, PresentReason> {
    if configure_first {
        configure_surface(ctx, surface, config, width, height, "initial-or-resize")?;
    }
    for attempt in 0..2 {
        let (kind, texture) = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => {
                (SurfaceAcquireKind::Success, Some(texture))
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                (SurfaceAcquireKind::Suboptimal, Some(texture))
            }
            wgpu::CurrentSurfaceTexture::Timeout => (SurfaceAcquireKind::Timeout, None),
            wgpu::CurrentSurfaceTexture::Occluded => (SurfaceAcquireKind::Occluded, None),
            wgpu::CurrentSurfaceTexture::Outdated => (SurfaceAcquireKind::Outdated, None),
            wgpu::CurrentSurfaceTexture::Lost => (SurfaceAcquireKind::Lost, None),
            wgpu::CurrentSurfaceTexture::Validation => (SurfaceAcquireKind::Validation, None),
        };
        match surface_acquire_action(kind, attempt) {
            SurfaceAcquireAction::Use => {
                return texture.ok_or(PresentReason::SurfaceValidation);
            }
            SurfaceAcquireAction::Reconfigure(reason) => {
                drop(texture);
                configure_surface(ctx, surface, config, width, height, reason)?;
            }
            SurfaceAcquireAction::Refuse(PresentReason::SurfaceValidation) => {
                tracing::error!(
                    "presenter surface acquisition validation failure dimensions={}x{} attempt={}",
                    width.max(1),
                    height.max(1),
                    attempt + 1,
                );
                return Err(PresentReason::SurfaceValidation);
            }
            SurfaceAcquireAction::Refuse(reason) => return Err(reason),
        }
    }
    Err(PresentReason::SurfaceLostTwice)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceAcquireKind {
    Success,
    Suboptimal,
    Timeout,
    Occluded,
    Outdated,
    Lost,
    Validation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceAcquireAction {
    Use,
    Reconfigure(&'static str),
    Refuse(PresentReason),
}

fn surface_acquire_action(kind: SurfaceAcquireKind, attempt: usize) -> SurfaceAcquireAction {
    match kind {
        SurfaceAcquireKind::Success => SurfaceAcquireAction::Use,
        SurfaceAcquireKind::Suboptimal if attempt == 0 => {
            SurfaceAcquireAction::Reconfigure("suboptimal")
        }
        SurfaceAcquireKind::Suboptimal => SurfaceAcquireAction::Use,
        SurfaceAcquireKind::Outdated if attempt == 0 => {
            SurfaceAcquireAction::Reconfigure("outdated")
        }
        SurfaceAcquireKind::Lost if attempt == 0 => SurfaceAcquireAction::Reconfigure("lost"),
        SurfaceAcquireKind::Outdated | SurfaceAcquireKind::Lost => {
            SurfaceAcquireAction::Refuse(PresentReason::SurfaceLostTwice)
        }
        SurfaceAcquireKind::Timeout | SurfaceAcquireKind::Occluded => {
            SurfaceAcquireAction::Refuse(PresentReason::SurfaceTransient)
        }
        SurfaceAcquireKind::Validation => {
            SurfaceAcquireAction::Refuse(PresentReason::SurfaceValidation)
        }
    }
}

/// Configure when requested, draw, and present: one clear, the base quad, then
/// each overlay quad in order, pixels outside its placement discarded. A first
/// Lost/Outdated reconfigures once; a second failure, OOM and device loss
/// return typed reasons. The caller owns the session downgrade; no retry loop
/// here.
#[allow(clippy::too_many_arguments)]
pub fn draw_to_surface_layered(
    ctx: &GpuContext,
    surface: &wgpu::Surface<'static>,
    config: &mut SurfaceConfig,
    frame: &crate::gpu::spatial::GpuImage,
    overlays: &[OverlayDraw<'_>],
    draw: &SurfaceDraw<'_>,
    configure_first: bool,
) -> SurfaceDrawOutcome {
    let _ = warm(ctx);
    let output = match acquire_surface(
        ctx,
        surface,
        config,
        draw.surface_width,
        draw.surface_height,
        configure_first,
    ) {
        Ok(output) => output,
        Err(reason) => return SurfaceDrawOutcome::Refused(reason),
    };
    let view = output
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let own = match pipeline(ctx, config.format) {
        Ok(own) => own,
        Err(error) => {
            tracing::error!("presenter surface draw refused: {error}");
            return SurfaceDrawOutcome::Refused(PresentReason::PipelineUnavailable);
        }
    };
    let base_bind = bind_group(
        ctx,
        own,
        frame,
        &GpuParams::new((frame.width, frame.height), draw, false),
        draw.proof,
    );
    let overlay_binds = overlay_binds(ctx, own, overlays, draw);
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-presenter-surface-encoder"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("redlnx-presenter-surface-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&own.pipeline);
        pass.set_bind_group(0, &base_bind, &[]);
        pass.set_scissor_rect(draw.clip.x, draw.clip.y, draw.clip.width, draw.clip.height);
        pass.draw(0..3, 0..1);
        for (bind, scissor) in &overlay_binds {
            pass.set_scissor_rect(scissor.x, scissor.y, scissor.width, scissor.height);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    ctx.queue.submit(Some(encoder.finish()));
    ctx.queue.present(output);
    SurfaceDrawOutcome::Presented
}

pub fn clear_surface(
    ctx: &GpuContext,
    surface: &wgpu::Surface<'static>,
    config: &mut SurfaceConfig,
    width: u32,
    height: u32,
) -> SurfaceDrawOutcome {
    let output = match acquire_surface(ctx, surface, config, width, height, true) {
        Ok(output) => output,
        Err(reason) => return SurfaceDrawOutcome::Refused(reason),
    };
    let view = output
        .texture
        .create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("redlnx-presenter-clear-encoder"),
        });
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("redlnx-presenter-clear-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }
    ctx.queue.submit(Some(encoder.finish()));
    ctx.queue.present(output);
    SurfaceDrawOutcome::Presented
}
