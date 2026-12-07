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
// Top-level mask-layer compositing on the actual device, against its GPU golden
// and (in `_cpu_parity`) the CPU. The CPU goldens live beside the operator; this
// gate locks the resident dispatcher and shader.

use redlnx_common::{
    DevelopSettings, LuminanceRange, Mask, MaskAdjustments, RangeMask, SkyMask, SubjectMask,
};
use redlnx_render::{
    gpu::{
        context,
        spatial::chain::{self, ChainOpKind},
    },
    operators::{
        detail::DetailScale,
        masks,
        masks_semantic::{
            ImmutableMaskRaster, MaskRasterSource, OwnedMaskRaster, RasterRef, SemanticMaskKind,
        },
    },
    pipeline::LinearImage,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug)]
struct Raster {
    width: u32,
    height: u32,
    weights: Vec<f32>,
}

impl ImmutableMaskRaster for Raster {
    fn view(&self) -> RasterRef<'_> {
        RasterRef {
            width: self.width,
            height: self.height,
            weights: &self.weights,
        }
    }
}

struct Source(HashMap<String, OwnedMaskRaster>);

impl MaskRasterSource for Source {
    fn raster(&self, id: &str, _kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
        self.0.get(id).map(|raster| raster.data.view())
    }

    fn owned_raster(&self, id: &str, _kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
        self.0.get(id).cloned()
    }
}

fn mask(id: &str, exposure: f32, density: f32, subject: bool) -> Mask {
    let adjustments = MaskAdjustments {
        exposure,
        ..Default::default()
    };
    if subject {
        Mask::Subject(SubjectMask {
            id: id.into(),
            density,
            adjustments,
            ..Default::default()
        })
    } else {
        Mask::Sky(SkyMask {
            id: id.into(),
            density,
            adjustments,
            ..Default::default()
        })
    }
}

fn render_gpu(source: &LinearImage, masks: Vec<Mask>, rasters: &Source) -> LinearImage {
    let ctx = context::try_init().expect("mask layers require a real GPU");
    assert_ne!(ctx.adapter_info.device_type, wgpu::DeviceType::Cpu);
    let mut adjustments = DevelopSettings {
        masks,
        ..Default::default()
    };
    adjustments.sharpening.amount = 0;
    let (mut runs, breaks) = chain::plan_middle_tail(&adjustments, 1.0).into_parts();
    assert!(!breaks.contains(&"masks"));
    for run in &mut runs {
        run.bind_mask_rasters(rasters);
    }
    let run = runs
        .iter()
        .find(|run| run.kinds().contains(&ChainOpKind::Masks))
        .expect("Masks missing from GPU chain");
    let mut output = source.clone();
    chain::execute_run(ctx, &mut output, run).expect("mask layer GPU dispatch failed");
    output
}

/// A flat 8x8 frame, two full-frame rasters, and every contract edge of the
/// layer stack: both orders, a zero and a half-density top, a disabled mask, a
/// missing raster, then a range mask on the common base.
fn layer_cases() -> (LinearImage, Source, Vec<Vec<Mask>>) {
    let width = 8;
    let height = 8;
    let input = LinearImage {
        width,
        height,
        pixels: vec![[0.25; 3]; (width * height) as usize],
    };
    let owned = |id: &str, weights: Vec<f32>| OwnedMaskRaster {
        content_id: id.into(),
        data: Arc::new(Raster {
            width,
            height,
            weights,
        }),
    };
    let rasters = Source(HashMap::from([
        ("top".into(), owned("top-v1", vec![1.0; 64])),
        ("lower".into(), owned("lower-v1", vec![1.0; 64])),
    ]));
    let mut disabled_mask = mask("top", 0.0, 100.0, true);
    let Mask::Subject(disabled) = &mut disabled_mask else {
        unreachable!()
    };
    disabled.enabled = false;
    let range = Mask::Range(RangeMask {
        luminance_range: LuminanceRange {
            enabled: true,
            min: 70.0,
            max: 80.0,
            feather: 0.0,
            ..Default::default()
        },
        adjustments: MaskAdjustments {
            exposure: -1.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let cases = vec![
        vec![
            mask("top", 1.0, 100.0, true),
            mask("lower", -1.0, 100.0, false),
        ],
        vec![
            mask("lower", -1.0, 100.0, false),
            mask("top", 1.0, 100.0, true),
        ],
        vec![
            mask("top", 0.0, 100.0, true),
            mask("lower", -1.0, 100.0, false),
        ],
        vec![
            mask("top", 0.0, 50.0, true),
            mask("lower", -1.0, 100.0, false),
        ],
        vec![disabled_mask, mask("lower", -1.0, 100.0, false)],
        vec![
            mask("missing", 0.0, 100.0, true),
            mask("lower", -1.0, 100.0, false),
        ],
        vec![range, mask("lower", 1.0, 100.0, false)],
    ];
    (input, rasters, cases)
}

#[test]
fn mask_layer_stack_all_contract_edges_gpu_golden() {
    let (input, rasters, cases) = layer_cases();
    let mut values = Vec::new();
    let mut last = None;
    for stack in cases {
        let gpu = render_gpu(&input, stack, &rasters);
        values.extend(super::harness::image_values(&gpu));
        last = Some(gpu);
    }
    // The range mask selects nothing on the common base, so only the lower
    // layer's +1 EV lands.
    let range = last.expect("range case");
    assert!((range.pixels[0][0] - 0.5).abs() <= 1e-6);
    super::harness::assert_gpu_golden("mask layer cases", values, MASK_LAYERS_GPU_GOLDEN);
}

const MASK_LAYERS_GPU_GOLDEN: [f64; 2] = [0.38590039350147276, 0.1372274362285991];

#[test]
fn mask_layer_stack_all_contract_edges_cpu_parity() {
    let (input, rasters, cases) = layer_cases();
    let count = cases.len();
    for (index, stack) in cases.into_iter().enumerate() {
        let mut cpu = input.clone();
        masks::apply_with_rasters(&mut cpu, &stack, DetailScale::NATIVE, &rasters);
        let gpu = render_gpu(&input, stack, &rasters);
        let (_, max) = super::harness::diff_stats(&cpu, &gpu);
        eprintln!("mask-layer case={index} max={max:.6e}");
        assert!(max <= 2e-5, "mask-layer case {index}: max {max}");
        if index + 1 == count {
            assert!((cpu.pixels[0][0] - 0.5).abs() <= 1e-6);
        }
    }
}
