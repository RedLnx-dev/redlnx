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

use super::*;
use redlnx_common::{CropSettings, PerspectiveSettings};

fn assert_same_pixels(a: &LinearImage, b: &LinearImage) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    for (i, (pa, pb)) in a.pixels.iter().zip(b.pixels.iter()).enumerate() {
        for c in 0..3 {
            assert_eq!(pa[c].to_bits(), pb[c].to_bits(), "pixel {i} channel {c}");
        }
    }
}

fn warp_reference(image: &mut LinearImage, hinv: &Mat3, fit: Option<FitRect>) {
    let w = image.width as usize;
    let h = image.height as usize;
    if w == 0 || h == 0 {
        return;
    }
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let half = cx.max(cy).max(1.0);
    let src = std::mem::take(&mut image.pixels);
    let sref: &[[f32; 3]] = &src;
    let m = hinv;
    let affine = m[2][0].abs() < 1e-9 && m[2][1].abs() < 1e-9 && (m[2][2] - 1.0).abs() < 1e-9;
    let fit = fit.unwrap_or(FitRect {
        x0: 0,
        y0: 0,
        x1: w,
        y1: h,
    });
    let (fw, fh) = (fit.width(), fit.height());
    image.pixels = crate::pipeline::fill_rows(fw, fh, |y, row| {
        for (x, dst) in row.iter_mut().enumerate() {
            *dst = warp_pixel(
                sref,
                w,
                h,
                cx,
                cy,
                half,
                m,
                affine,
                (x + fit.x0) as f32,
                (y + fit.y0) as f32,
                false,
            );
        }
    });
    image.width = fw as u32;
    image.height = fh as u32;
}

fn apply_reference(image: &mut LinearImage, settings: &TransformSettings) {
    if settings.flip_horizontal {
        orientation::apply(image, 2);
    }
    if settings.flip_vertical {
        orientation::apply(image, 4);
    }
    if !is_identity_homography(settings)
        && let Some(hinv) = invert3(&build_homography(settings))
    {
        let fit = if settings.crop.enabled {
            None
        } else {
            crop_to_fill_rect(image.width as usize, image.height as usize, &hinv, settings)
        };
        warp_reference(image, &hinv, fit);
    }
    if settings.crop.enabled {
        crop(image, settings, DetailScale::NATIVE);
    }
}

fn img(pixels: Vec<[f32; 3]>, width: u32) -> LinearImage {
    let height = (pixels.len() as u32) / width;
    LinearImage {
        width,
        height,
        pixels,
    }
}

fn ramp(w: usize, h: usize) -> LinearImage {
    // A diagonal ramp so any geometric move is detectable.
    let mut px = vec![[0.0_f32; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let v = (x as f32 / w as f32 + y as f32 / h as f32) * 0.5;
            px[y * w + x] = [v, v * 0.5, 1.0 - v];
        }
    }
    img(px, w as u32)
}

fn ts(
    rotation: f32,
    perspective: PerspectiveSettings,
    crop: CropSettings,
    fh: bool,
    fv: bool,
) -> TransformSettings {
    let mut t = TransformSettings::default();
    t.rotation = rotation;
    t.perspective = perspective;
    t.crop = crop;
    t.flip_horizontal = fh;
    t.flip_vertical = fv;
    t
}

#[test]
fn tiled_matches_reference_projective_affine_and_straighten() {
    let cases = {
        let mut projective = PerspectiveSettings::default();
        projective.vertical = 35.0;
        projective.horizontal = -20.0;
        let mut affine = PerspectiveSettings::default();
        affine.rotate = 4.0;
        affine.aspect = -12.0;
        affine.offset_x = 8.0;
        [
            ts(2.0, projective, CropSettings::default(), false, false),
            ts(0.0, affine, CropSettings::default(), false, false),
            ts(
                7.0,
                PerspectiveSettings::default(),
                CropSettings::default(),
                false,
                false,
            ),
        ]
    };
    for settings in cases {
        let mut tiled = ramp(512, 512);
        let mut reference = tiled.clone();
        apply(&mut tiled, &settings);
        apply_reference(&mut reference, &settings);
        assert_same_pixels(&tiled, &reference);
    }
}

/// The native extent the transform reads is the post-EXIF one. The helper
/// transposes exactly the orientations that transpose the buffer, leaves the
/// rest alone, and the resolved plan then frames the whole-pixel portrait
/// crop (RAW 6000x4000 with EXIF 6 -> buffer 4000x6000).
#[test]
fn the_transform_native_extent_follows_the_exif_transpose() {
    let raw = Some((6000_u32, 4000_u32));
    for tag in 1..=8_u16 {
        let expected = if matches!(tag, 5..=8) {
            Some((4000, 6000))
        } else {
            raw
        };
        assert_eq!(transform_native(raw, Some(tag)), expected, "EXIF {tag}");
    }
    assert_eq!(transform_native(raw, None), raw);
    assert_eq!(transform_native(None, Some(6)), None);

    let mut crop = CropSettings::default();
    crop.enabled = true;
    crop.left = 0.1234;
    crop.top = 0.0777;
    crop.right = 0.8888;
    crop.bottom = 0.9333;
    let settings = TransformSettings {
        crop,
        ..TransformSettings::default()
    };
    let plan = ResolvedTransform::resolve(
        4000,
        6000,
        &settings,
        DetailScale::NATIVE,
        transform_native(raw, Some(6)),
    );
    assert_eq!(plan.output_dimensions(), (3061, 5134));
}
