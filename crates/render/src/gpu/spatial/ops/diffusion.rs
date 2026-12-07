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
use crate::color::{LUMA_B, LUMA_G, LUMA_R};
use crate::operators::effect::diffusion;
use bytemuck::{Pod, Zeroable};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Payload {
    pub params: diffusion::Params,
    window: plumbing::CanvasWindow,
}
impl Payload {
    pub(crate) fn new(params: diffusion::Params) -> Self {
        Self {
            params,
            window: None,
        }
    }
    pub(crate) fn in_window(
        self,
        canvas: (u32, u32),
        region: crate::frame_context::FrameRegion,
    ) -> Self {
        Self {
            window: Some((canvas, region)),
            ..self
        }
    }
    pub(crate) fn region_support(&self, canvas: (u32, u32)) -> (u32, u32) {
        let (narrow, broad) = diffusion::sigmas(canvas, self.params.size);
        let (halo, align) = plumbing::gaussian_support(broad);
        let narrow = match self.params.kind {
            diffusion::Kind::DarkOrton => return (halo, align),
            diffusion::Kind::Crisp => diffusion::high_pass_sigma(canvas),
            diffusion::Kind::ProMist => narrow,
        };
        let (nh, na) = plumbing::gaussian_support(narrow);
        (halo.max(nh), plumbing::lcm(align, na))
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    dims: [u32; 4],
    controls: [f32; 4],
    luma_amount: [f32; 4],
    exposure: [f32; 4],
}
static PIPELINES: crate::gpu::context::DeviceCell<[wgpu::ComputePipeline; 6]> =
    crate::gpu::context::DeviceCell::new();
/// `[prepare, compose]` per kind, in [`kind_index`] order.
fn pipelines(ctx: &GpuContext) -> &'static [wgpu::ComputePipeline; 6] {
    PIPELINES.get_or_init(ctx, || {
        let source = [
            include_str!("../shaders/effect_recipe.wgsl"),
            "\n",
            include_str!("../shaders/diffusion.wgsl"),
        ]
        .concat();
        let module = plumbing::module(&ctx.device, "diffusion", &source);
        [
            "prepare_soft",
            "compose_dark",
            "prepare_mist",
            "compose_mist",
            "prepare_crisp",
            "compose_crisp",
        ]
        .map(|entry| plumbing::pipeline(&ctx.device, &module, entry))
    })
}
fn kind_index(kind: diffusion::Kind) -> usize {
    match kind {
        diffusion::Kind::DarkOrton => 0,
        diffusion::Kind::ProMist => 2,
        diffusion::Kind::Crisp => 4,
    }
}
pub(super) fn warm(ctx: &GpuContext) {
    let _ = pipelines(ctx);
}

pub(crate) fn apply_resident(
    ctx: &GpuContext,
    frame: &GpuImage,
    payload: Payload,
) -> Result<(), String> {
    let dims = (frame.width, frame.height);
    let n = dims.0 as usize * dims.1 as usize;
    if n == 0 {
        return Ok(());
    }
    let len = n.checked_mul(3).ok_or("diffusion plane size overflow")?;
    let soft = plumbing::plane(&ctx.device, len, "diffusion-soft")?;
    let temp = plumbing::plane(&ctx.device, len, "diffusion-temp")?;
    let p = payload.params;
    let (canvas, _) = plumbing::window_of(payload.window, frame);
    let (narrow, broad) = diffusion::sigmas(canvas, p.size);
    // Pro-Mist blurs its highlights twice; Crisp blurs a second copy for its
    // High Pass. Each extra plane is bound after `soft` with its sigma.
    let extra: Vec<(plumbing::Plane, f32)> = match p.kind {
        diffusion::Kind::DarkOrton => Vec::new(),
        diffusion::Kind::ProMist => plumbing::planes::<2>(&ctx.device, len, "diffusion-light")?
            .into_iter()
            .zip([narrow, broad])
            .collect(),
        diffusion::Kind::Crisp => vec![(
            plumbing::plane(&ctx.device, len, "diffusion-fine")?,
            diffusion::high_pass_sigma(canvas),
        )],
    };
    let params = Params {
        dims: [dims.0, dims.1, 0, 0],
        controls: p.controls,
        luma_amount: [LUMA_R, LUMA_G, LUMA_B, p.amount],
        exposure: [p.ev_gain, 1.0 / p.ev_gain, p.linear_gain, p.threshold],
    };
    let pipes = pipelines(ctx);
    let first = kind_index(p.kind);
    let mut steps = Vec::new();
    let mut bindings = vec![(1, frame.buf.as_ref()), (2, &soft)];
    bindings.extend(
        extra
            .iter()
            .zip(3u32..)
            .map(|((plane, _), binding)| (binding, &**plane)),
    );
    steps.push(plumbing::make_step_params(
        &ctx.device,
        &pipes[first],
        &params,
        &bindings,
        dims,
    )?);
    let shared = plumbing::pipelines(ctx);
    let blurs = std::iter::once((&soft, broad)).chain(extra.iter().map(|(plane, s)| (plane, *s)));
    for (plane, sigma) in blurs {
        plumbing::push_gaussian_blur_layers(
            &mut steps,
            &ctx.device,
            shared,
            plane,
            &temp,
            dims,
            3,
            sigma,
        )?;
    }
    steps.push(plumbing::make_step_params(
        &ctx.device,
        &pipes[first + 1],
        &params,
        &bindings,
        dims,
    )?);
    plumbing::submit_steps(ctx, &steps)
}
