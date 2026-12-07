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

//! Relative-depth defocus using a symmetric variable-radius gather.
//! The minimum of source/target radii protects focused edges, following Blender's
//! compositor_bokeh_blur_variable_size.glsl (GPL-2.0-or-later), with a circular
//! or regular-polygon aperture. Radii beyond `NEAR_REACH` gather on a reduced
//! grid built only from defocused pixels, so a sharp subject does not bleed into
//! the background behind it and the cost stays bounded at full size.
//! DA2 inverse-depth differences determine relative blur, not physical focus distance.

use crate::{
    operators::masks_semantic::{MaskRasterSource, RasterRef, SemanticMaskKind},
    pipeline::LinearImage,
};
use rayon::prelude::*;
use redlnx_common::LensBlurSettings;

/// Defocus radius per unit of relative depth at Amount 100, as a fraction of
/// the frame's long side: a fast portrait lens throws a distant background to
/// a disc of a few percent of the frame.
const RELATIVE_RADIUS: f32 = 0.04;

/// Radii up to this many px gather at full resolution; the far field gathers
/// on cells of [`reduction`] px.
pub const NEAR_REACH: f32 = 16.0;

/// Largest defocus radius, in px of a canvas whose long side is `canvas_long`.
pub fn blur_radius(settings: &LensBlurSettings, canvas_long: u32) -> f32 {
    RELATIVE_RADIUS * (settings.blur_amount / 100.0).clamp(0.0, 1.0) * canvas_long as f32
}

/// Cell size of the far-field grid for the largest radius; 1 = no far field.
pub fn reduction(max_radius: f32) -> u32 {
    (max_radius / NEAR_REACH).ceil().max(1.0) as u32
}

/// Halo a region needs around itself: the widest aperture plus two cells.
pub fn region_support(settings: &LensBlurSettings, canvas_long: u32) -> u32 {
    let max_radius = blur_radius(settings, canvas_long);
    let reach = Aperture::reach(Aperture::of(settings).as_ref());
    (max_radius * reach).ceil() as u32 + 2 * reduction(max_radius)
}

