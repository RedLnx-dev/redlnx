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

use image::DynamicImage;
use redlnx_common::sensor_geometry::sensor_to_oriented;
use redlnx_common::{CropSettings, TransformSettings};
use redlnx_render::operators::basic::film_negative::FilmFrame;
use redlnx_render::operators::geometry::transform::pre_geometry_to_display_normalized_unclamped;
use redlnx_render::operators::orientation::display_dimensions;
use serde::{Deserialize, Serialize};

pub const AUTO_CROP_ALGORITHM_VERSION: &str = "auto-crop-v3";

const SUBJECT_FLOOR: f32 = 0.15;
const FACE_CONFIDENCE: f32 = 0.5;
/// Eyes sit about 40% down a face box.
const EYE_LINE: f32 = 0.4;
/// Smallest share of the crop the subject box should cover before zooming in stops paying.
const FILL_MIN: f32 = 0.15;
const BBOX_THRESHOLD: f32 = 0.35;
const POSITION_STEPS: usize = 24;
const SCALES: [f32; 7] = [1.0, 0.9, 0.82, 0.74, 0.66, 0.58, 0.5];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoCropRatio {
    Square,
    Portrait3x4,
    Landscape4x3,
    Portrait4x5,
    Landscape16x9,
    Portrait9x16,
    Ultrawide21x9,
    Landscape3x2,
    Portrait2x3,
    Landscape5x4,
    Landscape7x5,
    Portrait5x7,
}

impl AutoCropRatio {
    pub const ALL: [Self; 12] = [
        Self::Square,
        Self::Portrait3x4,
        Self::Landscape4x3,
        Self::Portrait4x5,
        Self::Landscape16x9,
        Self::Portrait9x16,
        Self::Ultrawide21x9,
        Self::Landscape3x2,
        Self::Portrait2x3,
        Self::Landscape5x4,
        Self::Landscape7x5,
        Self::Portrait5x7,
    ];

