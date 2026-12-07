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
// Device-resident Tonescale checkpoint contract: immutable D2D seeding,
// host parity, revocation, and cancellation.
// The host checkpoint remains the fallback oracle in every test.

use std::sync::atomic::{AtomicUsize, Ordering};

use redlnx_common::DevelopSettings;
use redlnx_core::RawLinearFrame;
use redlnx_render::TonescaleDeviceCheckpoint;
use redlnx_render::gpu::context;
use redlnx_render::operators::detail::sharpening_native::NativeDetailRoute;
use redlnx_render::operators::masks_semantic::NoRasterSource;
use redlnx_render::pipeline::{LinearImage, RenderContext};
use redlnx_render::presenter::display::render_offscreen;
use redlnx_render::presenter::dither::DitherMode;
use redlnx_render::presenter::{PreviewFrameKey, PreviewTier};
use redlnx_render::preview::{
    prepare_preview_base_adjusted, render_to_checkpoint,
    render_to_tonescale_checkpoint_with_device_twin_timed,
};

use crate::harness;

const SYNTH_CAM_TO_XYZ: [[f32; 4]; 3] = [
    [0.4124, 0.3576, 0.1805, 0.0],
    [0.2126, 0.7152, 0.0722, 0.0],
    [0.0193, 0.1192, 0.9505, 0.0],
];

fn synthetic_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width.max(2) - 1) as f32;
            let fy = y as f32 / (height.max(2) - 1) as f32;
            rgb.extend([0.05 + 1.4 * fx, 0.03 + 0.9 * fy, 0.08 + 1.1 * (fx + fy)]);
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        SYNTH_CAM_TO_XYZ,
        [1.8, 1.0, 1.35, 1.0],
        "CheckpointTest",
    )
}

fn checkpoint_with_twin(
    width: usize,
    height: usize,
) -> (LinearImage, TonescaleDeviceCheckpoint, DevelopSettings) {
    let _ = harness::require_gpu();
    let frame = synthetic_frame(width, height);
    let mut adjustments = DevelopSettings::default();
    adjustments.vibrance = 31;
    let base = prepare_preview_base_adjusted(&frame, &RenderContext::default(), &adjustments)
        .expect("prepare checkpoint base");
    let checkpoint = render_to_checkpoint(&base, &adjustments, &|| false)
        .expect("render spatial checkpoint")
        .expect("checkpoint render completed");
    let (host, twin, _) = render_to_tonescale_checkpoint_with_device_twin_timed(
        checkpoint,
        &base,
        &adjustments,
        &|| false,
        &NoRasterSource,
        &NativeDetailRoute::Standard,
        &mut Vec::new(),
    )
    .expect("render tonescale checkpoint")
    .expect("tonescale render completed");
    (
        host,
        twin.expect("final resident frame must seed a twin"),
        adjustments,
    )
}

fn key(image: &LinearImage, generation: u64) -> PreviewFrameKey {
    PreviewFrameKey::full(
        "tonescale-checkpoint.raw".to_owned(),
        generation,
        9,
        PreviewTier::Progressive2048,
        image.width,
        image.height,
    )
}

fn display_bytes(frame: redlnx_render::presenter::DisplayReadyGpuFrame) -> Vec<u8> {
    let ctx = context::current().expect("GPU remains available");
    let presented = frame
        .into_presented()
        .expect("terminal frame remains resident");
    render_offscreen(&ctx, presented.image(), DitherMode::Off, None)
        .expect("offscreen presenter accepts resident frame")
}

