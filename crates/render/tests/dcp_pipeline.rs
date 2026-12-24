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

//! Synthetic DCP bytes exercise the real reader, camera seam and both display
//! paths. No proprietary profile or photograph is part of this fixture.
use redlnx_common::{CameraProfile, DevelopSettings, FilmSimulation};
use redlnx_core::{
    RawLinearFrame,
    raw_processor::{DcpProfile, parse_dcp_profile},
};
use redlnx_render::{
    color::OutputProfile,
    pipeline::{self, LinearImage, RenderContext},
    preview,
};

fn fixture() -> DcpProfile {
    let floats = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    let longs = |v: &[u32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>();
    let matrix = [4637i32, 2848, 2158, 2582, 6732, 686, 1079, 7, 7165]
        .iter()
        .flat_map(|v| v.to_le_bytes().into_iter().chain(10000i32.to_le_bytes()))
        .collect::<Vec<_>>();
    let tags = vec![
        (50778u16, 3u16, 1u32, 21u16.to_le_bytes().to_vec()),
        (50964, 10, 9, matrix),
        (50937, 4, 3, longs(&[1, 2, 1])),
        (50938, 11, 6, floats(&[0., 1., 1., 25., 0.85, 0.95])),
        (50981, 4, 3, longs(&[1, 2, 1])),
        (50982, 11, 6, floats(&[0., 1., 1., -15., 0.9, 1.])),
        (
            50940,
            11,
            8,
            floats(&[0., 0., 0.25, 0.18, 0.6, 0.7, 1., 1.]),
        ),
        (
            51109,
            10,
            1,
            [-1i32, 4].iter().flat_map(|v| v.to_le_bytes()).collect(),
        ),
    ];
    let data_start = 8 + 2 + tags.len() * 12 + 4;
    let mut bytes = b"II".to_vec();
    bytes.extend(0x4352u16.to_le_bytes());
    bytes.extend(8u32.to_le_bytes());
    bytes.extend((tags.len() as u16).to_le_bytes());
    let mut data = Vec::new();
    for (tag, kind, count, value) in tags {
        bytes.extend(tag.to_le_bytes());
        bytes.extend(kind.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        if value.len() <= 4 {
            bytes.extend(&value);
            bytes.resize(bytes.len() + 4 - value.len(), 0);
        } else {
            bytes.extend(((data_start + data.len()) as u32).to_le_bytes());
            data.extend(value);
        }
    }
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(data);
    parse_dcp_profile(&bytes).expect("valid synthetic DCP")
}

fn frame() -> RawLinearFrame {
    RawLinearFrame::new_synthetic_for_test(
        96,
        64,
        (0..96 * 64)
            .flat_map(|i| {
                [
                    0.01 + (i % 96) as f32 / 260.,
                    0.02 + (i / 96) as f32 / 130.,
                    0.01 + (i % 37) as f32 / 85.,
                ]
            })
            .collect(),
        [
            [0.6, 0.25, 0.1143, 0.],
            [0.25, 0.7, 0.05, 0.],
            [0.05, 0.05, 0.7251, 0.],
        ],
        [1.8, 1., 1.5, 1.],
        "Nikon",
    )
}
fn difference(a: &LinearImage, b: &LinearImage) -> f32 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    a.pixels
        .iter()
        .zip(&b.pixels)
        .flat_map(|(a, b)| (0..3).map(move |c| (a[c] - b[c]).abs()))
        .fold(0., f32::max)
}

#[test]
fn dcp_bytes_reach_preview_export_and_each_component_changes_pixels_gpu() {
    #[cfg(feature = "gpu")]
    assert!(
        redlnx_render::gpu::context::current().is_none(),
        "nextest process isolation required"
    );
    let profile = fixture();
    let input = frame().with_dcp_profile_for_test(profile.clone());
    let ctx = RenderContext::default();
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    let export = pipeline::render_with_profile(&input, &adj, &ctx, OutputProfile::Srgb).unwrap();
    let base = preview::prepare_preview_base_adjusted(&input, &ctx, &adj).unwrap();
    let shown = preview::render_from_base(&base, &adj).unwrap();
    assert!(
        difference(&shown, &export) < 1e-5,
        "DCP preview/export diverge"
    );
    for component in ["matrix", "huesat", "look", "tone", "exposure"] {
        let mut variant = profile.clone();
        match component {
            "matrix" => variant.forward = [None, None],
            "huesat" => variant.hue_sat = [None, None],
            "look" => std::sync::Arc::make_mut(&mut variant.look).table = None,
            "tone" => std::sync::Arc::make_mut(&mut variant.look).tone_curve = Default::default(),
            "exposure" => variant.baseline_exposure_offset = 0.,
            _ => unreachable!(),
        }
        let changed = pipeline::render_with_profile(
            &frame().with_dcp_profile_for_test(variant),
            &adj,
            &ctx,
            OutputProfile::Srgb,
        )
        .unwrap();
        let delta = difference(&export, &changed);
        println!("DCP component {component}: max delta={delta:.8e}");
        assert!(delta > 1e-4, "DCP {component} was lost in the render path");
    }
    // A resolved DCP owns its look even if the caller still carries a native
    // profile and an automatic film simulation. No second tone/B&W pass.
    adj.camera_profile = CameraProfile::FujifilmAcrosYe;
    adj.film_simulation = Some(FilmSimulation::AcrosYe);
    let own = preview::render_from_base(&base, &adj).unwrap();
    assert_eq!(own.pixels, shown.pixels);
    assert!(
        adj.dcp_look.is_none(),
        "render binding must not mutate saved adjustments"
    );
    #[cfg(feature = "gpu")]
    {
        let gpu =
            redlnx_render::gpu::context::try_init().expect("DCP GPU acceptance requires adapter");
        println!("DCP provider: {} / {}", gpu.adapter_name, gpu.backend);
        let gpu_preview = preview::render_from_base(&base, &adj).unwrap();
        let gpu_export =
            pipeline::render_with_profile(&input, &adj, &ctx, OutputProfile::Srgb).unwrap();
        for (name, image) in [("preview", &gpu_preview), ("export", &gpu_export)] {
            let delta = difference(&export, image);
            println!("DCP full {name} CPU/GPU max={delta:.8e}");
            assert!(delta < 1e-4, "DCP full {name} CPU/GPU: {delta}");
        }
    }
}

#[test]
fn selected_temperature_rebuilds_both_dcp_calibrations_without_moving_wb_anchor() {
    let mut profile = fixture();
    profile.illuminants = [Some(3000.), Some(6000.)];
    profile.forward[1] = profile.forward[0].map(|m| m.map(|row| row.map(|v| v * 1.1)));
    profile.hue_sat[1] = profile.hue_sat[0].clone().map(|mut table| {
        table.entries = table
            .entries
            .iter()
            .map(|v| [v[0] + 15., v[1], v[2]])
            .collect();
        table
    });
    let frame = frame().with_dcp_profile_for_test(profile);
    let cold = frame.for_dcp_temperature(3000);
    let warm = frame.for_dcp_temperature(6000);
    assert_ne!(cold.cam_to_xyz(), warm.cam_to_xyz());
    assert_eq!(cold.as_shot_neutral(), warm.as_shot_neutral());
    assert_eq!(cold.data().as_ptr(), warm.data().as_ptr());
    let mut adj = DevelopSettings::default();
    adj.sharpening.amount = 0;
    let ctx = RenderContext::default();
    for kelvin in [3000, 4000, 6000] {
        adj.temperature = kelvin;
        let base = preview::prepare_preview_base_adjusted(&frame, &ctx, &adj).unwrap();
        assert_eq!(base.dcp_temperature, Some(kelvin as u32));
        let shown = preview::render_from_base(&base, &adj).unwrap();
        let exported =
            pipeline::render_with_profile(&frame, &adj, &ctx, OutputProfile::Srgb).unwrap();
        assert!(
            difference(&shown, &exported) < 1e-5,
            "DCP WB {kelvin} preview/export"
        );
    }
}
