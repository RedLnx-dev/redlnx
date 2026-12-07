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
// wgpu compute port of the `geometry::lens` remap. The CPU operator is the
// reference. On the device: the per-pixel warp (radial distortion + per-channel
// lateral-CA Lanczos3 gather, `lens_pixel`) and the lensfun-PA de-vignetting
// gain. Everything parametric stays on the CPU and is shared: the slider→model
// mapping (`manual_remap_terms`, dims-only read), identity filters
// (`resolved_remap_terms`) and the crop-to-fill zoom (`fill_scale`). Two rows
// use this module: `lens_profile` (de-vignette → undistort+anti-TCA, with the
// measured Auto Lateral CA) and `lens_distortion_ca` (manual sliders). The
// gather cannot run in place, so the remap copies the resident buffer to a
// scratch source and writes back into `img.buf`.
//
// Parity is tolerance-based and geometry-aware: a 1-ULP difference in the
// sample coordinate (WGSL may fuse mul+add) moves the Lanczos3 output by
// ~∇I · ULP(coord), so the worst case is declared per input class in
// crates/render/tests/gpu_parity/.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use redlnx_common::{
    ChromaticAberrationSettings, LensCorrections, LensSpline, ManualLensCorrections,
};

use crate::operators::geometry::lens::{
    self, LateralCa, RadialDistortion, ResolvedLensCorrection, VignettingPa,
};
use crate::pipeline::LinearImage;

use super::super::super::context::{self, GpuContext};
use super::super::plumbing::{self, GpuImage, PassStep, make_step_params};

static GPU_PATH_LOGGED: OnceLock<()> = OnceLock::new();
static CPU_FALLBACK_LOGGED: OnceLock<()> = OnceLock::new();
static GPU_ERROR_LOGGED: OnceLock<()> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub(crate) enum VignetteModel {
    Pa(VignettingPa),
    Spline(LensSpline),
}