#[test]
fn tonescale_device_twin_is_checked_immutable_and_recoverable() {
    // Consecutive cuts retain the device mirror; RAM-only cuts are the oracle.
    use redlnx_render::preview::{
        PreviewDeviceCarry, render_economic_to_checkpoint_with_carry_timed,
        render_to_economic_checkpoint_with_carry_timed,
        render_to_tonescale_checkpoint_with_carry_timed,
    };
    let _ = harness::require_gpu();
    for clarity in [20, 0, -20] {
        let mut adj = DevelopSettings::default();
        adj.temperature = 5200;
        adj.clarity = clarity;
        adj.vibrance = 31;
        let base = prepare_preview_base_adjusted(
            &synthetic_frame(96, 64),
            &RenderContext::default(),
            &adj,
        )
        .unwrap();
        let reference = render_to_checkpoint(&base, &adj, &|| false)
            .unwrap()
            .unwrap();
        let (reference, _, _) = render_to_tonescale_checkpoint_with_device_twin_timed(
            reference,
            &base,
            &adj,
            &|| false,
            &NoRasterSource,
            &NativeDetailRoute::Standard,
            &mut Vec::new(),
        )
        .unwrap()
        .unwrap();
        let mut carry = PreviewDeviceCarry::default();
        let economic = render_to_economic_checkpoint_with_carry_timed(
            &base,
            &adj,
            &|| false,
            &mut Vec::new(),
            &mut carry,
        )
        .unwrap()
        .unwrap();
        let mut spatial_timings = Vec::new();
        let spatial = render_economic_to_checkpoint_with_carry_timed(
            economic,
            &base,
            &adj,
            &|| false,
            &mut spatial_timings,
            &mut carry,
        )
        .unwrap()
        .unwrap();
        let mut middle_timings = Vec::new();
        let (actual, twin, _) = render_to_tonescale_checkpoint_with_carry_timed(
            spatial,
            &base,
            &adj,
            &|| false,
            &NoRasterSource,
            &NativeDetailRoute::Standard,
            &mut middle_timings,
            &mut carry,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            actual.pixels, reference.pixels,
            "carry parity, clarity={clarity}"
        );
        assert!(twin.is_some());
        if clarity >= 0 {
            for timings in [&spatial_timings, &middle_timings] {
                let upload = timings
                    .iter()
                    .find(|(name, _)| *name == redlnx_render::edit_cost::TRANSPORT_ROWS[0]);
                assert_eq!(
                    upload.map_or(0, |(_, us)| *us),
                    0,
                    "cut must reuse resident pixels"
                );
            }
        }
    }
    let (host, twin, mut adjustments) = checkpoint_with_twin(96, 64);
    let pixels = host.width as usize * host.height as usize;
    assert_eq!(std::mem::size_of_val(host.pixels.as_slice()), pixels * 12);
    assert_eq!(twin.resident_bytes(), pixels * 16);

    adjustments.highlights = -47;
    adjustments.shadows = 36;
    let host_terminal = redlnx_render::pipeline::render_display_terminal(
        &host,
        &adjustments,
        &[],
        redlnx_render::color::OutputProfile::Srgb,
        None,
        key(&host, 1),
        &|| false,
    )
    .expect("host display tail");
    let first = redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
        &twin,
        &host,
        &adjustments,
        &[],
        redlnx_render::color::OutputProfile::Srgb,
        None,
        key(&host, 2),
        &|| false,
    )
    .expect("first device copy");
    let second = redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
        &twin,
        &host,
        &adjustments,
        &[],
        redlnx_render::color::OutputProfile::Srgb,
        None,
        key(&host, 3),
        &|| false,
    )
    .expect("second device copy from the same immutable source");
    assert_eq!(display_bytes(host_terminal), display_bytes(first.frame));
    assert_eq!(display_bytes(second.frame).len(), pixels * 4);
    assert_eq!(twin.resident_bytes(), pixels * 16);

    let mut wrong_dimensions = host.clone();
    wrong_dimensions.width += 1;
    assert!(
        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
            &twin,
            &wrong_dimensions,
            &adjustments,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&wrong_dimensions, 4),
            &|| false,
        )
        .is_none()
    );
    let mut wrong_hash = adjustments.clone();
    wrong_hash.vibrance += 1;
    assert!(
        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
            &twin,
            &host,
            &wrong_hash,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&host, 5),
            &|| false,
        )
        .is_none()
    );

    let before = || true;
    assert!(
        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
            &twin,
            &host,
            &adjustments,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&host, 6),
            &before,
        )
        .is_none()
    );
    let probes = AtomicUsize::new(0);
    let after_copy = || probes.fetch_add(1, Ordering::SeqCst) == 1;
    assert!(
        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
            &twin,
            &host,
            &adjustments,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&host, 7),
            &after_copy,
        )
        .is_none()
    );
    assert_eq!(probes.load(Ordering::SeqCst), 2);
    assert_eq!(twin.resident_bytes(), pixels * 16);

    drop(context::pause_for_external_compute());
    assert_eq!(twin.resident_bytes(), 0);
    assert!(
        redlnx_render::pipeline::render_display_terminal_from_tonescale_checkpoint(
            &twin,
            &host,
            &adjustments,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&host, 8),
            &|| false,
        )
        .is_none()
    );
    assert!(
        redlnx_render::pipeline::render_display_terminal(
            &host,
            &adjustments,
            &[],
            redlnx_render::color::OutputProfile::Srgb,
            None,
            key(&host, 9),
            &|| false,
        )
        .is_some(),
        "host fallback remains usable after device eviction"
    );
}

