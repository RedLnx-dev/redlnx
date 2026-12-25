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
// Golden gates for the terminal display pipeline: the shader against the CPU
// seam (`display_cm` matrix+clamp semantics then `to_srgb_u8`) with the dither
// typed off, dither boundedness/stability with it on, and the CPU/GPU dither
// pattern identity that validates the WGSL Bayer table.

use redlnx_render::color::{mat3_mul_vec3, srgb_encode};
use redlnx_render::gpu::context::{self, GpuContext};
use redlnx_render::gpu::spatial::GpuImage;
use redlnx_render::pipeline::LinearImage;
use redlnx_render::presenter::display::{
    ClipRect, ImagePlacement, SurfaceDraw, render_offscreen, render_offscreen_format,
};
use redlnx_render::presenter::dither::DitherMode;

/// A wide-gamut stand-in monitor matrix (sRGB → opRGB-linear primaries),
/// the same construction `display_cm` performs from an ICC profile.
fn wide_gamut_matrix() -> [[f32; 3]; 3] {
    use redlnx_render::color::{BRADFORD_D50_TO_D65, XYZ_D65_TO_SRGB, inv3, mat3_mul_mat3};
    let icc = redlnx_render::icc::icc_bytes(redlnx_render::color::OutputProfile::AdobeRgb);
    let monitor =
        redlnx_render::icc::parse_matrix_profile(&icc).expect("AdobeRGB profile is matrix-shaper");
    let srgb_to_xyz_d65 = inv3(&XYZ_D65_TO_SRGB).unwrap();
    let bradford = inv3(&BRADFORD_D50_TO_D65).unwrap();
    let srgb_to_xyz_d50 = mat3_mul_mat3(&bradford, &srgb_to_xyz_d65);
    let xyz_d50_to_monitor = inv3(&monitor.rgb_to_xyz_d50).unwrap();
    mat3_mul_mat3(&xyz_d50_to_monitor, &srgb_to_xyz_d50)
}

/// Danger population: blacks, near-black steps (where false contours appear),
/// midtones, primaries, highlights, out-of-range values.
fn danger_plane(w: u32, h: u32) -> LinearImage {
    const VALUES: [[f32; 3]; 20] = [
        [0.0, 0.0, 0.0],
        [1e-7, 1e-7, 1e-7],
        [0.0005, 0.0005, 0.0005],
        [0.001, 0.001, 0.001],
        [0.0015, 0.0015, 0.0015],
        [0.002, 0.002, 0.002],
        [0.0031308 / 12.92, 0.0031308 / 12.92, 0.0031308 / 12.92],
        [0.004, 0.004, 0.004],
        [0.01, 0.01, 0.01],
        [0.05, 0.05, 0.05],
        [0.117, 0.2, 0.31],
        [0.5, 0.5, 0.5],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.9405, 0.9756, 1.0827],
        [-0.25, 0.5, 1.5],
        [2.0, 2.0, 2.0],
        [8.0, 1.0, 12.0],
        [-1e-4, -1e-4, -1e-4],
    ];
    let pixels: Vec<_> = (0..(w * h) as usize)
        .map(|i| VALUES[i % VALUES.len()])
        .collect();
    LinearImage {
        width: w,
        height: h,
        pixels,
    }
}

fn cpu_reference(image: &LinearImage, cm: Option<[[f32; 3]; 3]>) -> Vec<u8> {
    image
        .pixels
        .iter()
        .flat_map(|px| {
            let mut rgb = *px;
            if let Some(m) = cm {
                let o = mat3_mul_vec3(&m, rgb);
                rgb = [
                    o[0].clamp(0.0, 1.0),
                    o[1].clamp(0.0, 1.0),
                    o[2].clamp(0.0, 1.0),
                ];
            }
            [
                (srgb_encode(rgb[0]) * 255.0).round().clamp(0.0, 255.0) as u8,
                (srgb_encode(rgb[1]) * 255.0).round().clamp(0.0, 255.0) as u8,
                (srgb_encode(rgb[2]) * 255.0).round().clamp(0.0, 255.0) as u8,
            ]
        })
        .collect()
}