pub(crate) fn resolve_vignette(
    profile: &ResolvedLensCorrection,
    lc: &LensCorrections,
) -> Option<VignetteModel> {
    let strength = (lc.vignetting_amount / 100.0).clamp(0.0, 1.5);
    if let Some(curve) = profile.embedded.and_then(|embedded| embedded.vignetting) {
        return (strength > 0.0).then_some(VignetteModel::Spline(curve.scaled(strength)));
    }
    profile
        .vignetting
        .map(|vig| vig.scaled(strength))
        .filter(|vig| *vig != VignettingPa::IDENTITY)
        .map(VignetteModel::Pa)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LensTimings {
    pub upload: Duration,
    pub submit: Duration,
    pub readback: Duration,
}

/// Uniform mirror of lens_warp.wgsl's LensParams block.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Pod, Zeroable)]
struct LensParams {
    w: u32,
    h: u32,
    dist_kind: u32,
    ca_kind: u32,
    cx: f32,
    cy: f32,
    inv_half2: f32,
    zoom: f32,
    d0: f32,
    d1: f32,
    d2: f32,
    vignette_kind: u32,
    ca0: f32,
    ca1: f32,
    ca2: f32,
    ca3: f32,
    ca4: f32,
    ca5: f32,
    ox: f32,
    oy: f32,
    dist_curve: [[f32; 4]; 16],
    red_curve: [[f32; 4]; 16],
    blue_curve: [[f32; 4]; 16],
}

fn pack_curve(curve: LensSpline) -> [[f32; 4]; 16] {
    let mut packed = [[0.0; 4]; 16];
    for (index, slot) in packed.iter_mut().enumerate().take(curve.count as usize) {
        *slot = [curve.knots[index], curve.values[index], 0.0, 0.0];
    }
    packed[0][2] = curve.count as f32;
    packed
}

impl LensParams {
    fn with_distortion(mut self, dist: RadialDistortion) -> Self {
        match dist {
            RadialDistortion::Poly3 { k1 } => {
                self.dist_kind = 0;
                self.d0 = k1;
            }
            RadialDistortion::Poly5 { k1, k2 } => {
                self.dist_kind = 1;
                self.d0 = k1;
                self.d1 = k2;
            }
            RadialDistortion::PtLens { a, b, c } => {
                self.dist_kind = 2;
                self.d0 = a;
                self.d1 = b;
                self.d2 = c;
            }
            RadialDistortion::Spline(curve) => {
                self.dist_kind = 3;
                self.dist_curve = pack_curve(curve);
            }
        }
        self
    }

    fn with_ca(mut self, ca: LateralCa) -> Self {
        match ca {
            LateralCa::Linear { kr, kb } => {
                self.ca_kind = 0;
                self.ca0 = kr;
                self.ca1 = kb;
            }
            LateralCa::Poly3 {
                br,
                cr,
                vr,
                bb,
                cb,
                vb,
            } => {
                self.ca_kind = 1;
                self.ca0 = br;
                self.ca1 = cr;
                self.ca2 = vr;
                self.ca3 = bb;
                self.ca4 = cb;
                self.ca5 = vb;
            }
            LateralCa::Spline { red, blue } => {
                self.ca_kind = 2;
                self.red_curve = pack_curve(red);
                self.blue_curve = pack_curve(blue);
            }
        }
        self
    }
}

/// Preview economic-cut entry for the `lens_distortion_ca` row: mirrors
/// `geometry::lens::apply` (same slider→model mapping), then the GPU warp.
/// Returns `true` only when the GPU produced the result; otherwise the CPU row
/// runs on the untouched input.
pub fn try_apply_preview_distortion_ca(
    image: &mut LinearImage,
    manual: &ManualLensCorrections,
    ca: &ChromaticAberrationSettings,
) -> bool {
    let Some(ctx) = declared_context("lens distortion/CA") else {
        return false;
    };
    let Some((cx, cy, half, distortion, lateral_ca)) = lens::manual_remap_terms(image, manual, ca)
    else {
        return false; // identity — the CPU operator no-ops just as fast
    };
    run_remap(
        &ctx, image, cx, cy, half, distortion, lateral_ca, None, true,
    )
}

/// Preview economic-cut entry for the `lens_profile` row: mirrors
/// `geometry::lens::apply_profile`: de-vignette first (lensfun order), then
/// the undistort+anti-TCA warp, with the per-edit enable/scales applied at
/// develop time as on the CPU. Returns `true` only on full GPU success.
pub fn try_apply_preview_profile(
    image: &mut LinearImage,
    profile: Option<&ResolvedLensCorrection>,
    lc: &LensCorrections,
) -> bool {
    let Some(profile) = profile else {
        return false; // no resolved profile — the CPU row is a bit-exact no-op
    };
    if !lc.enable_profile_corrections {
        return false;
    }
    let w = image.width as usize;
    let h = image.height as usize;
    // Below the CPU remap's own guard every path is a (near) no-op — leave
    // the tiny frame to the CPU row rather than mirroring its split guards.
    if w < 4 || h < 4 {
        return false;
    }
    let vignetting = resolve_vignette(profile, lc);
    let (distortion, lateral_ca) = profile.remap_models(lc);
    let remap_terms = lens::resolved_remap_terms(w, h, distortion, lateral_ca);
    if vignetting.is_none() && remap_terms.is_none() {
        return false; // everything at identity — CPU no-ops just as fast
    }
    let Some(ctx) = declared_context("lens profile") else {
        return false;
    };
    match remap_terms {
        Some((cx, cy, half, distortion, lateral_ca)) => run_remap(
            &ctx,
            image,
            cx,
            cy,
            half,
            distortion,
            lateral_ca,
            vignetting,
            lc.auto_scale,
        ),
        None => run_remap(
            &ctx,
            image,
            0.0,
            0.0,
            1.0,
            RadialDistortion::Poly3 { k1: 0.0 },
            LateralCa::Linear { kr: 1.0, kb: 1.0 },
            vignetting,
            lc.auto_scale,
        ),
    }
}

/// The shared dispatch: optional de-vignette pass, then (when the models are
/// not both identity) the warp. `image` is written only after full success.
#[allow(clippy::too_many_arguments)] // remap terms + optional vignette, mirrors the CPU call shape
fn run_remap(
    ctx: &GpuContext,
    image: &mut LinearImage,
    cx: f32,
    cy: f32,
    half: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    vignetting: Option<VignetteModel>,
    auto_scale: bool,
) -> bool {
    match apply_terms(
        ctx, image, cx, cy, half, distortion, lateral_ca, vignetting, auto_scale,
    ) {
        Ok(_) => {
            GPU_PATH_LOGGED.get_or_init(|| {
                redlnx_common::trace_event!(
                    "preview_economic_lens_gpu",
                    "backend={} adapter={}",
                    redlnx_common::trace::quoted(&ctx.backend.to_string()),
                    redlnx_common::trace::quoted(&ctx.adapter_name.to_string())
                );
            });
            true
        }
        Err(err) => {
            if GPU_ERROR_LOGGED.set(()).is_ok() {
                tracing::warn!("preview economic lens GPU failed ({err}); falling back to CPU");
            } else {
                redlnx_common::trace_event!(
                    "gpu_lens_retry_failed",
                    "msg=\"gpu lens failed again ({err}), CPU fallback\""
                );
            }
            false
        }
    }
}

fn declared_context(label: &str) -> Option<context::GpuLease> {
    let ctx = context::current();
    if ctx.is_none() && !context::external_compute_paused() {
        CPU_FALLBACK_LOGGED.get_or_init(|| {
            redlnx_common::trace_event!(
                "preview_economic_cpu_path",
                "msg=\"preview economic {label}: CPU path (GPU context not initialized)\""
            );
        });
    }
    ctx
}

#[allow(clippy::too_many_arguments)] // remap terms + optional vignette, mirrors the CPU call shape
fn apply_terms(
    ctx: &GpuContext,
    image: &mut LinearImage,
    cx: f32,
    cy: f32,
    half: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    vignetting: Option<VignetteModel>,
    auto_scale: bool,
) -> Result<LensTimings, String> {
    let mut timings = LensTimings::default();
    if image.pixels.is_empty() {
        return Ok(timings);
    }
    let t = Instant::now();
    let gpu_img = GpuImage::upload(ctx, image)?;
    timings.upload = t.elapsed();
    let t = Instant::now();
    apply_terms_resident_with_auto_scale(
        ctx, &gpu_img, cx, cy, half, distortion, lateral_ca, vignetting, auto_scale, None,
    )?;
    timings.submit = t.elapsed();
    let t = Instant::now();
    gpu_img.download_into(ctx, image)?;
    timings.readback = t.elapsed();
    Ok(timings)
}

/// The canvas pixels the remap reads around an output pixel, at most, over the
/// whole `canvas`: the largest displacement of any channel's source from its
/// destination under the fill zoom (sampled on a grid and along the whole
/// border, where a radial model reaches its extremes), plus the Lanczos3
/// footprint (three pixels past the floor) and a margin. 0 = the remap is
/// identity; the de-vignette gain is pointwise.
pub(crate) fn remap_region_halo(
    canvas: (u32, u32),
    terms: (f32, f32, f32, RadialDistortion, LateralCa),
) -> u32 {
    remap_region_halo_with_auto_scale(canvas, terms, true)
}

pub(crate) fn remap_region_halo_with_auto_scale(
    canvas: (u32, u32),
    (cx, cy, half, distortion, lateral_ca): (f32, f32, f32, RadialDistortion, LateralCa),
    auto_scale: bool,
) -> u32 {
    let (w, h) = (canvas.0 as usize, canvas.1 as usize);
    if (distortion.is_near_identity() && lateral_ca.is_near_identity()) || w < 4 || h < 4 {
        return 0;
    }
    let inv_half2 = 1.0 / (half * half);
    let zoom = if auto_scale {
        lens::fill_scale(w, h, cx, cy, inv_half2, distortion)
    } else {
        1.0
    };
    let displacement = |x: f32, y: f32| -> f32 {
        let dvx = (x - cx) * zoom;
        let dvy = (y - cy) * zoom;
        let rn2 = (dvx * dvx + dvy * dvy) * inv_half2;
        let dfac = distortion.factor(rn2);
        lateral_ca
            .scale(rn2)
            .into_iter()
            .map(|chan| {
                let f = dfac * chan;
                ((cx + dvx * f) - x).abs().max(((cy + dvy * f) - y).abs())
            })
            .fold(0.0_f32, f32::max)
    };
    let (wf, hf) = ((w - 1) as f32, (h - 1) as f32);
    let mut worst = 0.0_f32;
    for i in 0..=128 {
        for j in 0..=128 {
            worst = worst.max(displacement(wf * i as f32 / 128.0, hf * j as f32 / 128.0));
        }
    }
    for x in 0..w {
        worst = worst
            .max(displacement(x as f32, 0.0))
            .max(displacement(x as f32, hf));
    }
    for y in 0..h {
        worst = worst
            .max(displacement(0.0, y as f32))
            .max(displacement(wf, y as f32));
    }
    worst.ceil() as u32 + 4
}

/// The lens correction of a mask's model input on a resident frame, in place:
/// the profile row (de-vignette, then undistort and anti-TCA) and the manual
/// distortion/CA row, in the order the host input runs
/// `geometry::lens::apply_profile` then `apply`, with the terms the chain
/// plans for its `lens_profile` and `lens_distortion_ca` rows.
pub(crate) fn apply_input_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    profile: Option<&ResolvedLensCorrection>,
    lc: &LensCorrections,
) -> Result<(), String> {
    let (width, height) = (gpu_img.width, gpu_img.height);
    if let Some(profile) = profile.filter(|_| lc.enable_profile_corrections) {
        let vignetting = resolve_vignette(profile, lc);
        let (distortion, lateral_ca) = profile.remap_models(lc);
        let terms =
            lens::resolved_remap_terms(width as usize, height as usize, distortion, lateral_ca);
        if vignetting.is_some() || terms.is_some() {
            let (cx, cy, half, distortion, lateral_ca) = terms.unwrap_or((
                0.0,
                0.0,
                1.0,
                RadialDistortion::Poly3 { k1: 0.0 },
                LateralCa::Linear { kr: 1.0, kb: 1.0 },
            ));
            apply_terms_resident_with_auto_scale(
                ctx,
                gpu_img,
                cx,
                cy,
                half,
                distortion,
                lateral_ca,
                vignetting,
                lc.auto_scale,
                None,
            )?;
        }
    }
    // The manual terms read the frame's dimensions only.
    let probe = LinearImage {
        width,
        height,
        pixels: Vec::new(),
    };
    if let Some((cx, cy, half, distortion, lateral_ca)) =
        lens::manual_remap_terms(&probe, &lc.manual, &lc.chromatic_aberration)
    {
        apply_terms_resident(
            ctx, gpu_img, cx, cy, half, distortion, lateral_ca, None, None,
        )?;
    }
    Ok(())
}

