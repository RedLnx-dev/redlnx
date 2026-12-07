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

//! Face-part selection in the un-oriented, pre-crop model RGB coordinate grid.
//!
//! The parser's classes reach the base anti-aliased (an area resize of each
//! face's 512 class plane), and their edges are placed on the frame's like a
//! model plane. Hair also continues past the face
//! crop: a second parse of a crop around the head and shoulders says where
//! the hair is, the Subject's matting draws it with its own alpha.

use crate::mask_orientation::{to_sensor_frame, upright_rgb};
use image::{DynamicImage, ImageBuffer, Luma, Rgb};
use redlnx_common::{PeopleMaskOptions, PersonReference};
use redlnx_ml::{
    CullFaceDetection, CullFaceDetector, FACE_PARSER_SIZE, FaceClassMap, FaceParser, ForegroundMap,
};
use redlnx_render::operators::masks_semantic::{RasterRef, semantic_weight_map};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

const CROP_EXPANSION: f32 = 1.4;
// Conservative admission/uncertainty bounds, not corpus-calibrated quality scores.
const MIN_FACE_SIZE: f32 = 32.0;
const UNCERTAIN_FACE_SIZE: f32 = 64.0;
const WEAK_PARSER_CONFIDENCE: f32 = 0.6;
/// The parser's hair class.
const HAIR_CLASS: usize = 17;
/// The hair crop: the face box grown this much, its centre lowered by this
/// many face heights, so long hair down to the shoulders is in it.
const HAIR_CROP_EXPANSION: f32 = 3.0;
const HAIR_CROP_DROP: f32 = 0.5;
/// The hair's matting is taken this far around the hair parse, in base
/// pixels: the parser's coarse edge stops short of the strands.
const HAIR_FRINGE: usize = 6;
/// The hair's matting also reaches this far inside a face crop, in base
/// pixels, where the placed parse fades at the crop's edge.
const HAIR_CROP_SEAM: u32 = 12;

/// What a face-part selection is refined against, in the sensor frame of the
/// producer's RGB: the scene-linear frame its edges are placed on, and the
/// Subject's matting the hair continues into past the face crop.
#[derive(Clone, Copy, Default)]
pub struct FacePartEdges<'a> {
    pub frame: Option<&'a redlnx_render::LinearImage>,
    pub subject: Option<RasterRef<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FacePartUncertainty {
    InvalidBounds,
    WeakDetection,
    SmallFace,
    ClippedCrop,
    MissingLandmarks,
    ProfileOrOcclusion,
    WeakParsing,
    MissingPart,
}

#[derive(Debug, Clone, Serialize)]
pub struct FacePartCandidate {
    /// Left-to-right spatial index, assigned before confidence filtering.
    pub person_index: usize,
    pub bbox: [f32; 4],
    pub detection_confidence: f32,
    /// EXIF-upright, pre-crop model rectangle [x, y, width, height].
    pub crop: Option<[u32; 4]>,
    pub eligible: bool,
    pub parsed: bool,
    pub selected_pixels: usize,
    pub parsing_confidence: Option<f32>,
    pub uncertainty: Vec<FacePartUncertainty>,
}

pub struct ProducedFaceParts {
    /// One immutable selection to upload and bind to a freshly minted exact mask ID.
    pub map: ForegroundMap,
    pub candidates: Vec<FacePartCandidate>,
    pub inference_ms: u64,
}

/// The parser's class maps of one source frame by face crop: ticking another
/// part of a face redraws from its map instead of parsing the face again.
#[derive(Default)]
pub struct FaceParseCache {
    source: String,
    maps: HashMap<[u32; 4], Arc<FaceClassMap>>,
}

impl FaceParseCache {
    /// Forget the maps of any frame but `source`.
    pub fn bind(&mut self, source: &str) {
        if self.source != source {
            self.maps.clear();
            self.source = source.to_owned();
        }
    }
}