    pub fn aspect(self) -> f32 {
        match self {
            Self::Square => 1.0,
            Self::Portrait3x4 => 3.0 / 4.0,
            Self::Landscape4x3 => 4.0 / 3.0,
            Self::Portrait4x5 => 4.0 / 5.0,
            Self::Landscape16x9 => 16.0 / 9.0,
            Self::Portrait9x16 => 9.0 / 16.0,
            Self::Ultrawide21x9 => 21.0 / 9.0,
            Self::Landscape3x2 => 3.0 / 2.0,
            Self::Portrait2x3 => 2.0 / 3.0,
            Self::Landscape5x4 => 5.0 / 4.0,
            Self::Landscape7x5 => 7.0 / 5.0,
            Self::Portrait5x7 => 5.0 / 7.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Square => "1x1",
            Self::Portrait3x4 => "3x4",
            Self::Landscape4x3 => "4x3",
            Self::Portrait4x5 => "4x5",
            Self::Landscape16x9 => "16x9",
            Self::Portrait9x16 => "9x16",
            Self::Ultrawide21x9 => "21x9",
            Self::Landscape3x2 => "3x2",
            Self::Portrait2x3 => "2x3",
            Self::Landscape5x4 => "5x4",
            Self::Landscape7x5 => "7x5",
            Self::Portrait5x7 => "5x7",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CropRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl CropRect {
    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FaceRegion {
    pub bbox: [f32; 4],
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RatioCrop {
    pub ratio: AutoCropRatio,
    pub rect: CropRect,
    pub score: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoCropSuggestion {
    pub algorithm_version: String,
    pub source_width: u32,
    pub source_height: u32,
    pub best_ratio: AutoCropRatio,
    pub best: CropRect,
    /// The crop at the source's own aspect ratio.
    pub original: CropRect,
    pub crops: Vec<RatioCrop>,
}

impl AutoCropSuggestion {
    pub fn crop_for(&self, ratio: AutoCropRatio) -> Option<CropRect> {
        self.crops
            .iter()
            .find(|crop| crop.ratio == ratio)
            .map(|crop| crop.rect)
    }
}

pub fn estimate_horizon_y(image: &DynamicImage) -> Option<f32> {
    let luma = image.thumbnail(256, 256).to_luma8();
    if luma.width() < 8 || luma.height() < 8 {
        return None;
    }
    let start = luma.height() / 5;
    let end = luma.height() * 4 / 5;
    let mut energies = Vec::with_capacity((end - start) as usize);
    for y in start..end {
        let mut energy = 0u64;
        for x in 0..luma.width() {
            energy += u64::from(luma.get_pixel(x, y)[0].abs_diff(luma.get_pixel(x, y - 1)[0]));
        }
        energies.push((y, energy as f64 / f64::from(luma.width())));
    }
    let mean = energies.iter().map(|(_, energy)| energy).sum::<f64>() / energies.len() as f64;
    let (row, peak) = energies
        .into_iter()
        .max_by(|left, right| left.1.total_cmp(&right.1))?;
    (peak >= mean * 1.8).then_some(row as f32 / luma.height() as f32)
}

pub fn crop_window(
    image_width: u32,
    image_height: u32,
    rect: CropRect,
    target_aspect: f32,
) -> (u32, u32, u32, u32) {
    let center_x = (rect.left + rect.right) * 0.5 * image_width as f32;
    let center_y = (rect.top + rect.bottom) * 0.5 * image_height as f32;
    let max_width = (rect.width() * image_width as f32).round().max(1.0);
    let max_height = (rect.height() * image_height as f32).round().max(1.0);
    let (width, height) = if max_width / max_height > target_aspect {
        ((max_height * target_aspect).round().max(1.0), max_height)
    } else {
        (max_width, (max_width / target_aspect).round().max(1.0))
    };
    let width = (width as u32).min(image_width);
    let height = (height as u32).min(image_height);
    let x = (center_x - width as f32 * 0.5)
        .round()
        .clamp(0.0, (image_width - width) as f32) as u32;
    let y = (center_y - height as f32 * 0.5)
        .round()
        .clamp(0.0, (image_height - height) as f32) as u32;
    (x, y, width, height)
}

pub fn suggest_crops(
    source_width: u32,
    source_height: u32,
    map_width: u32,
    map_height: u32,
    weights: &[f32],
    faces: &[FaceRegion],
    horizon_y: Option<f32>,
) -> Result<AutoCropSuggestion, String> {
    if source_width == 0 || source_height == 0 || map_width == 0 || map_height == 0 {
        return Err("auto-crop dimensions must be non-zero".to_string());
    }
    let expected = map_width as usize * map_height as usize;
    if weights.len() != expected {
        return Err(format!(
            "auto-crop foreground map has {} values for {map_width}x{map_height}",
            weights.len()
        ));
    }

    let subject = SubjectMap::new(map_width as usize, map_height as usize, weights);
    let anchor = subject_anchor(&subject, faces);
    let source_aspect = source_width as f32 / source_height as f32;
    let mut crops = Vec::with_capacity(AutoCropRatio::ALL.len());
    for ratio in AutoCropRatio::ALL {
        crops.push(best_for_ratio(
            ratio,
            source_aspect,
            &subject,
            anchor,
            faces,
            horizon_y,
        ));
    }
    let best = crops
        .iter()
        .max_by(|left, right| compare_crops(left, right))
        .expect("ratio list is non-empty");
    let (original, _) = best_rect(
        source_aspect,
        source_aspect,
        &subject,
        anchor,
        faces,
        horizon_y,
    );

    Ok(AutoCropSuggestion {
        algorithm_version: AUTO_CROP_ALGORITHM_VERSION.to_string(),
        source_width,
        source_height,
        best_ratio: best.ratio,
        best: best.rect,
        original,
        crops,
    })
}

fn compare_crops(left: &RatioCrop, right: &RatioCrop) -> std::cmp::Ordering {
    compare_scored((left.rect, left.score), (right.rect, right.score))
}

fn compare_scored(left: (CropRect, f32), right: (CropRect, f32)) -> std::cmp::Ordering {
    let ((left, left_score), (right, right_score)) = (left, right);
    left_score
        .total_cmp(&right_score)
        .then_with(|| right.width().total_cmp(&left.width()))
        .then_with(|| right.height().total_cmp(&left.height()))
        .then_with(|| right.top.total_cmp(&left.top))
        .then_with(|| right.left.total_cmp(&left.left))
}

fn best_for_ratio(
    ratio: AutoCropRatio,
    source_aspect: f32,
    subject: &SubjectMap,
    anchor: Anchor,
    faces: &[FaceRegion],
    horizon_y: Option<f32>,
) -> RatioCrop {
    let (rect, score) = best_rect(
        ratio.aspect(),
        source_aspect,
        subject,
        anchor,
        faces,
        horizon_y,
    );
    RatioCrop {
        ratio,
        rect,
        score: round6(score - ratio_penalty(ratio, source_aspect)),
    }
}

/// What a ratio costs against the source whatever the framing; it only
/// ranks the ratios against each other.
fn ratio_penalty(ratio: AutoCropRatio, source_aspect: f32) -> f32 {
    let mut penalty = 0.0;
    // A square crop has no orientation, so it is never against the source.
    if (ratio.aspect() - 1.0) * (source_aspect - 1.0) < 0.0 {
        penalty += 10.0;
    }
    if ratio == AutoCropRatio::Ultrawide21x9 {
        penalty += 3.0;
    }
    penalty
}

/// The best-scoring crop at `aspect` and its score.
fn best_rect(
    aspect: f32,
    source_aspect: f32,
    subject: &SubjectMap,
    anchor: Anchor,
    faces: &[FaceRegion],
    horizon_y: Option<f32>,
) -> (CropRect, f32) {
    let relative_aspect = aspect / source_aspect;
    let (max_width, max_height) = if relative_aspect <= 1.0 {
        (relative_aspect, 1.0)
    } else {
        (1.0, 1.0 / relative_aspect)
    };
    let mut best: Option<(CropRect, f32)> = None;

    for scale in SCALES {
        let width = max_width * scale;
        let height = max_height * scale;
        for y_step in 0..=POSITION_STEPS {
            let top = (1.0 - height) * y_step as f32 / POSITION_STEPS as f32;
            for x_step in 0..=POSITION_STEPS {
                let left = (1.0 - width) * x_step as f32 / POSITION_STEPS as f32;
                let rect = CropRect {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                };
                let score = score_candidate(rect, subject, anchor, faces, horizon_y);
                let candidate = (rounded_rect(rect), round6(score));
                if best.is_none_or(|current| compare_scored(candidate, current).is_gt()) {
                    best = Some(candidate);
                }
            }
        }
    }

    best.expect("candidate grid is non-empty")
}

fn score_candidate(
    crop: CropRect,
    subject: &SubjectMap,
    anchor: Anchor,
    faces: &[FaceRegion],
    horizon_y: Option<f32>,
) -> f32 {
    let crop_area = crop.width() * crop.height();
    let retained = subject.mass(crop) / subject.total_mass.max(1e-6);
    let bbox_retained = intersection_fraction(subject.bbox, crop);
    let subject_fill = (intersection_area(subject.bbox, crop) / crop_area.max(1e-6)).max(1e-4);

    let inner = inset(crop, crop.width() * 0.025, crop.height() * 0.025);
    let edge_mass =
        (subject.mass(crop) - subject.mass(inner)).max(0.0) / subject.mass(crop).max(1e-6);

    let mut score = retained * 72.0;
    score -= (1.0 - bbox_retained) * 150.0;
    score -= edge_mass * 90.0;
    // Fill and kept area trade on a log scale: while the subject covers less
    // than FILL_MIN, zooming in gains more than the discarded area costs;
    // past it, the largest crop wins, so the source ratio is preferred.
    score -= (FILL_MIN / subject_fill).ln().max(0.0) * 10.0;
    score += crop_area.ln() * 4.0;
    score -= placement_penalty(crop, subject.bbox, anchor) * 24.0;
    if retained < 0.72 {
        score -= (0.72 - retained) * 220.0;
    }

    for face in faces
        .iter()
        .filter(|face| face.confidence >= FACE_CONFIDENCE)
    {
        let face_retained = intersection_fraction(rect_from_bbox(face.bbox), crop);
        score -= (1.0 - face_retained) * 280.0 * face.confidence;
    }

    if let Some(horizon) = horizon_y.filter(|horizon| *horizon > crop.top && *horizon < crop.bottom)
    {
        let relative = (horizon - crop.top) / crop.height();
        let thirds = (relative - 1.0 / 3.0)
            .abs()
            .min((relative - 2.0 / 3.0).abs());
        let edge = relative.min(1.0 - relative);
        score -= thirds * 8.0;
        if edge < 0.08 {
            score -= (0.08 - edge) * 40.0;
        }
    }
    score
}

#[derive(Clone, Copy)]
struct Anchor {
    x: f32,
    y: f32,
    eyes: bool,
}

/// The point composed on the thirds: the eye line of the detected faces,
/// weighted by size and confidence, or the subject centroid without faces.
fn subject_anchor(subject: &SubjectMap, faces: &[FaceRegion]) -> Anchor {
    let (mut x, mut y, mut total) = (0.0, 0.0, 0.0);
    for face in faces
        .iter()
        .filter(|face| face.confidence >= FACE_CONFIDENCE)
    {
        let rect = rect_from_bbox(face.bbox);
        let weight = face.confidence * rect.width() * rect.height();
        x += weight * (rect.left + rect.right) * 0.5;
        y += weight * (rect.top + rect.height() * EYE_LINE);
        total += weight;
    }
    if total > 1e-6 {
        Anchor {
            x: x / total,
            y: y / total,
            eyes: true,
        }
    } else {
        Anchor {
            x: subject.centroid.0,
            y: subject.centroid.1,
            eyes: false,
        }
    }
}

/// Distance of the anchor from where it belongs, in crop units per axis.
/// Eyes belong on the upper third line.
fn placement_penalty(crop: CropRect, bbox: CropRect, anchor: Anchor) -> f32 {
    let x = ((anchor.x - crop.left) / crop.width()).clamp(0.0, 1.0);
    let y = ((anchor.y - crop.top) / crop.height()).clamp(0.0, 1.0);
    let horizontal = axis_penalty(x, bbox.width() / crop.width());
    let vertical = if anchor.eyes {
        (y - 1.0 / 3.0).abs()
    } else {
        axis_penalty(y, bbox.height() / crop.height())
    };
    horizontal + vertical
}

/// A subject spanning two thirds of the axis reaches a third line only by
/// touching the edge, so between one and two thirds of extent the pull moves
/// from the nearest third line to the centre.
fn axis_penalty(position: f32, extent: f32) -> f32 {
    let thirds = (position - 1.0 / 3.0)
        .abs()
        .min((position - 2.0 / 3.0).abs());
    let centre = (position - 0.5).abs();
    let pull = ((2.0 / 3.0 - extent) * 3.0).clamp(0.0, 1.0);
    pull * thirds + (1.0 - pull) * centre
}

fn inset(rect: CropRect, x: f32, y: f32) -> CropRect {
    CropRect {
        left: (rect.left + x).min(rect.right),
        top: (rect.top + y).min(rect.bottom),
        right: (rect.right - x).max(rect.left),
        bottom: (rect.bottom - y).max(rect.top),
    }
}

fn rect_from_bbox(bbox: [f32; 4]) -> CropRect {
    CropRect {
        left: bbox[0].clamp(0.0, 1.0),
        top: bbox[1].clamp(0.0, 1.0),
        right: (bbox[0] + bbox[2]).clamp(0.0, 1.0),
        bottom: (bbox[1] + bbox[3]).clamp(0.0, 1.0),
    }
}

fn intersection_area(left: CropRect, right: CropRect) -> f32 {
    let width = (left.right.min(right.right) - left.left.max(right.left)).max(0.0);
    let height = (left.bottom.min(right.bottom) - left.top.max(right.top)).max(0.0);
    width * height
}

fn intersection_fraction(subject: CropRect, crop: CropRect) -> f32 {
    intersection_area(subject, crop) / (subject.width() * subject.height()).max(1e-6)
}

fn rounded_rect(rect: CropRect) -> CropRect {
    CropRect {
        left: round6(rect.left),
        top: round6(rect.top),
        right: round6(rect.right),
        bottom: round6(rect.bottom),
    }
}

fn round6(value: f32) -> f32 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

struct SubjectMap {
    width: usize,
    height: usize,
    integral: Vec<f64>,
    total_mass: f32,
    bbox: CropRect,
    centroid: (f32, f32),
}

impl SubjectMap {
    fn new(width: usize, height: usize, weights: &[f32]) -> Self {
        let stride = width + 1;
        let mut integral = vec![0.0f64; (width + 1) * (height + 1)];
        let mut total = 0.0f64;
        let mut weighted_x = 0.0f64;
        let mut weighted_y = 0.0f64;
        let mut min_x = width;
        let mut min_y = height;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        let mut found_bbox = false;

        for y in 0..height {
            let mut row = 0.0f64;
            for x in 0..width {
                let raw = weights[y * width + x].clamp(0.0, 1.0);
                let weight = ((raw - SUBJECT_FLOOR) / (1.0 - SUBJECT_FLOOR)).max(0.0) as f64;
                row += weight;
                integral[(y + 1) * stride + x + 1] = integral[y * stride + x + 1] + row;
                total += weight;
                weighted_x += weight * (x as f64 + 0.5);
                weighted_y += weight * (y as f64 + 0.5);
                if raw >= BBOX_THRESHOLD {
                    found_bbox = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y + 1);
                }
            }
        }

        let bbox = if found_bbox {
            CropRect {
                left: min_x as f32 / width as f32,
                top: min_y as f32 / height as f32,
                right: max_x as f32 / width as f32,
                bottom: max_y as f32 / height as f32,
            }
        } else {
            CropRect {
                left: 0.4,
                top: 0.4,
                right: 0.6,
                bottom: 0.6,
            }
        };
        let centroid = if total > 1e-6 {
            (
                (weighted_x / total / width as f64) as f32,
                (weighted_y / total / height as f64) as f32,
            )
        } else {
            (0.5, 0.5)
        };

        Self {
            width,
            height,
            integral,
            total_mass: total as f32,
            bbox,
            centroid,
        }
    }

    fn mass(&self, rect: CropRect) -> f32 {
        let x0 = (rect.left.clamp(0.0, 1.0) * self.width as f32).floor() as usize;
        let y0 = (rect.top.clamp(0.0, 1.0) * self.height as f32).floor() as usize;
        let x1 = (rect.right.clamp(0.0, 1.0) * self.width as f32).ceil() as usize;
        let y1 = (rect.bottom.clamp(0.0, 1.0) * self.height as f32).ceil() as usize;
        let stride = self.width + 1;
        let sum = self.integral[y1 * stride + x1] + self.integral[y0 * stride + x0]
            - self.integral[y0 * stride + x1]
            - self.integral[y1 * stride + x0];
        sum.max(0.0) as f32
    }
}

/// The crop of a film scan: the picture inside the film border, in the units a
/// develop keeps it in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FilmCrop {
    /// Of the photo as displayed uncropped, straightened by `angle`.
    #[serde(flatten)]
    pub rect: CropRect,
    /// The straighten that levels the picture (`TransformSettings::rotation`).
    pub angle: f32,
}

/// `frame`, sides turned by its angle about their own centre, found on a
/// `width` x `height` frame as the camera or the scanner wrote it, as the crop
/// of the photo displayed under `orientation` with the flips and the
/// perspective of `edit`. The rect stays inside the picture on every side.
/// `None` when nothing is left of it.
pub fn film_crop(
    frame: &FilmFrame,
    (width, height): (u32, u32),
    orientation: u16,
    edit: &TransformSettings,
) -> Option<FilmCrop> {
    let mirrored = matches!(orientation, 2 | 4 | 5 | 7) ^ edit.flip_horizontal ^ edit.flip_vertical;
    let angle = if mirrored { frame.angle } else { -frame.angle };
    let levelled = TransformSettings {
        rotation: angle,
        crop: CropSettings {
            constrain_to_image: false,
            ..CropSettings::default()
        },
        ..*edit
    };
    let (w, h) = (width as f32, height as f32);
    let center = (
        (frame.left + frame.right) * 0.5 * w,
        (frame.top + frame.bottom) * 0.5 * h,
    );
    let half = (
        (frame.right - frame.left) * 0.5 * w,
        (frame.bottom - frame.top) * 0.5 * h,
    );
    let (sin, cos) = frame.angle.to_radians().sin_cos();
    let (canvas_w, canvas_h) = display_dimensions(width, height, orientation);
    let (mut xs, mut ys) = ([0.0; 4], [0.0; 4]);
    for (corner, (x, y)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .into_iter()
        .enumerate()
    {
        let (dx, dy) = (x * half.0, y * half.1);
        // Rows grow downward: a positive turn is clockwise.
        let (x, y) = sensor_to_oriented(
            (center.0 + dx * cos - dy * sin) / w,
            (center.1 + dx * sin + dy * cos) / h,
            orientation,
        );
        (xs[corner], ys[corner]) =
            pre_geometry_to_display_normalized_unclamped(x, y, canvas_w, canvas_h, &levelled)?;
    }
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    let [left, right] = [xs[1], xs[2]].map(|x| x.clamp(0.0, 1.0));
    let [top, bottom] = [ys[1], ys[2]].map(|y| y.clamp(0.0, 1.0));
    let rect = CropRect {
        left,
        top,
        right,
        bottom,
    };
    (rect.width() > 0.0 && rect.height() > 0.0).then_some(FilmCrop { rect, angle })
}
