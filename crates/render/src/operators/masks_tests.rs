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
use redlnx_common::LuminanceRange;

/// Test grid side. 8x8 keeps the spatial operators well-defined while
/// the column-0 linear mask gives a crisp masked/unmasked partition.
const W: usize = 8;

/// 8-wide grid image for the geometric-mask tests.
fn img(pixels: Vec<[f32; 3]>) -> LinearImage {
    LinearImage {
        width: W as u32,
        height: (pixels.len() / W) as u32,
        pixels,
    }
}

/// 1-row strip image. Range masks are content-driven and ignore geometry,
/// so a flat strip is the natural shape for luma/colour-selection tests.
fn row(pixels: Vec<[f32; 3]>) -> LinearImage {
    LinearImage {
        width: pixels.len() as u32,
        height: 1,
        pixels,
    }
}

/// True for the pixels the column-0 mask leaves untouched (x > 0).
fn is_unmasked(i: usize) -> bool {
    !i.is_multiple_of(W)
}

/// High local-contrast, colour-rich 8x8. Pixel 0 is a bright warm
/// colour and pixel 1 (its right neighbour) is near-black, so both the
/// point-zone tone ops and the spatial ops have something to act on.
fn textured() -> Vec<[f32; 3]> {
    let mut v = Vec::with_capacity(W * W);
    for i in 0..(W * W) {
        let a = ((i * 37) % 11) as f32 / 10.0;
        let b = ((i * 53) % 7) as f32 / 6.0;
        let c = ((i * 17) % 13) as f32 / 12.0;
        v.push([0.05 + 0.9 * a, 0.05 + 0.9 * b, 0.05 + 0.9 * c]);
    }
    v[0] = [0.62, 0.40, 0.30];
    v[1] = [0.04, 0.05, 0.06];
    v
}

fn changed(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).any(|c| (a[c] - b[c]).abs() > 1e-6)
}

fn with<F: FnOnce(&mut MaskAdjustments)>(f: F) -> MaskAdjustments {
    let mut a = MaskAdjustments::default();
    f(&mut a);
    a
}

// ---- all-identity is a true no-op (bit-identical) ----

#[test]
fn every_scalar_axis_matches_full_frame_at_full_weight_with_half_coverage() {
    // The 8x8 danger-zone cell, tiled to `side`.
    let cell = |side: usize| {
        let mut base = Vec::with_capacity(side * side);
        for y in 0..side {
            let row = (0..side / 2)
                .map(|x| {
                    let (x, y) = (x % (W / 2), y % W);
                    let r = 0.03 + 0.12 * x as f32 + 0.07 * y as f32;
                    let g = 0.02 + 0.08 * ((x + 2 * y) % 4) as f32;
                    let b = 0.04 + 0.11 * ((3 * x + y) % 4) as f32;
                    [r, g, b]
                })
                .collect::<Vec<_>>();
            base.extend_from_slice(&row);
            base.extend_from_slice(&row);
        }
        base
    };

    for field in &MaskAdjustments::SCALAR_FIELDS {
        // Texture and Clarity run a pyramid sized on the frame, with no level
        // under 128 px: they take the cell tiled to a frame it can act on.
        let side = if matches!(field.name, "clarity" | "texture") {
            256
        } else {
            W
        };
        let base = cell(side);
        let frame = |pixels: Vec<[f32; 3]>| LinearImage {
            width: side as u32,
            height: side as u32,
            pixels,
        };
        let half = (0..side * side)
            .map(|i| if i % side < side / 2 { 1.0 } else { 0.0 })
            .collect::<Vec<_>>();
        let full = vec![1.0; side * side];
        // `skin_tone` is skipped: its magnitude is a robust statistic over
        // the selected pixels, so half and full coverage measure different
        // skin clouds and rightly rotate by different angles. The operator's
        // own tests cover it.
        if field.name == "skin_tone" {
            continue;
        }
        let values = if field.min < 0.0 {
            vec![field.min, field.max]
        } else {
            vec![field.max]
        };
        for value in values {
            let mut adj = MaskAdjustments::default();
            (field.set)(&mut adj, value);
            let source = frame(base.clone());
            let mut local = frame(base.clone());
            let mut global = frame(base.clone());
            apply_masked(&source, &mut local, &adj, &half, DetailScale::NATIVE, None);
            apply_masked(&source, &mut global, &adj, &full, DetailScale::NATIVE, None);

            for (i, base_pixel) in base.iter().enumerate() {
                if i % side < side / 2 {
                    assert_eq!(
                        local.pixels[i], global.pixels[i],
                        "{}={value} differs from full-frame magnitude at pixel {i}",
                        field.name
                    );
                } else {
                    assert_eq!(
                        local.pixels[i], *base_pixel,
                        "{}={value} touched pixel {i} outside the mask",
                        field.name
                    );
                }
            }

            if field.name != "curve_refine_saturation" {
                assert!(
                    (0..base.len())
                        .any(|i| { i % side < side / 2 && changed(local.pixels[i], base[i]) }),
                    "{}={value} must engage on the danger-zone input",
                    field.name
                );
            }
        }
    }
}