/// The whole-canvas tonescale input from an economic checkpoint, and the
/// spatial checkpoint on the way (carrying the haze ambient it measured).
fn full_tonescale_from_economic(
    economic: &redlnx_render::preview::PreviewCheckpoint,
    base: &redlnx_render::PreviewBase,
    adjustments: &DevelopSettings,
) -> (redlnx_render::preview::PreviewCheckpoint, LinearImage) {
    use redlnx_render::preview::{
        CutOutcome, render_economic_to_preview_checkpoint_timed,
        render_to_tonescale_preview_checkpoint_timed,
    };
    let CutOutcome::Ready(spatial) = render_economic_to_preview_checkpoint_timed(
        economic,
        base,
        adjustments,
        &|| false,
        &mut Vec::new(),
    )
    .expect("spatial cut") else {
        panic!("spatial cut did not complete");
    };
    let CutOutcome::Ready((tonescale, _, _)) = render_to_tonescale_preview_checkpoint_timed(
        &spatial,
        base,
        adjustments,
        &|| false,
        &NoRasterSource,
        &NativeDetailRoute::Standard,
        &mut Vec::new(),
    )
    .expect("middle tail") else {
        panic!("middle tail did not complete");
    };
    let full = tonescale.to_host().expect("tonescale host pixels");
    (spatial, full)
}

/// A region developed from the preview base (economic rows on the canvas
/// geometry, spatial cut and middle tail on the region) is the crop of the
/// whole frame. A row reading a frame-global statistic (defringe's mean edge)
/// keeps the whole frame.
#[test]
fn regional_development_from_the_base_is_the_crop_of_the_full_frame() {
    use redlnx_render::frame_context::FrameRegion;
    use redlnx_render::preview::{
        CutOutcome, RegionStart, region_support, render_region_timed,
        render_to_economic_preview_checkpoint_timed,
    };

    let _ = harness::require_gpu();
    let frame = achromatic_textured_frame(512, 1024);
    let regions = [
        FrameRegion::new(0, 0, 160, 120),
        FrameRegion::new(301, 707, 173, 211),
        FrameRegion::new(97, 389, 255, 131),
        FrameRegion::new(13, 250, 97, 29),
        FrameRegion::new(420, 900, 92, 124),
    ];
    let mut developed = DevelopSettings {
        temperature: 4800,
        tint: 10,
        texture: 20,
        clarity: 30,
        vibrance: 20,
        camera_profile: redlnx_common::CameraProfile::AdobeVivid,
        ..Default::default()
    };
    developed.noise_reduction.luminance = 45;
    developed.color_noise_reduction.amount = 55;
    developed.color_noise_reduction.smoothness = 60;
    developed.capture_sharpen.early_pipeline = true;
    developed.capture_sharpen.amount = 50;
    developed.capture_sharpen.iterations = 4;
    developed.lens_corrections.manual.distortion = 25.0;
    developed.lens_corrections.manual.vignette_amount = -40.0;
    developed.lens_corrections.manual.vignette_midpoint = 50.0;
    developed.lens_corrections.chromatic_aberration.red_cyan = 40.0;
    developed.lens_corrections.chromatic_aberration.blue_yellow = -30.0;

    let base = prepare_preview_base_adjusted(&frame, &RenderContext::default(), &developed)
        .expect("preview base");
    let CutOutcome::Ready(economic) =
        render_to_economic_preview_checkpoint_timed(&base, &developed, &|| false, &mut Vec::new())
            .expect("economic cut")
    else {
        panic!("economic cut did not complete");
    };
    let (_, full) = full_tonescale_from_economic(&economic, &base, &developed);
    let start = RegionStart::Base {
        dehaze_ambient: None,
    };
    let support = region_support(&start, &developed, &base, &NativeDetailRoute::Standard)
        .expect("every engaged row has a regional support from the base");
    println!("[regional-base] support={support:?}");
    for region in regions {
        let regional = render_region_timed(
            start,
            region,
            support,
            &base,
            &developed,
            &|| false,
            &mut Vec::new(),
        )
        .expect("regional development")
        .expect("regional development completed");
        let expected = redlnx_render::pipeline::region_image(&full, region);
        assert_eq!(
            regional.pixels, expected.pixels,
            "{region:?}: the region from the base must be the crop of the full frame"
        );
    }

    let mut fringed = developed.clone();
    fringed.lens_corrections.defringe.enable_purple = true;
    fringed.lens_corrections.defringe.purple_amount = 60.0;
    assert!(
        region_support(&start, &fringed, &base, &NativeDetailRoute::Standard).is_some(),
        "defringe is edge-local, manual bands included: the base keeps a regional support"
    );
}