/// Discover faces without loading or running the parser. The existing detector
/// already applies its own 0.55 floor and twelve-face NMS limit.
pub fn detect_face_candidates(
    detector: &CullFaceDetector,
    rgb: &[u8],
    width: u32,
    height: u32,
    exif_orientation: u16,
    confidence_threshold: f32,
) -> Result<Vec<FacePartCandidate>, String> {
    validate_rgb(rgb, width, height)?;
    let upright = upright_rgb(rgb, width, height, exif_orientation);
    detect_upright_candidates(
        detector,
        &upright.bytes,
        upright.width,
        upright.height,
        confidence_threshold,
    )
}

fn detect_upright_candidates(
    detector: &CullFaceDetector,
    rgb: &[u8],
    width: u32,
    height: u32,
    confidence_threshold: f32,
) -> Result<Vec<FacePartCandidate>, String> {
    validate_rgb(rgb, width, height)?;
    validate_threshold(confidence_threshold)?;
    let source = ImageBuffer::<Rgb<u8>, &[u8]>::from_raw(width, height, rgb)
        .ok_or_else(|| "invalid face detection RGB layout".to_string())?;
    let (input_width, input_height) = detector.input_dimensions();
    let scale =
        (input_width as f64 / f64::from(width)).min(input_height as f64 / f64::from(height));
    let detection_width = ((f64::from(width) * scale).round() as u32).max(1);
    let detection_height = ((f64::from(height) * scale).round() as u32).max(1);

    // Match YuNet's letterbox resize while avoiding a full-image DynamicImage clone.
    let resized = image::imageops::resize(
        &source,
        detection_width,
        detection_height,
        image::imageops::FilterType::Triangle,
    );

    let mut detections = detector
        .detect(&DynamicImage::ImageRgb8(resized))
        .map_err(|error| format!("face detection failed: {error}"))?;
    detections.sort_by(|a, b| {
        a.bbox[0]
            .total_cmp(&b.bbox[0])
            .then_with(|| a.bbox[1].total_cmp(&b.bbox[1]))
            .then_with(|| a.bbox[2].total_cmp(&b.bbox[2]))
            .then_with(|| a.bbox[3].total_cmp(&b.bbox[3]))
    });
    Ok(detections
        .iter()
        .enumerate()
        .map(|(index, face)| candidate(index, face, width, height, confidence_threshold))
        .collect())
}

/// Run only the selected faces. The caller holds the Governor inference permit;
/// memory waits in the RAM ONNX part and the parser declares its own work buffers.
#[allow(clippy::too_many_arguments)]
pub fn produce_face_parts(
    detector: &CullFaceDetector,
    parser: &FaceParser,
    rgb: &[u8],
    width: u32,
    height: u32,
    exif_orientation: u16,
    options: &PeopleMaskOptions,
    is_cancelled: impl Fn() -> bool,
) -> Result<ProducedFaceParts, String> {
    produce_face_parts_cached(
        detector,
        parser,
        rgb,
        width,
        height,
        exif_orientation,
        options,
        is_cancelled,
        &mut FaceParseCache::default(),
        FacePartEdges::default(),
    )
}

