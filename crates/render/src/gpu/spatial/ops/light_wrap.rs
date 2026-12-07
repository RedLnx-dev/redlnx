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

use super::super::super::context::GpuContext;
use super::super::plumbing::{self, GpuImage};
use super::masks::MaskGpuPlan;
use crate::operators::{detail::DetailScale, effect::light_wrap};
use bytemuck::{Pod, Zeroable};
use redlnx_common::{LightWrapSettings, Mask};

#[derive(Clone, Debug)]
pub(crate) struct Payload {
    pub selection: MaskGpuPlan,
    size: f32,
    amount: f32,
}
pub(crate) fn resolve(
    p: &LightWrapSettings,
    masks: &[Mask],
    scale: DetailScale,
    orientation: Option<u16>,
) -> Option<Payload> {
    if light_wrap::is_identity(p) {
        return None;
    }
    let mask = masks
        .iter()
        .find(|mask| crate::operators::masks::mask_id(mask) == p.mask_id)?;
    Some(Payload {
        selection: MaskGpuPlan::selection(mask, scale, orientation),
        size: p.size,
        amount: crate::operators::effect::diffusion::unit(p.strength) * 2.0,
    })
}
impl Payload {
    pub(crate) fn region_support(&self, canvas: (u32, u32)) -> Option<(u32, u32)> {
        let (halo, align) = self.selection.selection_region_support(canvas)?;
        let (blur, ba) = plumbing::gaussian_support(light_wrap::sigma(canvas, self.size));
        Some((halo.checked_add(blur)?, plumbing::lcm(align, ba)))
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    amount: [f32; 4],
}
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 2]> =
    crate::gpu::context::DeviceCell::new();
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 2] {
    PIPELINES.get_or_init(ctx, || {
        let module = plumbing::module(
            &ctx.device,
            "light-wrap",
            include_str!("../shaders/light_wrap.wgsl"),
        );
        ["prepare", "compose"].map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}
pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    p: &Payload,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let n = dims.0 as usize * dims.1 as usize;
    if n == 0 {
        return Ok(());
    }
    let Some(weights) = super::masks::selection_weights(ctx, frame, &p.selection)? else {
        return Ok(());
    };
    let len = n.checked_mul(4).ok_or("light wrap plane size overflow")?;
    let planes = plumbing::planes::<2>(&ctx.device, len, "light-wrap")?;
    let params = Params {
        dims: [dims.0, dims.1, 0, 0],
        amount: [p.amount, 0.0, 0.0, 0.0],
    };
    let bindings = [
        (1, frame.buf.as_ref()),
        (2, weights.as_ref()),
        (3, &planes[0]),
    ];
    let mut steps = vec![plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[0],
        &params,
        &bindings,
        dims,
    )?];
    let (canvas, _) = plumbing::window_of(p.selection.window, frame);
    plumbing::push_gaussian_blur_layers(
        &mut steps,
        &ctx.device,
        plumbing::pipelines(ctx),
        &planes[0],
        &planes[1],
        dims,
        4,
        light_wrap::sigma(canvas, p.size),
    )?;
    steps.push(plumbing::make_step_params(
        &ctx.device,
        &pipelines(ctx)[1],
        &params,
        &bindings,
        dims,
    )?);
    plumbing::submit_steps(ctx, &steps)
}