/// Share of the far field in a pixel's defocus: none up to half of
/// `NEAR_REACH`, all of it from `NEAR_REACH` on.
pub fn far_share(radius: f32) -> f32 {
    let t = ((radius - NEAR_REACH * 0.5) / (NEAR_REACH * 0.5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Most blades a polygonal aperture takes; beyond it the polygon reads as a circle.
pub const MAX_BLADES: usize = 12;

/// The aperture of the defocus kernel. `bokeh_shape` counts the diaphragm blades
/// (3..=12, rotated by `bokeh_rotation` degrees); any other value is the circular
/// aperture. A polygon has the area of the circle of the same radius, so the
/// blade count changes the bokeh's shape and not the strength of the blur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aperture {
    /// Outward edge normals, negated: the gather reads source `j` for output `i`
    /// at offset `j - i`, so the reflected aperture draws a point light upright.
    normals: [[f32; 2]; MAX_BLADES],
    blades: usize,
    /// Inradius and circumradius per unit circle radius.
    inradius: f32,
    circumradius: f32,
}

impl Aperture {
    pub fn of(settings: &LensBlurSettings) -> Option<Self> {
        let blades = usize::try_from(settings.bokeh_shape).ok()?;
        if !(3..=MAX_BLADES).contains(&blades) {
            return None;
        }
        let sector = std::f32::consts::TAU / blades as f32;
        let circumradius = (std::f32::consts::TAU / (blades as f32 * sector.sin())).sqrt();
        // The first vertex points up (image y grows downward); edge k lies
        // between vertices k and k + 1.
        let first = -std::f32::consts::FRAC_PI_2 + settings.bokeh_rotation.to_radians();
        let mut normals = [[0.0; 2]; MAX_BLADES];
        for (k, normal) in normals.iter_mut().enumerate().take(blades) {
            let angle = first + (k as f32 + 0.5) * sector;
            *normal = [-angle.cos(), -angle.sin()];
        }
        Some(Self {
            normals,
            blades,
            inradius: circumradius * (sector / 2.0).cos(),
            circumradius,
        })
    }

    pub fn blades(&self) -> u32 {
        self.blades as u32
    }

    pub fn inradius(&self) -> f32 {
        self.inradius
    }

    pub fn normals(&self) -> &[[f32; 2]] {
        &self.normals[..self.blades]
    }

    /// Farthest tap from the centre per unit radius.
    pub fn reach(aperture: Option<&Self>) -> f32 {
        aperture.map_or(1.0, |aperture| aperture.circumradius)
    }

    /// Coverage of the tap at `(dx, dy)` by an aperture of radius `support`,
    /// with a one-pixel edge.
    fn weight(aperture: Option<&Self>, dx: i32, dy: i32, support: f32) -> f32 {
        let distance = match aperture {
            None => ((dx * dx + dy * dy) as f32).sqrt(),
            Some(aperture) => {
                aperture
                    .normals()
                    .iter()
                    .map(|n| dx as f32 * n[0] + dy as f32 * n[1])
                    .fold(f32::NEG_INFINITY, f32::max)
                    + support * (1.0 - aperture.inradius)
            }
        };
        (support - distance).clamp(0.0, 1.0)
    }
}

// Integer pixel-centre ratios avoid CPU/device coordinate rounding at large preview sizes.
fn depth_weights(width: u32, height: u32, raster: RasterRef<'_>) -> Vec<f32> {
    let axis = |position: u32, source: u32, destination: u32| {
        let denominator = 2 * u64::from(destination);
        let numerator = ((2 * u64::from(position) + 1) * u64::from(source))
            .saturating_sub(u64::from(destination))
            .min(u64::from(source - 1) * denominator);
        (
            numerator / denominator,
            (numerator % denominator) as f32 / denominator as f32,
        )
    };
    (0..width as usize * height as usize)
        .into_par_iter()
        .map(|i| {
            let (x, fx) = axis(i as u32 % width, raster.width, width);
            let (y, fy) = axis(i as u32 / width, raster.height, height);
            let x1 = (x + 1).min(u64::from(raster.width - 1));
            let y1 = (y + 1).min(u64::from(raster.height - 1));
            let at = |x, y| raster.weights[(y * u64::from(raster.width) + x) as usize];
            let top = at(x, y) * (1.0 - fx) + at(x1, y) * fx;
            let bottom = at(x, y1) * (1.0 - fx) + at(x1, y1) * fx;
            (top * (1.0 - fy) + bottom * fy).clamp(0.0, 1.0)
        })
        .collect()
}

pub fn boosted_pixel(pixel: [f32; 3], settings: &LensBlurSettings) -> [f32; 3] {
    let threshold = (settings.highlights_threshold / 100.0).clamp(0.0, 1.0);
    let boost = (settings.highlights_boost / 100.0).clamp(0.0, 1.0);
    let luma = pixel[0] * 0.2126 + pixel[1] * 0.7152 + pixel[2] * 0.0722;
    let lift = 1.0 + boost * 2.0 * (luma - threshold).max(0.0) / (1.0 - threshold).max(1e-3);
    pixel.map(|value| value * lift)
}

pub fn apply_with_rasters(
    image: &mut LinearImage,
    settings: &LensBlurSettings,
    scale: f32,
    rasters: &dyn MaskRasterSource,
) {
    if !settings.enabled || settings.blur_amount < 0.5 || image.pixels.is_empty() {
        return;
    }
    let Some(focus) = settings.depth_focus else {
        super::apply(image, settings, scale);
        return;
    };
    let Some(raster) = rasters.raster("", SemanticMaskKind::Depth) else {
        return;
    };
    let aperture = Aperture::of(settings);
    let aperture = aperture.as_ref();
    let depths = depth_weights(image.width, image.height, raster);
    let max_radius = blur_radius(settings, image.width.max(image.height));
    let radii: Vec<f32> = depths
        .par_iter()
        .map(|depth| {
            max_radius
                * ((depth - focus.clamp(0.0, 1.0)).abs()
                    - settings.depth_focus_width.clamp(0.0, 1.0) * 0.5)
                    .max(0.0)
        })
        .collect();
    let frame = Frame {
        pixels: &image.pixels,
        radii: &radii,
        width: image.width as usize,
        height: image.height as usize,
    };
    let cell = reduction(max_radius) as usize;
    let far = (cell > 1).then(|| FarField::gather(&frame, cell, aperture, settings));
    let pixels = (0..frame.pixels.len())
        .into_par_iter()
        .map(|i| {
            let source = frame.pixels[i];
            let radius = radii[i];
            if radius < 1.0 {
                return source;
            }
            let (x, y) = (i % frame.width, i / frame.width);
            let (sample, share) = match &far {
                Some(far) if far_share(radius) > 0.0 => {
                    let (sample, confidence) = far.sample(x, y, radius);
                    (sample, far_share(radius) * confidence)
                }
                _ => ([0.0; 3], 0.0),
            };
            let mut blurred = [0.0; 3];
            if share < 1.0 {
                // Where the cells hold no defocus like this pixel's (the edge of
                // a sharp subject) the near gather stands in, at most NEAR_REACH.
                let near = frame.gather(x, y, radius.min(NEAR_REACH), aperture, settings);
                blurred = near.map(|value| value * (1.0 - share));
            }
            if share > 0.0 {
                for c in 0..3 {
                    blurred[c] += sample[c] * share;
                }
            }
            let blend = (radius - 1.0).clamp(0.0, 1.0);
            std::array::from_fn(|c| source[c] + (blurred[c] - source[c]) * blend)
        })
        .collect();
    image.pixels = pixels;
}

struct Frame<'a> {
    pixels: &'a [[f32; 3]],
    radii: &'a [f32],
    width: usize,
    height: usize,
}

impl Frame<'_> {
    /// Full-resolution gather of the pixel at `(x, y)` with defocus `radius`.
    fn gather(
        &self,
        x: usize,
        y: usize,
        radius: f32,
        aperture: Option<&Aperture>,
        settings: &LensBlurSettings,
    ) -> [f32; 3] {
        let (width, height) = (self.width as i32, self.height as i32);
        let (x, y) = (x as i32, y as i32);
        let search = (radius * Aperture::reach(aperture)).floor() as i32;
        let mut sum = [0.0; 3];
        let mut count = 0.0;
        for dy in -search..=search {
            for dx in -search..=search {
                let j =
                    ((y + dy).clamp(0, height - 1) * width + (x + dx).clamp(0, width - 1)) as usize;
                let support = radius.min(self.radii[j]);
                // A one-pixel aperture edge keeps subpixel depth resampling continuous.
                let weight = Aperture::weight(aperture, dx, dy, support);
                if weight == 0.0 {
                    continue;
                }
                let pixel = boosted_pixel(self.pixels[j], settings);
                for c in 0..3 {
                    sum[c] += pixel[c] * weight;
                }
                count += weight;
            }
        }
        sum.map(|value| value / count)
    }
}