/// [`produce_face_parts`], parsing only the faces `cache` has no map of; the
/// caller binds `cache` to the frame `rgb` is.
#[allow(clippy::too_many_arguments)]
pub fn produce_face_parts_cached(
    detector: &CullFaceDetector,
    parser: &FaceParser,
    rgb: &[u8],
    width: u32,
    height: u32,
    exif_orientation: u16,
    options: &PeopleMaskOptions,
    is_cancelled: impl Fn() -> bool,
    cache: &mut FaceParseCache,
    edges: FacePartEdges<'_>,
) -> Result<ProducedFaceParts, String> {
    let classes = selected_classes(options)?;
    if !options.all_people && options.person_index.is_none() && options.reference.is_none() {
        return Err("face selection requires a person index, a reference or all_people".into());
    }
    if is_cancelled() {
        return Err("face selection cancelled".into());
    }
    let started = std::time::Instant::now();
    validate_rgb(rgb, width, height)?;
    let upright = upright_rgb(rgb, width, height, exif_orientation);
    let (model_width, model_height) = (upright.width, upright.height);
    let mut candidates = detect_upright_candidates(
        detector,
        &upright.bytes,
        model_width,
        model_height,
        options.confidence_threshold,
    )?;
    if is_cancelled() {
        return Err("face selection cancelled".into());
    }
    if candidates.is_empty() {
        return Err("no face detected; no anatomical selection was produced".into());
    }
    if let Some(index) = options.person_index
        && !options.all_people
        && index >= candidates.len()
    {
        return Err(format!(
            "person index {index} is unavailable; {} faces detected",
            candidates.len()
        ));
    }
    let person = match (options.person_index, &options.reference) {
        (Some(index), _) => Some(index),
        (None, Some(reference)) if !options.all_people => Some(
            reference_person(&candidates, reference)
                .ok_or("no detected face matches the person Lightroom selected")?,
        ),
        _ => None,
    };
    let selected =
        |face: &FacePartCandidate| options.all_people || person == Some(face.person_index);
    if !candidates
        .iter()
        .any(|face| selected(face) && face.eligible && face.crop.is_some())
    {
        return Err(
            "selected face is too small, out of bounds, or below the detection confidence threshold"
                .to_string(),
        );
    }
    let pixels = validate_rgb(rgb, width, height)?;
    let mut weights = vec![0.0; pixels];
    let hair = options.hair && edges.subject.is_some();
    let mut wide_hair = vec![0.0; if hair { pixels } else { 0 }];
    let mut hair_crops = Vec::new();
    for face in candidates
        .iter_mut()
        .filter(|face| selected(face) && face.eligible)
    {
        if is_cancelled() {
            return Err("face selection cancelled".into());
        }
        let crop = face
            .crop
            .ok_or_else(|| "eligible face has no crop".to_string())?;
        let parsed = match cache.maps.get(&crop) {
            Some(parsed) => parsed.clone(),
            None => {
                let crop_rgb = copy_crop(&upright.bytes, model_width, crop);
                let parsed =
                    Arc::new(parser.parse(&crop_rgb, crop[2], crop[3]).map_err(|error| {
                        format!("person {} parsing failed: {error}", face.person_index)
                    })?);
                cache.maps.insert(crop, parsed.clone());
                parsed
            }
        };
        let mut confidence_sum = 0.0;
        for (&label, &confidence) in parsed.labels.iter().zip(&parsed.confidence) {
            if classes[usize::from(label)] {
                face.selected_pixels += 1;
                confidence_sum += confidence;
            }
        }
        face.parsed = true;
        if face.selected_pixels == 0 {
            face.uncertainty.push(FacePartUncertainty::MissingPart);
            continue;
        }
        let confidence = confidence_sum / face.selected_pixels as f32;
        face.parsing_confidence = Some(confidence);
        if confidence < WEAK_PARSER_CONFIDENCE {
            face.uncertainty.push(FacePartUncertainty::WeakParsing);
        }
        reproject(&mut weights, model_width, crop, &parsed, &classes);
        if hair {
            let wide = hair_crop(face.bbox, model_width, model_height);
            let parsed = match cache.maps.get(&wide) {
                Some(parsed) => parsed.clone(),
                None => {
                    let crop_rgb = copy_crop(&upright.bytes, model_width, wide);
                    let parsed =
                        Arc::new(parser.parse(&crop_rgb, wide[2], wide[3]).map_err(|error| {
                            format!("person {} hair parsing failed: {error}", face.person_index)
                        })?);
                    cache.maps.insert(wide, parsed.clone());
                    parsed
                }
            };
            let mut only_hair = [false; 19];
            only_hair[HAIR_CLASS] = true;
            reproject(&mut wide_hair, model_width, wide, &parsed, &only_hair);
            hair_crops.push(crop);
        }
    }
    if is_cancelled() {
        return Err("face selection cancelled".into());
    }
    if !weights.iter().any(|weight| *weight > 0.0) {
        return Err("selected anatomical parts are not visible; no selection was produced".into());
    }
    let past_crop = match edges.subject.filter(|_| hair) {
        Some(subject) => {
            let mut matting = semantic_weight_map(width, height, subject, 100.0, false);
            let (mut w, mut h) = (width, height);
            redlnx_render::operators::orientation::apply_to_grid(
                &mut matting,
                &mut w,
                &mut h,
                exif_orientation,
            );
            let mut grown = hair_past_crops(
                (model_width as usize, model_height as usize),
                &wide_hair,
                &matting,
                &hair_crops,
            );
            let (mut w, mut h) = (model_width, model_height);
            to_sensor_frame(&mut grown, &mut w, &mut h, exif_orientation);
            Some(grown)
        }
        None => None,
    };
    let (mut raster_width, mut raster_height) = (model_width, model_height);
    to_sensor_frame(
        &mut weights,
        &mut raster_width,
        &mut raster_height,
        exif_orientation,
    );
    debug_assert_eq!((raster_width, raster_height), (width, height));
    if let Some(frame) = edges.frame {
        weights = place_on_frame(frame, width, height, weights)?;
    }
    if let Some(grown) = past_crop {
        for (weight, hair) in weights.iter_mut().zip(grown) {
            *weight = weight.max(hair);
        }
    }
    Ok(ProducedFaceParts {
        map: ForegroundMap {
            width,
            height,
            weights,
        },
        candidates,
        inference_ms: started.elapsed().as_millis() as u64,
    })
}