/// The resident-buffer warp (chaining convention): optional de-vignette pass,
/// then (when the models are not both identity) the remap, reading and
/// writing `img.buf` in place. The gather still needs its scratch source copy
/// (a scattered-gather resample cannot run in place).
#[allow(clippy::too_many_arguments)] // remap terms + optional vignette, mirrors the CPU call shape
pub(crate) fn apply_terms_resident(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    cx: f32,
    cy: f32,
    half: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    vignetting: Option<VignetteModel>,
    window: plumbing::CanvasWindow,
) -> Result<(), String> {
    apply_terms_resident_with_auto_scale(
        ctx, gpu_img, cx, cy, half, distortion, lateral_ca, vignetting, true, window,
    )
}

#[allow(clippy::too_many_arguments)] // same remap terms plus crop-to-fill toggle
pub(crate) fn apply_terms_resident_with_auto_scale(
    ctx: &GpuContext,
    gpu_img: &GpuImage,
    cx: f32,
    cy: f32,
    half: f32,
    distortion: RadialDistortion,
    lateral_ca: LateralCa,
    vignetting: Option<VignetteModel>,
    auto_scale: bool,
    window: plumbing::CanvasWindow,
) -> Result<(), String> {
    let n = (gpu_img.width as usize) * (gpu_img.height as usize);
    if n == 0 {
        return Ok(());
    }
    // The geometry is the canvas's (centre, fill zoom); the buffer is its
    // region at `origin` (see `lens_remap`).
    let (canvas, origin) = plumbing::window_of(window, gpu_img);
    let w = canvas.0 as usize;
    let h = canvas.1 as usize;
    let (ox, oy) = (origin.0 as f32, origin.1 as f32);
    let device = &ctx.device;
    let pl = plumbing::pipelines(ctx);
    let remap_active =
        !(distortion.is_near_identity() && lateral_ca.is_near_identity()) && w >= 4 && h >= 4;
    let dims = (gpu_img.width, gpu_img.height);

    if let Some(vig) = vignetting {
        // apply_devignetting_pa: frame-centred, not on the distortion centre.
        let vcx = (w as f32 - 1.0) * 0.5;
        let vcy = (h as f32 - 1.0) * 0.5;
        let inv_half2 = 1.0 / (vcx * vcx + vcy * vcy).max(1.0);
        let mut params = LensParams {
            w: dims.0,
            h: dims.1,
            cx: vcx,
            cy: vcy,
            inv_half2,
            ox,
            oy,
            ..LensParams::default()
        };
        match vig {
            VignetteModel::Pa(vig) => {
                params.d0 = vig.k1;
                params.d1 = vig.k2;
                params.d2 = vig.k3;
            }
            VignetteModel::Spline(curve) => {
                params.vignette_kind = 1;
                params.dist_curve = pack_curve(curve);
            }
        }
        let step = make_step_params(
            device,
            &pl.lens_devignette,
            &params,
            &[(2, &gpu_img.buf)],
            dims,
        )?;
        plumbing::submit_steps(ctx, &[step])?;
    }
    if remap_active {
        let inv_half2 = 1.0 / (half * half);
        let zoom = if auto_scale {
            lens::fill_scale(w, h, cx, cy, inv_half2, distortion)
        } else {
            1.0
        };
        // The gather needs an immutable source: copy the resident buffer to
        // a scratch and warp back into img.buf (residency preserved).
        let src = plumbing::rgba_scratch(device, n, "lens-src")?;
        plumbing::copy_buffer(
            ctx,
            &gpu_img.buf,
            &src,
            (n * std::mem::size_of::<[f32; 4]>()) as u64,
        );
        let params = LensParams {
            w: dims.0,
            h: dims.1,
            cx,
            cy,
            inv_half2,
            zoom,
            ox,
            oy,
            ..LensParams::default()
        }
        .with_distortion(distortion)
        .with_ca(lateral_ca);
        let steps: [PassStep; 1] = [make_step_params(
            device,
            &pl.lens_remap,
            &params,
            &[(1, &src), (2, &gpu_img.buf)],
            dims,
        )?];
        plumbing::submit_steps(ctx, &steps)?;
    }
    Ok(())
}
