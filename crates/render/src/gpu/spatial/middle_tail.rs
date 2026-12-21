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
// Planner for the MiddleTail rows, walked in `OPERATOR_CHAIN` order.
// CPU-only rows split runs at their exact pipeline position; identity rows do not;
// a row with no device arm closes the run and stays on the CPU at its place.
// Export geometry is resolved from edit and EXIF context into standalone transitions.
// Preview callers supply the checkpoint geometry; context-free callers keep conservative boundaries.

use redlnx_common::DevelopSettings;

use crate::op_table::Cut;
use crate::operators::detail::{DetailScale, sharpening_native::NativeDetailRoute};

use super::chain::{ChainPlan, ChainRun, OpPayload, RowPlan, place};
use super::{
    bloom_gpu, calibration_gpu, camera_profile_gpu, color_grading_gpu, colorist_gpu,
    contrast_equalizer_gpu, film_simulation_gpu, grain_gpu, halation_gpu, hsl_gpu, orientation_gpu,
    soften_gpu, transform_gpu, vibrance_saturation_gpu, vignette_gpu,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GeometryCtx {
    pub exif_orientation: Option<u16>,
    pub width: u32,
    pub height: u32,
    /// Raw native extent, measured before EXIF orientation. The transform
    /// boundary transposes it into the post-EXIF frame; `None` = reconstruct.
    pub native: Option<(u32, u32)>,
}

/// Where a truncated plan ends: the frozen sources Point Color measures, and
/// the colours the colour rows and the Colorist read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    Complete,
    BeforeColourRows,
    BeforeColorist,
    BeforePointColor,
    AfterPointColor,
    BeforeMasks,
}

impl Stop {
    /// The row a truncated plan ends before.
    fn first_left_out(self) -> Option<&'static str> {
        match self {
            Self::Complete => None,
            Self::BeforeColourRows => Some("hsl"),
            Self::BeforeColorist => Some("colorist"),
            Self::BeforePointColor => Some("point_color"),
            Self::AfterPointColor => Some("film_sim"),
            Self::BeforeMasks => Some("masks"),
        }
    }
}

pub(super) struct AppendCtx {
    pub geometry: Option<GeometryCtx>,
    pub sharpening_route: NativeDetailRoute,
    pub stop: Stop,
}

fn boundary(cur: &mut ChainRun, runs: &mut Vec<ChainRun>) {
    if !cur.is_empty() {
        runs.push(std::mem::take(cur));
    }
}

pub(super) fn append(
    adj: &DevelopSettings,
    scale: DetailScale,
    cur: &mut ChainRun,
    runs: &mut Vec<ChainRun>,
    breaks_before: &mut Vec<&'static str>,
    ctx: AppendCtx,
) {
    // The context's native extent is the raw one; the crop spans read the
    // post-EXIF frame, so transpose it once, here, before either the CPU or
    // the GPU arm consumes it.
    let mut geometry = ctx.geometry.map(|mut geometry| {
        geometry.native = crate::operators::geometry::transform::transform_native(
            geometry.native,
            geometry.exif_orientation,
        );
        geometry
    });
    let stop = ctx.stop.first_left_out();
    for (_, op) in crate::op_table::rows_of(Cut::MiddleTail) {
        if Some(op.name) == stop {
            boundary(cur, runs);
            return;
        }
        let plan = middle_tail_row(op.name, adj, scale, &ctx, &mut geometry);
        place(op.name, plan, adj, cur, runs, breaks_before);
    }
}