fn validate_rgb(rgb: &[u8], width: u32, height: u32) -> Result<usize, String> {
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "face selection dimensions overflow".to_string())?;
    let bytes = pixels
        .checked_mul(3)
        .ok_or_else(|| "face selection RGB size overflow".to_string())?;
    if width == 0 || height == 0 || rgb.len() != bytes {
        return Err(format!(
            "face selection requires {bytes} RGB bytes for {width}x{height}; got {}",
            rgb.len()
        ));
    }
    Ok(pixels)
}

fn validate_threshold(threshold: f32) -> Result<(), String> {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return Err("face detection confidence threshold must be finite and in 0..1".into());
    }
    Ok(())
}

/// The parser's classes per part. One class holds the whole eye, so the iris
/// and the sclera are drawn only together; body skin, facial hair, clothing
/// and the whole person have no class inside the face crop and draw nothing.
fn selected_classes(options: &PeopleMaskOptions) -> Result<[bool; 19], String> {
    let mut classes = [false; 19];
    for (enabled, labels) in [
        (options.face, &[1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13][..]),
        (options.skin, &[1][..]),
        (options.eyebrows, &[2, 3][..]),
        (
            options.eyes || (options.iris && options.sclera),
            &[4, 5][..],
        ),
        (options.nose, &[10][..]),
        (options.mouth, &[11, 12, 13][..]),
        (options.lips, &[12, 13][..]),
        (options.teeth, &[11][..]),
        (options.hair, &[17][..]),
    ] {
        if enabled {
            for &class in labels {
                classes[class] = true;
            }
        }
    }
    if !classes.iter().any(|selected| *selected) {
        let undrawable = options.iris
            || options.sclera
            || options.body_skin
            || options.facial_hair
            || options.clothing
            || options.body;
        return Err(if undrawable {
            "the selected person parts cannot be drawn by the face parser"
        } else {
            "select at least one supported face part"
        }
        .into());
    }
    Ok(classes)
}

/// The detected face of the referenced person: inside the person's box
/// (nearest the reference point when several are), or nearest the point when
/// there is no box. A box with no face inside matches nobody rather than
/// another person.
fn reference_person(
    candidates: &[FacePartCandidate],
    reference: &PersonReference,
) -> Option<usize> {
    let centre = |face: &FacePartCandidate| {
        [
            face.bbox[0] + face.bbox[2] / 2.0,
            face.bbox[1] + face.bbox[3] / 2.0,
        ]
    };
    let mut pool: Vec<&FacePartCandidate> =
        candidates.iter().filter(|face| face.eligible).collect();
    if let Some([left, top, right, bottom]) = reference.bounds {
        pool.retain(|face| {
            let [x, y] = centre(face);
            (left..=right).contains(&x) && (top..=bottom).contains(&y)
        });
    }
    let anchor = reference.point.or(reference
        .bounds
        .map(|[left, top, right, _]| [(left + right) / 2.0, top]))?;
    let distance = |face: &FacePartCandidate| {
        let [x, y] = centre(face);
        (x - anchor[0]).hypot(y - anchor[1])
    };
    pool.into_iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .map(|face| face.person_index)
}