// ---- point adjustments ----

// ---- new wired adjustments: each changes only the masked region ----

// ---- excluded fields are genuine no-ops (declared unwired) ----

// ---- geometry refactor guards ----

// ---- Range mask (content-based luma / colour selection) ----

/// Luma-only Range mask selecting shadows ([0,30] with feather 10) carrying
/// a single exposure adjustment. Colour selection is off.
fn shadow_exposure_mask(exposure: f32) -> RangeMask {
    let mut m = RangeMask::default();
    m.color_range.enabled = false;
    m.luminance_range = LuminanceRange {
        enabled: true,
        min: 0.0,
        max: 30.0,
        feather: 10.0,
        invert: false,
        raw_range: None,
        sample_type: None,
        depth_sample_info: None,
    };
    m.adjustments.exposure = exposure;
    m
}

/// The frozen selection: the weight map is computed from the PRE-adjustment
/// content, so a point-subset exposure push that lifts the pixels out of
/// the luminance band must not un-select them mid-apply — the spatial ops
/// still act on the originally selected pixels.
#[test]
fn range_selection_is_frozen_before_adjustments_run() {
    let dark = [0.01_f32, 0.01, 0.01];
    let mut m = shadow_exposure_mask(4.0); // +4 EV: leaves the shadow band
    m.adjustments.saturation = 90.0;
    let mut image = row(vec![dark, dark, [0.9, 0.9, 0.9]]);
    apply(&mut image, &[Mask::Range(m)], DetailScale::NATIVE);
    assert!(
        image.pixels[0][0] > dark[0] * 8.0,
        "the +4 EV push must land on the originally selected shadow pixel, got {:?}",
        image.pixels[0]
    );
}

// ---- Brush / Combined wiring through the full apply path ----

// ---- semantic masks through the raster seam ----

/// Fake producer: a W×W raster selecting column 0, offered for every
/// id/kind.
struct ColumnZeroRaster(Vec<f32>);

impl ColumnZeroRaster {
    fn new() -> Self {
        let mut weights = vec![0.0; W * W];
        for row in 0..W {
            weights[row * W] = 1.0;
        }
        Self(weights)
    }
}

impl MaskRasterSource for ColumnZeroRaster {
    fn raster(
        &self,
        _mask_id: &str,
        _kind: SemanticMaskKind,
    ) -> Option<crate::operators::masks_semantic::RasterRef<'_>> {
        Some(crate::operators::masks_semantic::RasterRef {
            width: W as u32,
            height: W as u32,
            weights: &self.0,
        })
    }
}

#[test]
fn depth_range_uses_cached_depth_raster_through_apply_masked() {
    use redlnx_common::DepthRangeMask;
    let base = textured();
    let depth = Mask::DepthRange(DepthRangeMask {
        depth_ref: "depth-base".to_string(),
        near: 0.9,
        far: 1.0,
        feather: 0.0,
        adjustments: with(|adjustments| adjustments.exposure = 1.0),
        ..DepthRangeMask::default()
    });
    let mut image = img(base.clone());
    apply_with_rasters(
        &mut image,
        &[depth],
        DetailScale::NATIVE,
        &ColumnZeroRaster::new(),
    );
    assert!(changed(image.pixels[0], base[0]));
    for (index, base_pixel) in base.iter().enumerate() {
        if is_unmasked(index) {
            assert_eq!(image.pixels[index], *base_pixel);
        }
    }
}
