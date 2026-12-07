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
// The mask tests execute the planned GPU run directly, so CPU recovery cannot
// turn a missing shader or failed dispatch into a passing comparison.

use redlnx_common::{
    DevelopSettings, LinearMask, Mask, MaskAdjustments, NativePointColorSample, RadialMask,
};
use redlnx_render::{
    gpu::{
        context,
        spatial::chain::{self, ChainOpKind},
    },
    operators::{detail::DetailScale, masks, masks_semantic::OwnedMaskRaster},
    pipeline::LinearImage,
};

fn image(w: u32, h: u32) -> LinearImage {
    LinearImage {
        width: w,
        height: h,
        pixels: (0..w * h)
            .map(|i| {
                let x = (i % w) as f32 / w as f32;
                let y = (i / w) as f32 / h as f32;
                [0.01 + x * x, 0.03 + y * 0.8, 0.02 + (x + y) * 0.3]
            })
            .collect(),
    }
}
pub(super) fn gpu(source: &LinearImage, masks: Vec<Mask>) -> LinearImage {
    let ctx = context::try_init().expect("mask_gpu requires a real adapter");
    assert_ne!(
        ctx.adapter_info.device_type,
        wgpu::DeviceType::Cpu,
        "mask_gpu rejects software adapters"
    );
    eprintln!(
        "mask_gpu adapter={} backend={}",
        ctx.adapter_name, ctx.backend
    );
    let mut adj = DevelopSettings {
        masks,
        ..Default::default()
    };
    adj.sharpening.amount = 0;
    let (runs, breaks) = chain::plan_middle_tail(&adj, 1.0).into_parts();
    assert!(!breaks.contains(&"masks"));
    let run = runs
        .iter()
        .find(|run| run.kinds().contains(&ChainOpKind::Masks))
        .expect("Masks missing from GPU chain");
    assert_eq!(run.kinds(), vec![ChainOpKind::Masks]);
    let mut out = source.clone();
    chain::execute_run(ctx, &mut out, run).expect("mask_gpu dispatch failed");
    out
}
fn parity(mask: Mask, tolerance: f32) {
    let source = image(64, 48);
    let mut cpu = source.clone();
    masks::apply(&mut cpu, std::slice::from_ref(&mask), DetailScale::NATIVE);
    let out = gpu(&source, vec![mask]);
    let mut max = 0.0_f32;
    for (a, b) in out.pixels.iter().zip(&cpu.pixels) {
        for c in 0..3 {
            max = max.max((a[c] - b[c]).abs());
            assert!(a[c].is_finite());
        }
    }
    eprintln!("mask_gpu max_error={max}");
    assert!(max <= tolerance, "mask_gpu max {max} > {tolerance}");
}

/// Nine ordered native Point Color samples on an HDR-spiked frame.
fn point_color_case() -> (LinearImage, Mask) {
    let mut source = image(64, 48);
    for (index, pixel) in source.pixels.iter_mut().enumerate() {
        if index % 17 == 0 {
            pixel[0] -= 0.2;
            pixel[2] += 1.4;
        }
    }
    let picked = source.pixels[source.pixels.len() / 2];
    let samples = (0..9)
        .map(|index| NativePointColorSample {
            id: format!("sample-{index}"),
            sample_rgb: picked,
            hue: 6.0 + index as f32,
            saturation: 0.92 + index as f32 * 0.01,
            brightness: 1.04,
            variance: index as f32 - 4.0,
            range: 100.0,
            ..Default::default()
        })
        .collect();
    let mask = Mask::Radial(RadialMask {
        radius: 2.0,
        adjustments: MaskAdjustments {
            native_point_colors: samples,
            ..Default::default()
        },
        ..Default::default()
    });
    (source, mask)
}

const SIDE: u32 = 32;