/// The device arm of one MiddleTail row. `None` = no arm for this row, or a
/// geometry row planned without geometry.
fn middle_tail_row(
    row: &str,
    adj: &DevelopSettings,
    scale: DetailScale,
    ctx: &AppendCtx,
    geometry: &mut Option<GeometryCtx>,
) -> Option<RowPlan> {
    match row {
        "contrast_eq" => {
            let params = crate::op_table::contrast_equalizer_params(adj);
            if let Some(payload) = contrast_equalizer_gpu::resolve(params) {
                return Some(RowPlan::Op(OpPayload::ContrastEqualizer(payload)));
            }
        }
        "spot_retouch" => {
            if let Some(payload) = super::ops::retouch::resolve(
                &adj.spots,
                &adj.transform,
                scale,
                ctx.geometry.and_then(|geometry| geometry.exif_orientation),
            ) {
                return Some(RowPlan::Op(OpPayload::Retouch(payload)));
            }
        }
        "camera_profile_lightness" => {
            let baseline = crate::operators::colour::camera_profile::baseline_from_profile(
                &adj.camera_profile,
            );
            if let Some(payload) =
                camera_profile_gpu::resolve_lightness_exposure(baseline, adj.exposure)
            {
                return Some(RowPlan::Op(OpPayload::ProfileLightness(payload)));
            }
        }
        "vibrance_sat" => {
            let vibrance = crate::operators::basic::vibrance_saturation::VibranceSaturationParams {
                vibrance: adj.vibrance as f32 / 100.0,
                saturation: adj.saturation as f32 / 100.0,
            };
            if let Some(payload) = vibrance_saturation_gpu::resolve(vibrance) {
                return Some(RowPlan::Op(OpPayload::VibranceSaturation(payload)));
            }
        }
        "hsl" => {
            if let Some(payload) =
                hsl_gpu::resolve_modes(&adj.hsl, &adj.hsl_perceptual, scale, adj.exposure)
            {
                return Some(RowPlan::Op(OpPayload::Hsl(payload)));
            }
        }
        "calibration" => {
            if let Some(payload) = calibration_gpu::resolve(&adj.calibration) {
                return Some(RowPlan::Op(OpPayload::Calibration(payload)));
            }
        }
        "colorist" => {
            if let Some(payload) = colorist_gpu::resolve(&adj.colorist, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Colorist(payload)));
            }
        }
        "color_grading" => {
            let grading =
                crate::operators::colour::color_grading::ColorGradingParams::from_adjustments(adj);
            if !adj.is_toned()
                && let Some(payload) =
                    color_grading_gpu::resolve_with_skin(grading, adj.exposure, adj.colorist.skin)
            {
                return Some(RowPlan::Op(OpPayload::ColorGrading(Box::new(payload))));
            }
        }
        "point_color" => {
            let point_colors = crate::operators::colour::native_point_color::resolve(
                &crate::operators::colour::crs_point_color::frame_samples(adj),
            );
            if point_colors.iter().any(|sample| sample.color_active) {
                return Some(RowPlan::Op(OpPayload::PointColor(point_colors)));
            }
        }
        "film_sim" => {
            if let Some(payload) = film_simulation_gpu::resolve(
                crate::operators::film_simulation::effective_simulation(adj),
                adj.film_simulation_strength,
                adj.convert_to_grayscale,
            ) {
                return Some(RowPlan::Op(OpPayload::FilmSimulation(payload)));
            }
        }
        // Toning must follow the monochrome film conversion, including Acros presets.
        "color_grading_toned" => {
            let grading =
                crate::operators::colour::color_grading::ColorGradingParams::from_adjustments(adj);
            if adj.is_toned()
                && let Some(payload) = color_grading_gpu::resolve(grading, adj.exposure)
            {
                return Some(RowPlan::Op(OpPayload::ColorGrading(Box::new(payload))));
            }
        }
        "soften" => {
            if let Some(payload) = soften_gpu::resolve(&adj.soften, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Soften(payload)));
            }
        }
        "bloom" => {
            if let Some(payload) = bloom_gpu::resolve(&adj.bloom, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Bloom(payload)));
            }
        }
        "halation" => {
            let settings = crate::operators::effect::halation::of(adj);
            if let Some(payload) = halation_gpu::resolve(&settings, scale, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Halation(payload)));
            }
        }
        "anamorphic" => {
            if let Some(payload) = super::ops::anamorphic::resolve(&adj.anamorphic, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Anamorphic(payload)));
            }
        }
        "pro_mist" => {
            if let Some(p) = crate::operators::effect::diffusion::mist(&adj.pro_mist, adj.exposure)
            {
                return Some(RowPlan::Op(OpPayload::ProMist(
                    super::ops::diffusion::Payload::new(p),
                )));
            }
        }
        "dark_orton" => {
            if let Some(p) =
                crate::operators::effect::diffusion::dark(&adj.dark_orton, adj.exposure)
            {
                return Some(RowPlan::Op(OpPayload::DarkOrton(
                    super::ops::diffusion::Payload::new(p),
                )));
            }
        }
        "crisp" => {
            if let Some(p) = crate::operators::effect::diffusion::crisp(&adj.crisp, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Crisp(
                    super::ops::diffusion::Payload::new(p),
                )));
            }
        }
        "light_wrap" => {
            if let Some(p) = super::ops::light_wrap::resolve(
                &adj.light_wrap,
                &adj.masks,
                scale,
                ctx.geometry.and_then(|g| g.exif_orientation),
            ) {
                return Some(RowPlan::Op(OpPayload::LightWrap(p)));
            }
        }
        "grain" => {
            if let Some(payload) = grain_gpu::resolve(&adj.grain, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Grain(payload)));
            }
        }
        "lens_blur" => {
            if let Some(payload) =
                super::ops::lens_blur::resolve(adj.lens_blur.as_ref(), scale.factor())
            {
                return Some(RowPlan::Op(OpPayload::LensBlur(payload)));
            }
        }
        "masks" => {
            if let Some(mut plan) = super::ops::masks::MaskGpuPlan::resolve(
                &adj.masks,
                scale,
                ctx.geometry.and_then(|geometry| geometry.exif_orientation),
            ) {
                plan.keeps_colours = crate::op_table::keeps_selection_colours(adj);
                return Some(RowPlan::Op(OpPayload::Masks(plan)));
            }
        }
        "capture_sharpen_late" => {
            if !adj.capture_sharpen.early_pipeline {
                let params =
                    crate::operators::detail::capture_sharpen::CaptureSharpenParams::from_settings(
                        &adj.capture_sharpen,
                    );
                if !crate::operators::detail::capture_sharpen::is_identity(&params) {
                    return Some(RowPlan::Op(OpPayload::CaptureSharpen { params, scale }));
                }
            }
        }
        "sharpening" => {
            let sharpening = crate::op_table::sharpening_params(adj);
            if !crate::operators::detail::sharpening::is_identity(&sharpening) {
                return Some(RowPlan::Op(OpPayload::Sharpen {
                    params: sharpening,
                    scale,
                    route: ctx.sharpening_route.clone(),
                    window: None,
                }));
            }
        }
        "orientation" => {
            let geometry = geometry.as_mut()?;
            if let Some(payload) =
                orientation_gpu::resolve(geometry.exif_orientation, geometry.width, geometry.height)
            {
                geometry.width = payload.output_dimensions().0;
                geometry.height = payload.output_dimensions().1;
                return Some(RowPlan::Alone(OpPayload::Orientation(payload)));
            }
        }
        "transform" => {
            let geometry = geometry.as_ref()?;
            match transform_gpu::resolve(
                &adj.transform,
                geometry.width,
                geometry.height,
                scale,
                geometry.native,
            ) {
                transform_gpu::Resolution::Identity => {}
                transform_gpu::Resolution::Gpu(payload) => {
                    return Some(RowPlan::Alone(OpPayload::Transform(Box::new(payload))));
                }
                transform_gpu::Resolution::Cpu => return Some(RowPlan::Cpu),
            }
        }
        "output_sharpen" => {
            if !crate::operators::output_sharpen::is_identity(&adj.output_sharpening) {
                return Some(RowPlan::Op(OpPayload::OutputSharpen {
                    params: adj.output_sharpening,
                    scale,
                }));
            }
        }
        "vignette" => {
            if let Some(payload) = vignette_gpu::resolve(&adj.post_crop_vignette, adj.exposure) {
                return Some(RowPlan::Op(OpPayload::Vignette(payload)));
            }
        }
        _ => return None,
    }
    Some(RowPlan::Identity)
}

