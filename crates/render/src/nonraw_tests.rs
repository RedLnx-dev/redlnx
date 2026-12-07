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

// Published ProPhoto colorants authored at full literature precision.
#![allow(clippy::excessive_precision)]

use image::ImageEncoder;

use super::*;
use crate::color::{BRADFORD_D50_TO_D65, XYZ_D65_TO_SRGB, inv3, mat3_mul_mat3, mat3_mul_vec3};
use image::ExtendedColorType;
use tempfile::TempDir;

/// A small set of known linear-sRGB colours: white, black, mid grey and a
/// saturated primary — enough to separate a colour conversion from an OETF.
const SAMPLES: [[f32; 3]; 5] = [
    [1.0, 1.0, 1.0],
    [0.0, 0.0, 0.0],
    [0.18, 0.18, 0.18],
    [0.9, 0.1, 0.05],
    [0.05, 0.7, 0.2],
];

fn device_image<F: Fn([f32; 3]) -> [f32; 3]>(samples: &[[f32; 3]], encode: F) -> image::RgbImage {
    image::RgbImage::from_fn(samples.len() as u32, 1, |x, _| {
        let device = encode(samples[x as usize]);
        image::Rgb(device.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8))
    })
}

fn write_png(path: &Path, image: &image::RgbImage, icc: Option<&[u8]>) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = image::codecs::png::PngEncoder::new(file);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc.to_vec()).unwrap();
    }
    encoder
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .unwrap();
}

fn write_jpeg(path: &Path, image: &image::RgbImage, icc: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 100);
    encoder.set_icc_profile(icc.to_vec()).unwrap();
    encoder
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgb8,
        )
        .unwrap();
}

/// Encode linear-sRGB samples as profile device values, using only the
/// public `OutputProfile` transform (independent of the ICC reader under
/// test), so the round-trip proves the reader inverts the profile.
fn encode_with_output_profile(samples: &[[f32; 3]], profile: OutputProfile) -> image::RgbImage {
    device_image(samples, |linear_srgb| {
        let device_linear = mat3_mul_vec3(&profile.srgb_to_output(), linear_srgb);
        device_linear.map(|c| profile.oetf(c))
    })
}

fn decoded_linear_srgb(path: &Path) -> (Vec<[f32; 3]>, NonRawColorSource) {
    let (image, source) = decode_display_linear_with_source(path).unwrap();
    let shared = render_nonraw_with_profile_luts(
        path,
        &fresh_rendered_adjustments(),
        None,
        OutputProfile::Srgb,
        &[],
    )
    .unwrap();
    assert_eq!((image.width, image.height), (shared.width, shared.height));
    assert_close_to_samples(&shared.pixels, 0.01);
    (image.pixels, source)
}

fn assert_close_to_samples(pixels: &[[f32; 3]], tolerance: f32) {
    assert_eq!(pixels.len(), SAMPLES.len());
    for (got, want) in pixels.iter().zip(SAMPLES.iter()) {
        for channel in 0..3 {
            assert!(
                (got[channel] - want[channel]).abs() <= tolerance,
                "decoded {:?} vs expected {:?} (channel {channel}, tolerance {tolerance})",
                got,
                want
            );
        }
    }
}

/// An opRGB (IEC 61966-2-5) JPEG decodes through its own profile, not as sRGB. The
/// expected values come from the public profile transform, so a reader that
/// guesses sRGB misses the saturated sample by a wide margin.
#[test]
fn adobe_rgb_jpeg_is_interpreted_through_its_icc() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("adobe-rgb.jpg");
    let icc = crate::icc::icc_bytes(OutputProfile::AdobeRgb);
    let image = encode_with_output_profile(&SAMPLES, OutputProfile::AdobeRgb);
    write_jpeg(&path, &image, &icc);

    let (pixels, source) = decoded_linear_srgb(&path);
    assert!(
        matches!(source, NonRawColorSource::EmbeddedIcc { .. }),
        "expected the embedded profile to be interpreted, got {source:?}"
    );
    // JPEG chroma subsampling: 3 DN of linear slack near black; the
    // saturated samples are what prove the primary conversion.
    assert_close_to_samples(&pixels, 0.01);
}

/// ProPhoto RGB (D50-native primaries, gamma 1.8/2.2 fixture): device
/// values leave the sRGB cube and must come back as the original linear
/// sRGB colours through the gamut map.
#[test]
fn prophoto_png_is_interpreted_through_its_icc() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("prophoto.png");
    // ROMM/ProPhoto published D50 colorants.
    let prophoto_d50 = [
        [0.7976749, 0.1351917, 0.0313534],
        [0.2880402, 0.7118741, 0.0000857],
        [0.0000000, 0.0000000, 0.8252100],
    ];
    let gamma = 1.8_f32;
    let icc = crate::icc::d50_test_profile(prophoto_d50, gamma, "ProPhoto fixture");
    // Forward (test-only): linear sRGB -> XYZ D65 -> XYZ D50 -> device.
    let xyz_d65_to_srgb = XYZ_D65_TO_SRGB;
    let srgb_to_xyz_d65 = inv3(&xyz_d65_to_srgb).unwrap();
    let d65_to_d50 = inv3(&BRADFORD_D50_TO_D65).unwrap();
    // The fixture stores the published D50 colorants verbatim; the
    // forward test path inverts exactly those.
    let xyz_d50_to_device = inv3(&prophoto_d50).unwrap();
    let matrix = mat3_mul_mat3(
        &xyz_d50_to_device,
        &mat3_mul_mat3(&d65_to_d50, &srgb_to_xyz_d65),
    );
    let image = device_image(&SAMPLES, |linear_srgb| {
        let device_linear = mat3_mul_vec3(&matrix, linear_srgb);
        device_linear.map(|c| c.max(0.0).powf(1.0 / gamma))
    });
    write_png(&path, &image, Some(&icc));

    let (pixels, source) = decoded_linear_srgb(&path);
    assert!(matches!(source, NonRawColorSource::EmbeddedIcc { .. }));
    assert_close_to_samples(&pixels, 5e-3);
}

/// A malformed profile is reported as malformed — with the legacy pixels —
/// never silently promoted to "colour managed".
#[test]
fn malformed_icc_is_reported_and_falls_back() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("broken-icc.png");
    let image = device_image(&SAMPLES, |linear_srgb| {
        linear_srgb.map(crate::color::srgb_encode)
    });
    write_png(&path, &image, Some(b"this is not an ICC profile"));
    let (pixels, source) = decoded_linear_srgb(&path);
    assert!(
        matches!(source, NonRawColorSource::EmbeddedIccMalformed { .. }),
        "expected malformed, got {source:?}"
    );
    assert_close_to_samples(&pixels, 0.01);
}