/// The defocus of radii beyond the near gather, on `cell`-px cells holding the
/// mean of their defocused pixels. A cell without any is empty: it lends no
/// colour to its neighbours and takes no part in the upsampling.
struct FarField {
    cell: usize,
    width: usize,
    height: usize,
    /// Gathered RGB and coverage, or zeros for an empty cell.
    cells: Vec<[f32; 4]>,
    /// Mean defocus radius of each cell's members, in cells.
    radii: Vec<f32>,
}

impl FarField {
    fn gather(
        frame: &Frame<'_>,
        cell: usize,
        aperture: Option<&Aperture>,
        settings: &LensBlurSettings,
    ) -> Self {
        let width = frame.width.div_ceil(cell);
        let height = frame.height.div_ceil(cell);
        // Mean boosted colour, radius in cells and coverage of each cell.
        let reduced: Vec<([f32; 3], f32, f32)> = (0..width * height)
            .into_par_iter()
            .map(|index| {
                let (x0, y0) = (index % width * cell, index / width * cell);
                let (x1, y1) = ((x0 + cell).min(frame.width), (y0 + cell).min(frame.height));
                let mut sum = [0.0; 3];
                let mut radius = 0.0;
                let mut members = 0.0;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let j = y * frame.width + x;
                        if frame.radii[j] <= NEAR_REACH * 0.5 {
                            continue;
                        }
                        let pixel = boosted_pixel(frame.pixels[j], settings);
                        for c in 0..3 {
                            sum[c] += pixel[c];
                        }
                        radius += frame.radii[j];
                        members += 1.0;
                    }
                }
                if members == 0.0 {
                    return ([0.0; 3], 0.0, 0.0);
                }
                (
                    sum.map(|value| value / members),
                    radius / members / cell as f32,
                    members / ((x1 - x0) * (y1 - y0)) as f32,
                )
            })
            .collect();
        let (w, h) = (width as i32, height as i32);
        let reach = Aperture::reach(aperture);
        let cells = (0..width * height)
            .into_par_iter()
            .map(|index| {
                let (_, radius, coverage) = reduced[index];
                if coverage == 0.0 {
                    return [0.0; 4];
                }
                let (x, y) = ((index % width) as i32, (index / width) as i32);
                let search = (radius * reach).floor() as i32;
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                for dy in -search..=search {
                    for dx in -search..=search {
                        let j = ((y + dy).clamp(0, h - 1) * w + (x + dx).clamp(0, w - 1)) as usize;
                        let (color, other, cover) = reduced[j];
                        let weight = Aperture::weight(aperture, dx, dy, radius.min(other)) * cover;
                        if weight == 0.0 {
                            continue;
                        }
                        for c in 0..3 {
                            sum[c] += color[c] * weight;
                        }
                        count += weight;
                    }
                }
                [sum[0] / count, sum[1] / count, sum[2] / count, coverage]
            })
            .collect();
        Self {
            cell,
            width,
            height,
            cells,
            radii: reduced.iter().map(|&(_, radius, _)| radius).collect(),
        }
    }

    /// Bilinear sample at the centre of pixel `(x, y)`, weighted by each cell's
    /// coverage and by how close its defocus is to `radius` (a joint bilateral
    /// upsampling), and the confidence of that sample in 0..=1.
    fn sample(&self, x: usize, y: usize, radius: f32) -> ([f32; 3], f32) {
        let axis = |position: usize, cells: usize| {
            let u = (position as f32 + 0.5) / self.cell as f32 - 0.5;
            let lower = u.floor();
            let fraction = u - lower;
            let at = |offset: f32| (lower + offset).clamp(0.0, cells as f32 - 1.0) as usize;
            [(at(0.0), 1.0 - fraction), (at(1.0), fraction)]
        };
        let tolerance = (radius * 0.5).max(NEAR_REACH * 0.5);
        let mut sum = [0.0; 3];
        let mut total = 0.0;
        for (cy, wy) in axis(y, self.height) {
            for (cx, wx) in axis(x, self.width) {
                let index = cy * self.width + cx;
                let cell = self.cells[index];
                let distance = (self.radii[index] * self.cell as f32 - radius).abs();
                let similarity = (1.0 - distance / tolerance).clamp(0.0, 1.0);
                let weight = wx * wy * cell[3] * similarity;
                for c in 0..3 {
                    sum[c] += cell[c] * weight;
                }
                total += weight;
            }
        }
        if total <= 0.0 {
            return ([0.0; 3], 0.0);
        }
        (sum.map(|value| value / total), (total * 2.0).min(1.0))
    }
}