pub fn plan(adj: &DevelopSettings, detail_scale: f32) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
        None,
        Stop::Complete,
    )
}

pub fn plan_with_geometry(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        crate::operators::detail::sharpening_native::NativeDetailRoute::Standard,
        Some(geometry),
        Stop::Complete,
    )
}

pub fn plan_with_sharpening(
    adj: &DevelopSettings,
    detail_scale: f32,
    sharpening_route: crate::operators::detail::sharpening_native::NativeDetailRoute,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        sharpening_route,
        Some(geometry),
        Stop::Complete,
    )
}

pub(crate) fn plan_before_masks(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        NativeDetailRoute::Standard,
        Some(geometry),
        Stop::BeforeMasks,
    )
}

pub(crate) fn plan_before_colour_rows(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        NativeDetailRoute::Standard,
        Some(geometry),
        Stop::BeforeColourRows,
    )
}

pub(crate) fn plan_before_colorist(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        NativeDetailRoute::Standard,
        Some(geometry),
        Stop::BeforeColorist,
    )
}

pub(crate) fn plan_before_point_color(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        NativeDetailRoute::Standard,
        Some(geometry),
        Stop::BeforePointColor,
    )
}

pub(crate) fn plan_after_point_color(
    adj: &DevelopSettings,
    detail_scale: f32,
    geometry: GeometryCtx,
) -> ChainPlan {
    plan_configured(
        adj,
        detail_scale,
        NativeDetailRoute::Standard,
        Some(geometry),
        Stop::AfterPointColor,
    )
}

fn plan_configured(
    adj: &DevelopSettings,
    detail_scale: f32,
    sharpening_route: crate::operators::detail::sharpening_native::NativeDetailRoute,
    geometry: Option<GeometryCtx>,
    stop: Stop,
) -> ChainPlan {
    let mut runs = Vec::new();
    let mut breaks_before = Vec::new();
    let mut cur = ChainRun::default();
    append(
        adj,
        DetailScale::from_factor(detail_scale),
        &mut cur,
        &mut runs,
        &mut breaks_before,
        AppendCtx {
            geometry,
            sharpening_route,
            stop,
        },
    );
    boundary(&mut cur, &mut runs);
    ChainPlan {
        runs,
        breaks_before,
    }
}