/// A flat skin colour nine degrees off the skin line and its skin-only sample.
fn skin_case() -> (LinearImage, Mask) {
    let line = redlnx_render::operators::colour::skin_tone::skin_line_deg();
    let (sin, cos) = (line + 9.0).to_radians().sin_cos();
    let skin = redlnx_render::oklab::oklab_to_linear_rgb(0.45, 0.08 * cos, 0.08 * sin);
    let skin_source = LinearImage {
        width: SIDE,
        height: SIDE,
        pixels: vec![skin; (SIDE * SIDE) as usize],
    };
    let skin_mask = Mask::Radial(RadialMask {
        radius: 2.0,
        adjustments: MaskAdjustments {
            native_point_colors: vec![NativePointColorSample {
                id: "skin".into(),
                sample_rgb: skin,
                range: 100.0,
                skin_tone: 100.0,
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    });
    (skin_source, skin_mask)
}

fn max_error(left: &LinearImage, right: &LinearImage) -> f32 {
    left.pixels
        .iter()
        .zip(&right.pixels)
        .flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs()))
        .fold(0.0_f32, f32::max)
}

#[test]
fn mask_gpu_native_point_color_order_count_skin_and_hdr_gpu_golden() {
    let (source, mask) = point_color_case();
    let out = gpu(&source, vec![mask]);
    assert!(
        out.pixels
            .iter()
            .flatten()
            .all(|channel| channel.is_finite())
    );
    assert!(
        out.pixels
            .iter()
            .zip(&source.pixels)
            .any(|(after, before)| after != before),
        "nine ordered samples were a no-op"
    );

    let (skin_source, skin_mask) = skin_case();
    let skin_gpu = gpu(&skin_source, vec![skin_mask.clone()]);
    assert_ne!(skin_gpu.pixels, skin_source.pixels);

    let lower = Mask::Radial(RadialMask {
        radius: 2.0,
        adjustments: MaskAdjustments {
            exposure: 2.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let stacked = gpu(&skin_source, vec![skin_mask, lower]);
    let pollution = max_error(&stacked, &skin_gpu);
    assert!(
        pollution <= 2e-5,
        "lower mask polluted native skin candidate: {pollution}"
    );

    let gray_source = LinearImage {
        width: SIDE,
        height: SIDE,
        pixels: vec![[0.5; 3]; (SIDE * SIDE) as usize],
    };
    let refused = Mask::Radial(RadialMask {
        radius: 2.0,
        adjustments: MaskAdjustments {
            native_point_colors: vec![NativePointColorSample {
                id: "refused".into(),
                sample_rgb: [0.5; 3],
                range: 100.0,
                skin_tone: 100.0,
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(
        gpu(&gray_source, vec![refused]).pixels,
        gray_source.pixels,
        "skin-only abstention must remain bit-identical on GPU"
    );
    super::harness::assert_gpu_golden(
        "native point color",
        super::harness::image_values(&out),
        NATIVE_POINT_COLOR_GPU_GOLDEN,
    );
    super::harness::assert_gpu_golden(
        "native skin",
        super::harness::image_values(&skin_gpu),
        NATIVE_SKIN_GPU_GOLDEN,
    );
}

const NATIVE_POINT_COLOR_GPU_GOLDEN: [f64; 2] = [0.8405170678384909, 0.790113004476484];
const NATIVE_SKIN_GPU_GOLDEN: [f64; 2] = [0.11908936992806603, 0.012652393828399744];

#[test]
fn mask_gpu_native_point_color_and_skin_cpu_parity() {
    for (label, (source, mask)) in [
        ("native Point Color", point_color_case()),
        ("native skin", skin_case()),
    ] {
        let mut cpu = source.clone();
        masks::apply(&mut cpu, std::slice::from_ref(&mask), DetailScale::NATIVE);
        let out = gpu(&source, vec![mask]);
        let max = max_error(&out, &cpu);
        eprintln!("mask_gpu {label} max_error={max}");
        assert!(max <= 2e-5, "{label} GPU max {max} > 2e-5");
    }
}

#[test]
fn mask_gpu_point_absolute_golden() {
    let source = LinearImage {
        width: 4,
        height: 1,
        pixels: vec![[0.25; 3]; 4],
    };
    let mask = Mask::Linear(LinearMask {
        start_x: 0.0,
        start_y: 0.0,
        end_x: 1.0,
        end_y: 0.0,
        width: 0.05,
        adjustments: MaskAdjustments {
            exposure: 1.0,
            ..Default::default()
        },
        ..Default::default()
    });
    assert_eq!(
        gpu(&source, vec![mask]).pixels,
        vec![[0.5; 3], [0.25; 3], [0.25; 3], [0.25; 3]]
    );
}

/// A pressure-varying auto-masked brush stroke, then luminance and colour
/// ranges, each plain and inverted.
fn brush_and_range_masks() -> Vec<Mask> {
    use redlnx_common::{BrushMask, BrushPoint, BrushStroke, RangeMask};
    let adjustment = MaskAdjustments {
        exposure: 1.0,
        ..Default::default()
    };
    let mut masks = vec![Mask::Brush(BrushMask {
        strokes: vec![BrushStroke {
            points: vec![
                BrushPoint {
                    x: 0.2,
                    y: 0.1,
                    pressure: 0.5,
                    timestamp: 0,
                },
                BrushPoint {
                    x: 0.7,
                    y: 0.8,
                    pressure: 1.0,
                    timestamp: 1,
                },
            ],
            size: 0.1,
            feather: 40.0,
            flow: 60.0,
            eraser: false,
        }],
        density: 65.0,
        auto_mask: true,
        adjustments: adjustment.clone(),
        ..Default::default()
    })];
    let mut range = RangeMask {
        adjustments: adjustment,
        ..Default::default()
    };
    range.luminance_range.enabled = true;
    range.luminance_range.min = 20.0;
    range.luminance_range.max = 60.0;
    range.luminance_range.feather = 15.0;
    for invert in [false, true] {
        range.luminance_range.invert = invert;
        masks.push(Mask::Range(range.clone()));
    }
    range.color_range.enabled = true;
    range.color_range.hue_center = 210.0;
    range.color_range.hue_width = 35.0;
    range.color_range.hue_feather = 20.0;
    range.color_range.sat_min = 10.0;
    range.color_range.sat_max = 80.0;
    range.color_range.sat_feather = 15.0;
    for invert in [false, true] {
        range.color_range.invert = invert;
        masks.push(Mask::Range(range.clone()));
    }
    masks
}

#[test]
fn mask_gpu_brush_and_range_gpu_golden() {
    let source = image(64, 48);
    let mut values = Vec::new();
    for mask in brush_and_range_masks() {
        let out = gpu(&source, vec![mask]);
        assert!(
            out.pixels
                .iter()
                .flatten()
                .all(|channel| channel.is_finite())
        );
        values.extend(super::harness::image_values(&out));
    }
    super::harness::assert_gpu_golden("brush and range", values, BRUSH_AND_RANGE_GPU_GOLDEN);
}

const BRUSH_AND_RANGE_GPU_GOLDEN: [f64; 2] = [0.6317821700964431, 0.4330335364607834];

#[test]
fn mask_gpu_brush_and_range_cpu_parity() {
    for mask in brush_and_range_masks() {
        parity(mask, 2e-5);
    }
}

#[derive(Debug)]
pub(super) struct Raster {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) weights: Vec<f32>,
}
impl redlnx_render::operators::masks_semantic::ImmutableMaskRaster for Raster {
    fn view(&self) -> redlnx_render::operators::masks_semantic::RasterRef<'_> {
        redlnx_render::operators::masks_semantic::RasterRef {
            width: self.width,
            height: self.height,
            weights: &self.weights,
        }
    }
}
pub(super) struct Source(pub(super) std::collections::HashMap<String, OwnedMaskRaster>);
impl redlnx_render::operators::masks_semantic::MaskRasterSource for Source {
    fn raster(
        &self,
        id: &str,
        _: redlnx_render::operators::masks_semantic::SemanticMaskKind,
    ) -> Option<redlnx_render::operators::masks_semantic::RasterRef<'_>> {
        self.0.get(id).map(|r| r.data.view())
    }
    fn owned_raster(
        &self,
        id: &str,
        _: redlnx_render::operators::masks_semantic::SemanticMaskKind,
    ) -> Option<OwnedMaskRaster> {
        self.0.get(id).cloned()
    }
}

#[test]
fn mask_gpu_failure_recovers_atomically() {
    use redlnx_render::gpu::spatial::{
        GpuImage,
        chain::{GpuRoutingReason, PlannedChains, ResidentLifetime},
    };
    let ctx = context::try_init().unwrap();
    let source = Source(std::collections::HashMap::from([(
        "invalid".into(),
        OwnedMaskRaster {
            content_id: "invalid".into(),
            data: std::sync::Arc::new(Raster {
                width: 2,
                height: 2,
                weights: vec![1.0],
            }),
        },
    )]));
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    adj.masks = vec![
        Mask::Radial(RadialMask {
            radius: 2.0,
            adjustments: MaskAdjustments {
                exposure: 2.0,
                ..Default::default()
            },
            ..Default::default()
        }),
        Mask::Sky(redlnx_common::SkyMask {
            id: "invalid".into(),
            ..Default::default()
        }),
    ];
    let (mut runs, _) = chain::plan_middle_tail(&adj, 1.0).into_parts();
    for run in &mut runs {
        run.bind_mask_rasters(&source);
    }
    let before = image(64, 48);
    let mut actual = before.clone();
    let mut chains = PlannedChains::new(runs, ResidentLifetime::Caller);
    chains.adopt_resident(GpuImage::upload(ctx, &actual).unwrap());
    assert!(!chains.advance(ChainOpKind::Masks, &mut actual));
    assert_eq!(
        actual.pixels, before.pixels,
        "failed mask run must not commit earlier GPU edits"
    );
    assert_eq!(
        chains.last_routing_reason(),
        Some(GpuRoutingReason::GpuErrorFallback)
    );
    assert!(!chains.done(ChainOpKind::Masks));
}