fn gpu_display(
    ctx: &GpuContext,
    image: &LinearImage,
    mode: DitherMode,
    cm: Option<[[f32; 3]; 3]>,
) -> Vec<u8> {
    let frame = GpuImage::upload(ctx, image).expect("upload display input");
    let rgba = render_offscreen(ctx, &frame, mode, cm).expect("offscreen display pass");
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| &px[..3])
        .copied()
        .collect()
}

/// The display shader's DN on the danger plane, with and without a monitor
/// matrix, against its GPU golden.
#[test]
fn display_shader_gpu_golden() {
    let ctx = context::try_init().expect("presenter golden requires a wgpu adapter");
    let image = danger_plane(64, 48);
    for (label, golden) in ["cm-off", "cm-wide-gamut"]
        .into_iter()
        .zip(DISPLAY_SHADER_GPU_GOLDEN)
    {
        let cm = (label == "cm-wide-gamut").then(wide_gamut_matrix);
        let gpu = gpu_display(ctx, &image, DitherMode::Off, cm);
        super::harness::assert_gpu_golden(label, gpu.into_iter().map(f32::from), golden);
    }
}

const DISPLAY_SHADER_GPU_GOLDEN: [[f64; 2]; 2] = [
    [119.02051116838467, 25939.066641161942],
    [123.25653278923252, 26113.930978397064],
];

#[test]
fn display_shader_matches_the_cpu_seam_within_one_dn_cpu_parity() {
    let _ = tracing_subscriber::fmt().with_target(false).try_init();
    let ctx = context::try_init().expect("presenter golden requires a wgpu adapter");
    println!(
        "[presenter] adapter: {} ({})",
        ctx.adapter_name, ctx.backend
    );
    let image = danger_plane(64, 48);
    for label in ["cm-off", "cm-wide-gamut"] {
        let cm = (label == "cm-wide-gamut").then(wide_gamut_matrix);
        let cpu = cpu_reference(&image, cm);
        let gpu = gpu_display(ctx, &image, DitherMode::Off, cm);
        let max = cpu
            .iter()
            .zip(&gpu)
            .map(|(c, g)| i32::from(*c) - i32::from(*g))
            .map(i32::abs)
            .max()
            .unwrap();
        println!("[presenter] {label}: max |DN| = {max}");
        assert!(
            max <= 1,
            "{label}: display shader diverges from the CPU seam by {max} DN"
        );
    }
}

#[test]
fn bgra_and_rgba_targets_return_identical_logical_colors() {
    let ctx = context::try_init().expect("presenter golden requires a wgpu adapter");
    let image = danger_plane(20, 13);
    let frame = GpuImage::upload(ctx, &image).expect("upload display input");
    let draw = SurfaceDraw {
        source_quad: None,
        placement: ImagePlacement {
            x: 0,
            y: 0,
            width: image.width,
            height: image.height,
        },
        clip: ClipRect {
            x: 0,
            y: 0,
            width: image.width,
            height: image.height,
        },
        surface_width: image.width,
        surface_height: image.height,
        rotation_degrees: 13.5,
        dither: DitherMode::Off,
        cm: Some(wide_gamut_matrix()),
        backdrop: None,
        clipping: Default::default(),
        proof: None,
        stripe: 1,
    };
    let rgba = render_offscreen_format(ctx, &frame, wgpu::TextureFormat::Rgba8Unorm, &draw)
        .expect("RGBA display target");
    let bgra = render_offscreen_format(ctx, &frame, wgpu::TextureFormat::Bgra8Unorm, &draw)
        .expect("BGRA display target");
    assert_eq!(rgba, bgra);
}