fn candidate(
    index: usize,
    face: &CullFaceDetection,
    width: u32,
    height: u32,
    threshold: f32,
) -> FacePartCandidate {
    let [x, y, w, h] = face.bbox;
    let valid_bounds = face.bbox.iter().all(|v| v.is_finite())
        && x >= 0.0
        && y >= 0.0
        && w > 0.0
        && h > 0.0
        && x + w <= 1.001
        && y + h <= 1.001;
    let mut uncertainty = Vec::new();
    if !valid_bounds {
        uncertainty.push(FacePartUncertainty::InvalidBounds);
    }
    let confident = face.score.is_finite() && face.score >= threshold;
    if !confident {
        uncertainty.push(FacePartUncertainty::WeakDetection);
    }
    let size = (w * width as f32).min(h * height as f32);
    if size < UNCERTAIN_FACE_SIZE {
        uncertainty.push(FacePartUncertainty::SmallFace);
    }
    let crop = valid_bounds.then(|| {
        let cx = (x + w / 2.0) * width as f32;
        let cy = (y + h / 2.0) * height as f32;
        let half_w = w * width as f32 * CROP_EXPANSION / 2.0;
        let half_h = h * height as f32 * CROP_EXPANSION / 2.0;
        if cx - half_w < 0.0
            || cy - half_h < 0.0
            || cx + half_w > width as f32
            || cy + half_h > height as f32
        {
            uncertainty.push(FacePartUncertainty::ClippedCrop);
        }
        let x0 = (cx - half_w).floor().max(0.0) as u32;
        let y0 = (cy - half_h).floor().max(0.0) as u32;
        let x1 = ((cx + half_w).ceil() as u32).min(width);
        let y1 = ((cy + half_h).ceil() as u32).min(height);
        [x0, y0, x1 - x0, y1 - y0]
    });
    match face.landmarks {
        Some(points) if points.iter().flatten().all(|v| v.is_finite()) => {
            let eye_dx = (points[1][0] - points[0][0]).abs();
            let eye_min = points[0][0].min(points[1][0]);
            let eye_max = points[0][0].max(points[1][0]);
            if eye_dx < w * 0.25 || points[2][0] < eye_min || points[2][0] > eye_max {
                uncertainty.push(FacePartUncertainty::ProfileOrOcclusion);
            }
        }
        _ => uncertainty.push(FacePartUncertainty::MissingLandmarks),
    }
    FacePartCandidate {
        person_index: index,
        bbox: face.bbox,
        detection_confidence: face.score,
        crop,
        eligible: valid_bounds && confident && size >= MIN_FACE_SIZE,
        parsed: false,
        selected_pixels: 0,
        parsing_confidence: None,
        uncertainty,
    }
}

fn copy_crop(rgb: &[u8], width: u32, [x, y, w, h]: [u32; 4]) -> Vec<u8> {
    let mut crop = Vec::with_capacity(w as usize * h as usize * 3);
    for row in y..y + h {
        let start = (row as usize * width as usize + x as usize) * 3;
        crop.extend_from_slice(&rgb[start..start + w as usize * 3]);
    }
    crop
}