/// A region across the geometry (EXIF orientation, crop, straighten,
/// perspective, flips) is the crop of the whole frame, from the base and from
/// the spatial checkpoint. Rows before the geometry develop around the region's
/// source on the start canvas, rows after it (output sharpening, post-crop
/// vignette) on the output canvas.
#[test]
fn regional_development_across_the_geometry_is_the_crop_of_the_full_frame() {
    use redlnx_render::frame_context::FrameRegion;
    use redlnx_render::preview::{
        CutOutcome, RegionStart, region_support, render_economic_to_preview_checkpoint_timed,
        render_region_timed, render_to_economic_preview_checkpoint_timed,
    };

    let _ = harness::require_gpu();
    let frame = achromatic_textured_frame(320, 480);
    let mut developed = DevelopSettings {
        texture: 25,
        clarity: 30,
        vibrance: 15,
        ..Default::default()
    };
    developed.noise_reduction.luminance = 35;
    developed.soften.enabled = true;
    developed.soften.size = 20.0;
    developed.output_sharpening.enabled = true;
    developed.output_sharpening.amount = redlnx_common::SharpeningAmount::High;
    developed.output_sharpening.target = redlnx_common::SharpeningTarget::Canvas;
    developed.post_crop_vignette.enabled = true;
    developed.post_crop_vignette.amount = -35.0;

    let crop = |mut adjustments: DevelopSettings| {
        adjustments.transform.crop.enabled = true;
        adjustments.transform.crop.left = 0.13;
        adjustments.transform.crop.right = 0.91;
        adjustments.transform.crop.top = 0.07;
        adjustments.transform.crop.bottom = 0.83;
        adjustments
    };
    let perspective = |mut adjustments: DevelopSettings| {
        adjustments.transform.perspective.vertical = 17.0;
        adjustments.transform.perspective.horizontal = -11.0;
        adjustments.transform.perspective.aspect = 6.0;
        adjustments
    };
    let straighten = |mut adjustments: DevelopSettings| {
        adjustments.transform.rotation = 7.25;
        adjustments
    };
    let flips = |mut adjustments: DevelopSettings| {
        adjustments.transform.flip_horizontal = true;
        adjustments.transform.flip_vertical = true;
        adjustments
    };
    let cases: [(&str, Option<u16>, DevelopSettings); 8] = [
        ("crop", None, crop(developed.clone())),
        ("straighten", None, straighten(developed.clone())),
        ("perspective", None, perspective(developed.clone())),
        ("flip", None, flips(developed.clone())),
        ("tag6", Some(6), developed.clone()),
        ("tag3-crop", Some(3), crop(developed.clone())),
        (
            "tag8-perspective-crop-flip",
            Some(8),
            flips(crop(perspective(developed.clone()))),
        ),
        (
            "tag5-straighten-crop",
            Some(5),
            crop(straighten(developed.clone())),
        ),
    ];

    for (label, orientation, adjustments) in &cases {
        let context = RenderContext {
            exif_orientation: *orientation,
            ..RenderContext::default()
        };
        let base =
            prepare_preview_base_adjusted(&frame, &context, adjustments).expect("preview base");
        let CutOutcome::Ready(economic) = render_to_economic_preview_checkpoint_timed(
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("economic cut") else {
            panic!("{label}: economic cut did not complete");
        };
        let (_, full) = full_tonescale_from_economic(&economic, &base, adjustments);
        let CutOutcome::Ready(spatial) = render_economic_to_preview_checkpoint_timed(
            &economic,
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("spatial cut") else {
            panic!("{label}: spatial cut did not complete");
        };
        let canvas = (full.width, full.height);
        let regions = [
            FrameRegion::new(0, 0, 61, 47),
            FrameRegion::new(canvas.0 / 3, canvas.1 / 4, 73, 58),
            FrameRegion::new(canvas.0 - 50, canvas.1 - 41, 50, 41),
            FrameRegion::new(7, canvas.1 / 2, canvas.0 / 2, 29),
        ];
        for start in [
            RegionStart::Base {
                dehaze_ambient: None,
            },
            RegionStart::Spatial(&spatial),
        ] {
            let plan = region_support(&start, adjustments, &base, &NativeDetailRoute::Standard)
                .unwrap_or_else(|| panic!("{label}: the geometry has a regional support"));
            let geometry = plan
                .geometry
                .unwrap_or_else(|| panic!("{label}: the plan crosses a geometry transition"));
            assert_eq!(
                geometry.canvas, canvas,
                "{label}: the region is a rectangle of the canvas the geometry leaves"
            );
            println!("[regional-geometry] {label} plan={plan:?}");
            for region in regions {
                let regional = render_region_timed(
                    start,
                    region,
                    plan,
                    &base,
                    adjustments,
                    &|| false,
                    &mut Vec::new(),
                )
                .expect("regional development")
                .unwrap_or_else(|| panic!("{label}/{region:?}: regional development refused"));
                let expected = redlnx_render::pipeline::region_image(&full, region);
                assert_eq!(
                    (regional.width, regional.height),
                    (expected.width, expected.height),
                    "{label}/{region:?}: extent"
                );
                assert!(
                    regional.pixels == expected.pixels,
                    "{label}/{region:?}: the region across the geometry must be the crop of the full frame ({} of {} pixels differ)",
                    regional
                        .pixels
                        .iter()
                        .zip(&expected.pixels)
                        .filter(|(a, b)| a != b)
                        .count(),
                    expected.pixels.len()
                );
            }
        }
    }
}

/// Masks in a region (radial, linear, brush, luminance range, subject raster,
/// intersection, with refinement and local edits) are the crop of the whole
/// frame, with and without geometry, from every start. A mask reading a
/// frame-global statistic (local highlights) or a remote pixel (Auto Mask)
/// keeps the whole frame.
#[test]
fn regional_masks_are_the_crop_of_the_full_frame() {
    use redlnx_common::{
        BrushMask, BrushPoint, BrushStroke, CombinedMask, LinearMask, LuminanceRange, Mask,
        MaskAdjustments, MaskCombinationMode, MaskSelectionRefinement, RadialMask, RangeMask,
        SubjectMask,
    };
    use redlnx_render::frame_context::FrameRegion;
    use redlnx_render::operators::masks_semantic::{
        ImmutableMaskRaster, MaskRasterSource, OwnedMaskRaster, RasterRef, SemanticMaskKind,
    };
    use redlnx_render::preview::{
        CutOutcome, RegionStart, region_support, render_economic_to_preview_checkpoint_timed,
        render_region_with_rasters_timed, render_to_economic_preview_checkpoint_timed,
        render_to_tonescale_preview_checkpoint_timed,
    };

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
    struct Source(OwnedMaskRaster);
    impl MaskRasterSource for Source {
        fn raster(&self, id: &str, _kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
            (id == "subject").then(|| self.0.data.view())
        }
        fn owned_raster(&self, id: &str, _kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
            (id == "subject").then(|| self.0.clone())
        }
    }

    let _ = harness::require_gpu();
    let frame = achromatic_textured_frame(768, 1024);
    // A soft blob at a third of the width, at a raster resolution unlike the
    // canvas's, so the sampler interpolates.
    let (rw, rh) = (77_u32, 103_u32);
    let rasters = Source(OwnedMaskRaster {
        content_id: "subject-blob-v1".into(),
        data: std::sync::Arc::new(Raster {
            width: rw,
            height: rh,
            weights: (0..rw * rh)
                .map(|i| {
                    let x = (i % rw) as f32 / rw as f32 - 0.33;
                    let y = (i / rw) as f32 / rh as f32 - 0.6;
                    (1.0 - (x * x + y * y).sqrt() / 0.25).clamp(0.0, 1.0)
                })
                .collect(),
        }),
    });

    let radial = Mask::Radial(RadialMask {
        id: "radial".into(),
        center_x: 0.35,
        center_y: 0.3,
        radius: 0.25,
        feather: 0.5,
        adjustments: MaskAdjustments {
            exposure: 0.6,
            clarity: 40.0,
            texture: 20.0,
            selection_refinement: MaskSelectionRefinement {
                feather_pct: 1.0,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    });
    let linear = Mask::Linear(LinearMask {
        id: "linear".into(),
        start_x: 0.2,
        start_y: 0.9,
        end_x: 0.8,
        end_y: 0.5,
        width: 0.6,
        adjustments: MaskAdjustments {
            saturation: 30.0,
            sharpness: 50.0,
            moire: 40.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let brush = Mask::Brush(BrushMask {
        id: "brush".into(),
        strokes: vec![BrushStroke {
            points: [(0.6, 0.2), (0.7, 0.3), (0.75, 0.45)]
                .into_iter()
                .map(|(x, y)| BrushPoint {
                    x,
                    y,
                    pressure: 1.0,
                    timestamp: 0,
                })
                .collect(),
            size: 0.08,
            feather: 0.5,
            flow: 1.0,
            eraser: false,
        }],
        density: 90.0,
        adjustments: MaskAdjustments {
            noise_reduction: 40.0,
            temperature: 10.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let range = Mask::Range(RangeMask {
        id: "range".into(),
        luminance_range: LuminanceRange {
            enabled: true,
            min: 30.0,
            max: 70.0,
            feather: 10.0,
            ..Default::default()
        },
        adjustments: MaskAdjustments {
            contrast: 20.0,
            selection_refinement: MaskSelectionRefinement {
                expand_pct: 0.5,
                border_pct: 0.3,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    });
    let subject = Mask::Subject(SubjectMask {
        id: "subject".into(),
        density: 80.0,
        adjustments: MaskAdjustments {
            selection_refinement: MaskSelectionRefinement {
                feather_pct: 1.0,
                ..Default::default()
            },
            exposure: -0.4,
            vibrance: 20.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let intersection = Mask::Combined(CombinedMask {
        id: "both".into(),
        mode: MaskCombinationMode::Intersect,
        components: vec![radial.clone(), linear.clone()],
        adjustments: MaskAdjustments {
            tint: -12.0,
            ..Default::default()
        },
        ..Default::default()
    });
    let masked = DevelopSettings {
        vibrance: 10,
        masks: vec![radial, linear, brush, range, subject, intersection],
        ..Default::default()
    };
    let mut rotated = masked.clone();
    rotated.transform.crop.enabled = true;
    rotated.transform.crop.left = 0.06;
    rotated.transform.crop.right = 0.93;
    rotated.transform.crop.top = 0.05;
    rotated.transform.crop.bottom = 0.96;

    for (label, orientation, adjustments) in
        [("plain", None, &masked), ("tag8-crop", Some(8), &rotated)]
    {
        let context = RenderContext {
            exif_orientation: orientation,
            ..RenderContext::default()
        };
        let base =
            prepare_preview_base_adjusted(&frame, &context, adjustments).expect("preview base");
        let CutOutcome::Ready(economic) = render_to_economic_preview_checkpoint_timed(
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("economic cut") else {
            panic!("{label}: economic cut did not complete");
        };
        let CutOutcome::Ready(spatial) = render_economic_to_preview_checkpoint_timed(
            &economic,
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("spatial cut") else {
            panic!("{label}: spatial cut did not complete");
        };
        let CutOutcome::Ready((tonescale, _, _)) = render_to_tonescale_preview_checkpoint_timed(
            &spatial,
            &base,
            adjustments,
            &|| false,
            &rasters,
            &NativeDetailRoute::Standard,
            &mut Vec::new(),
        )
        .expect("middle tail") else {
            panic!("{label}: middle tail did not complete");
        };
        let full = tonescale.to_host().expect("tonescale host pixels");
        let (w, h) = (full.width, full.height);
        let at = |x: f32, y: f32| {
            let x0 = ((x * w as f32) as u32).saturating_sub(35).min(w - 70);
            let y0 = ((y * h as f32) as u32).saturating_sub(35).min(h - 70);
            FrameRegion::new(x0, y0, 70, 70)
        };
        let regions = [
            at(0.35, 0.3),
            at(0.7, 0.35),
            at(0.33, 0.6),
            at(0.5, 0.75),
            FrameRegion::new(0, 0, 53, 41),
        ];
        for start in [
            RegionStart::Base {
                dehaze_ambient: None,
            },
            RegionStart::Economic {
                checkpoint: &economic,
                dehaze_ambient: None,
            },
            RegionStart::Spatial(&spatial),
        ] {
            let plan = region_support(&start, adjustments, &base, &NativeDetailRoute::Standard)
                .unwrap_or_else(|| panic!("{label}: these masks have a regional support"));
            println!("[regional-masks] {label} plan={plan:?}");
            for region in regions {
                let regional = render_region_with_rasters_timed(
                    start,
                    region,
                    plan,
                    &base,
                    adjustments,
                    &rasters,
                    &|| false,
                    &mut Vec::new(),
                )
                .expect("regional development")
                .unwrap_or_else(|| panic!("{label}/{region:?}: regional development refused"));
                let expected = redlnx_render::pipeline::region_image(&full, region);
                assert!(
                    regional.pixels == expected.pixels,
                    "{label}/{region:?}: the masked region must be the crop of the full frame ({} of {} pixels differ)",
                    regional
                        .pixels
                        .iter()
                        .zip(&expected.pixels)
                        .filter(|(a, b)| a != b)
                        .count(),
                    expected.pixels.len()
                );
            }
        }
    }

    let base = prepare_preview_base_adjusted(&frame, &RenderContext::default(), &masked)
        .expect("preview base");
    let start = RegionStart::Base {
        dehaze_ambient: None,
    };
    let mut toned = masked.clone();
    if let Mask::Radial(radial) = &mut toned.masks[0] {
        radial.adjustments.highlights = -40.0;
    }
    assert!(
        region_support(&start, &toned, &base, &NativeDetailRoute::Standard).is_none(),
        "local highlights read the frame's tone anchor: the whole frame keeps it"
    );
    let mut automask = masked.clone();
    if let Mask::Brush(brush) = &mut automask.masks[2] {
        brush.auto_mask = true;
    }
    assert!(
        region_support(&start, &automask, &base, &NativeDetailRoute::Standard).is_none(),
        "Auto Mask reads the pixel under each dab: the whole frame keeps it"
    );
}

/// Real 40 MP X-Trans RAW at native density: a 1:1 region developed from the
/// base, the economic and the spatial checkpoint is the crop of the whole
/// frame, for NR, texture/clarity, HSL and output sharpening, alone and with
/// masks, geometry (EXIF 6, crop, straighten) and retouch. Prints operator
/// milliseconds (GPU compute plus readback), not gesture latency. Run with
/// `--run-ignored only`.
#[test]
#[ignore = "real 40 MP RAW qualification; run explicitly"]
fn real_raw_regions_are_the_crop_of_the_full_frame_at_native() {
    use redlnx_common::{
        LinearMask, Mask, MaskAdjustments, RadialMask, RetouchMode, RetouchPoint, RetouchSpot,
    };
    use redlnx_render::frame_context::FrameRegion;
    use redlnx_render::preview::{
        CutOutcome, RegionStart, region_support, render_economic_to_preview_checkpoint_timed,
        render_region_timed, render_to_economic_preview_checkpoint_timed,
    };
    use std::time::Instant;

    let Some([xtrans_raw]) = harness::fixtures([("40 MP X-Trans", crate::XTRANS_RAW)]) else {
        return;
    };
    let _ = harness::require_gpu();
    let frame = redlnx_core::RawProcessor::new()
        .extract_raw_linear_frame(&xtrans_raw)
        .expect("decode the X-Trans RAW");
    let context = RenderContext {
        camera_make: Some(frame.camera_make().to_owned()),
        camera_model: Some(frame.camera_model().to_owned()),
        ..RenderContext::default()
    };
    let mut edit = DevelopSettings {
        texture: 25,
        clarity: 30,
        vibrance: 20,
        ..Default::default()
    };
    edit.noise_reduction.luminance = 25;
    edit.hsl.blue.hue = -15;
    edit.hsl.orange.saturation = 20;
    edit.output_sharpening.enabled = true;
    let mut masked = edit.clone();
    masked.masks = vec![
        Mask::Radial(RadialMask {
            id: "radial".into(),
            center_x: 0.45,
            center_y: 0.4,
            radius: 0.2,
            feather: 0.5,
            adjustments: MaskAdjustments {
                exposure: 0.4,
                clarity: 30.0,
                ..Default::default()
            },
            ..Default::default()
        }),
        Mask::Linear(LinearMask {
            id: "linear".into(),
            start_x: 0.5,
            start_y: 0.0,
            end_x: 0.5,
            end_y: 0.4,
            width: 0.5,
            adjustments: MaskAdjustments {
                saturation: -20.0,
                sharpness: 30.0,
                ..Default::default()
            },
            ..Default::default()
        }),
    ];
    let mut geometry = masked.clone();
    geometry.transform.crop.enabled = true;
    geometry.transform.crop.left = 0.05;
    geometry.transform.crop.right = 0.95;
    geometry.transform.crop.top = 0.05;
    geometry.transform.crop.bottom = 0.95;
    geometry.transform.rotation = 2.5;
    geometry.spots = vec![RetouchSpot {
        id: "clone".into(),
        mode: RetouchMode::Clone,
        center: RetouchPoint { x: 0.5, y: 0.5 },
        source_point: RetouchPoint { x: 0.62, y: 0.55 },
        radius: 0.02,
        ..Default::default()
    }];

    let ms = |started: Instant| started.elapsed().as_secs_f64() * 1000.0;
    let mut failures = Vec::new();
    let mut no_auto_ca = edit.clone();
    no_auto_ca
        .lens_corrections
        .chromatic_aberration
        .remove_chromatic_aberration = false;
    for (label, orientation, adjustments) in [
        ("edit-no-auto-ca", None, &no_auto_ca),
        ("edit", None, &edit),
        ("edit+masks", None, &masked),
        (
            "edit+masks+tag6+crop+straighten+retouch",
            Some(6),
            &geometry,
        ),
    ] {
        let context = RenderContext {
            exif_orientation: orientation,
            ..context.clone()
        };
        let started = Instant::now();
        let base =
            prepare_preview_base_adjusted(&frame, &context, adjustments).expect("preview base");
        let base_ms = ms(started);
        let started = Instant::now();
        let CutOutcome::Ready(economic) = render_to_economic_preview_checkpoint_timed(
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("economic cut") else {
            panic!("{label}: economic cut did not complete");
        };
        let economic_ms = ms(started);
        let started = Instant::now();
        let CutOutcome::Ready(spatial) = render_economic_to_preview_checkpoint_timed(
            &economic,
            &base,
            adjustments,
            &|| false,
            &mut Vec::new(),
        )
        .expect("spatial cut") else {
            panic!("{label}: spatial cut did not complete");
        };
        let spatial_ms = ms(started);
        let started = Instant::now();
        let (_, full) = full_tonescale_from_economic(&economic, &base, adjustments);
        let spatial_and_tail_ms = ms(started);
        let (w, h) = (full.width, full.height);
        println!(
            "[real-raw-regions] {label}: canvas {}x{} -> {w}x{h}; base {base_ms:.0} ms, economic {economic_ms:.0} ms, spatial {spatial_ms:.0} ms, spatial+middle tail {spatial_and_tail_ms:.0} ms",
            base.image.width, base.image.height
        );
        // A 4K screen's 1:1 viewport and a corner one.
        let regions = [
            FrameRegion::new(w / 3, h / 3, 3840.min(w / 2), 2160.min(h / 2)),
            FrameRegion::new(0, 0, 1920, 1080),
        ];
        for (start_label, start) in [
            (
                "base",
                RegionStart::Base {
                    dehaze_ambient: None,
                },
            ),
            (
                "economic",
                RegionStart::Economic {
                    checkpoint: &economic,
                    dehaze_ambient: None,
                },
            ),
            ("spatial", RegionStart::Spatial(&spatial)),
        ] {
            let plan = region_support(&start, adjustments, &base, &NativeDetailRoute::Standard)
                .unwrap_or_else(|| panic!("{label}/{start_label}: a regional support"));
            for region in regions {
                // The first run pays pipeline creation; the second is the pan.
                let mut runs = Vec::new();
                let mut regional = None;
                for _ in 0..2 {
                    let started = Instant::now();
                    regional = render_region_timed(
                        start,
                        region,
                        plan,
                        &base,
                        adjustments,
                        &|| false,
                        &mut Vec::new(),
                    )
                    .expect("regional development");
                    runs.push(ms(started));
                }
                let regional = regional.unwrap_or_else(|| {
                    panic!("{label}/{start_label}/{region:?}: regional development refused")
                });
                let expected = redlnx_render::pipeline::region_image(&full, region);
                let differing = regional
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                let max_delta = regional
                    .pixels
                    .iter()
                    .zip(&expected.pixels)
                    .flat_map(|(a, b)| (0..3).map(move |c| (a[c] - b[c]).abs()))
                    .fold(0.0_f32, f32::max);
                println!(
                    "[real-raw-regions] {label}/{start_label} {}x{}: {:.0} ms cold, {:.0} ms warm, before halo {} (differing {differing}, max delta {max_delta:.3e})",
                    region.width, region.height, runs[0], runs[1], plan.before.halo
                );
                if differing != 0 {
                    failures.push(format!("{label}/{start_label}/{region:?}: {differing}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "regions that are not the crop of the full frame: {failures:#?}"
    );
}

/// Luma texture and edges with no chroma noise, so the economic cut's
/// frame-global starved-chroma row does not engage.
fn achromatic_textured_frame(width: usize, height: usize) -> RawLinearFrame {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width - 1) as f32;
            let fy = y as f32 / (height - 1) as f32;
            let step = if (x / 13 + y / 9) % 2 == 0 { 0.0 } else { 0.3 };
            let ripple = 0.05 * ((x as f32 * 1.9).sin() * (y as f32 * 1.1).cos());
            let blob = if (x / 37 + y / 53) % 5 == 0 { 1.5 } else { 0.0 };
            let v = 0.2 + 0.4 * fx + 0.2 * fy + step + ripple + blob;
            rgb.extend([v * 1.05, v, v * 0.92]);
        }
    }
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        rgb,
        SYNTH_CAM_TO_XYZ,
        [1.8, 1.0, 1.35, 1.0],
        "RegionalBase",
    )
}