/// The selected classes of a face's 512 map, area-resized onto its crop: the
/// class edge lands anti-aliased on the base instead of in nearest steps.
fn reproject(
    weights: &mut [f32],
    width: u32,
    [x, y, w, h]: [u32; 4],
    parsed: &FaceClassMap,
    classes: &[bool; 19],
) {
    let side = FACE_PARSER_SIZE as u32;
    let plane = parsed
        .labels
        .iter()
        .map(|label| {
            if classes[usize::from(*label)] {
                1.0
            } else {
                0.0
            }
        })
        .collect::<Vec<f32>>();
    let plane = ImageBuffer::<Luma<f32>, Vec<f32>>::from_raw(side, side, plane)
        .expect("the parser map is square");
    let resized = image::imageops::resize(&plane, w, h, image::imageops::FilterType::Triangle);
    for row in 0..h {
        for col in 0..w {
            let value = resized.get_pixel(col, row).0[0].clamp(0.0, 1.0);
            // Max union leaves already selected pixels from overlapping faces intact.
            let weight = &mut weights[(y + row) as usize * width as usize + (x + col) as usize];
            *weight = weight.max(value);
        }
    }
}

/// The parser plane's edges placed on `frame` like a model plane's, at
/// the plane's size.
fn place_on_frame(
    frame: &redlnx_render::LinearImage,
    width: u32,
    height: u32,
    weights: Vec<f32>,
) -> Result<Vec<f32>, String> {
    let guide = crate::mask_edge_refine::EdgeGuide::new(frame)
        .ok_or("the face-parts guide frame is empty")?;
    let placed = guide
        .refine(&[RasterRef {
            width,
            height,
            weights: &weights,
        }])
        .pop()
        .ok_or("the face-parts placement returned no plane")?;
    let (gw, gh) = guide.size();
    if (gw, gh) == (width, height) {
        return Ok(placed);
    }
    Ok(semantic_weight_map(
        width,
        height,
        RasterRef {
            width: gw,
            height: gh,
            weights: &placed,
        },
        100.0,
        false,
    ))
}

/// Hair past the face crops (upright, `dims`): the Subject's `matting`
/// wherever the wide hair parse (`wide_hair`), grown by a fringe, says hair,
/// outside the crops but for a seam along their edges.
fn hair_past_crops(
    (width, height): (usize, usize),
    wide_hair: &[f32],
    matting: &[f32],
    crops: &[[u32; 4]],
) -> Vec<f32> {
    let in_crop = |x: usize, y: usize| {
        let m = HAIR_CROP_SEAM;
        crops.iter().any(|[cx, cy, cw, ch]| {
            let (x, y) = (x as u32, y as u32);
            x >= cx + m && y >= cy + m && x + m < cx + cw && y + m < cy + ch
        })
    };
    let hair: Vec<bool> = wide_hair.iter().map(|value| *value >= 0.5).collect();
    // The fringe as a separable dilation: rows, then columns.
    let r = HAIR_FRINGE;
    let mut rows = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            let (x0, x1) = (x.saturating_sub(r), (x + r).min(width - 1));
            rows[y * width + x] = (x0..=x1).any(|sx| hair[y * width + sx]);
        }
    }
    (0..width * height)
        .map(|n| {
            let (x, y) = (n % width, n / width);
            let (y0, y1) = (y.saturating_sub(r), (y + r).min(height - 1));
            let near = (y0..=y1).any(|sy| rows[sy * width + x]);
            if near && !in_crop(x, y) {
                matting[n]
            } else {
                0.0
            }
        })
        .collect()
}

/// The head-and-shoulders crop the hair is parsed again on, upright pixels.
fn hair_crop([x, y, w, h]: [f32; 4], width: u32, height: u32) -> [u32; 4] {
    let (fw, fh) = (w * width as f32, h * height as f32);
    let cx = (x + w / 2.0) * width as f32;
    let cy = (y + h / 2.0) * height as f32 + HAIR_CROP_DROP * fh;
    let half = fw.max(fh) * HAIR_CROP_EXPANSION / 2.0;
    let x0 = (cx - half).floor().max(0.0) as u32;
    let y0 = (cy - half).floor().max(0.0) as u32;
    let x1 = ((cx + half).ceil() as u32).min(width);
    let y1 = ((cy + half).ceil() as u32).min(height);
    [x0, y0, x1 - x0, y1 - y0]
}
