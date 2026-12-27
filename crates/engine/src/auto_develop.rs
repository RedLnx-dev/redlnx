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

//! The Develop's Auto: a develop read off the photo alone, with no style.
//!
//! The white is the Develop's automatic point. Exposure, Highlights and
//! Shadows are decided together on a few renders of the real develop path at
//! `MEASURE_MAX_DIM`, with the user's profile, look and framing: the photo as
//! it is stays a candidate, and a lever moves only as far as what it gains on
//! the render pays for its travel. Whites and Blacks stay where the photo has
//! them.

use image::DynamicImage;
use redlnx_common::{DevelopRecord, DevelopSettings, ExifMetadata, MoodFacts, Writer};
use redlnx_render::color::{luma_linear, srgb_decode};
use redlnx_render::operators::basic::{film_negative, white_balance};
use redlnx_render::operators::orientation::display_dimensions;
use redlnx_render::preview::BaseTonescale;
use redlnx_render::{LinearImage, PreviewBase, render_from_base};

use crate::lr_seam::SeamVersion;

/// Version of the decision: raised with every change to what the Auto
/// decides, so its record is read only against the decision that wrote it.
pub const VERSION: u32 = 3;
/// The levers the Auto decides: the tone's, the onboarding look's when
/// active, and the white's when asked.
pub(crate) const TONE_LEVERS: [&str; 3] = ["exposure", "highlights", "shadows"];
const LOOK_LEVERS: [&str; 6] = [
    "contrast", "blacks", "whites", "vibrance", "clarity", "texture",
];
const WHITE_LEVERS: [&str; 2] = ["temperature", "tint"];
/// Long edge the decision renders at.
const MEASURE_MAX_DIM: u32 = 384;
/// Long edge the faces are looked for at, the face detector's input size.
const FACE_MAX_DIM: u32 = 640;
/// Bands, as encoded sRGB edges, a subject is brought into from outside:
/// skin from middle grey to one stop above it (where portrait metering places
/// skin), the frame's median around middle grey.
const FACE_BAND: (f32, f32) = (0.46, 0.63);
const MID_BAND: (f32, f32) = (0.40, 0.58);
/// Skin is read on the smooth maximum (power `SMOOTH`) of its luminance and
/// this share of its brightest channel: under white light the luminance wins,
/// under a saturated stage light the lit channel carries the face.
const SKIN_CHANNEL_SHARE: f32 = 0.5;
const SMOOTH: f32 = 8.0;
/// Middle grey in linear light: the measures' EV are stops from it.
const MIDDLE_GREY: f32 = 0.18;
/// The sensor's clip on the base: the headroom is read against it, and a
/// pixel there is clipped.
const CLIP: f32 = 1.0;
/// Encoded level a channel reads as white at: skin past it is blown
/// (forehead, cheekbones), and a pixel past it on the photo as it is clips on
/// any step, so it is not counted as clipped anew.
const SKIN_CEILING: u8 = 250;
/// Scene light: EV100 less the stops the base median sits below the sensor's
/// clip. At or above `LV_NORMAL` a scene is lit as an interior or brighter;
/// `LV_SPAN` stops below it a scene is dark by nature (a stage, a night
/// street). Measured on reference renders (alter-ego training map,
/// single-photo Auto).
const LV_NORMAL: f32 = 2.5;
const LV_SPAN: f32 = 3.0;
/// EV the frame's band sits lower in a scene dark by nature.
const KEY_DEPTH: f32 = 1.5;
/// Weight of the frame's median against a face's: a frame is not a subject,
/// except in the dark, where the stage is what the eye reads.
const FRAME_WEIGHT: f32 = 0.05;
/// Subject error grows as its square up to about this many EV and as its
/// logarithm past it: a subject that far off is as likely the scene's intent
/// (a silhouette, a spotlit face) as an error, and pulls ever less.
const ROBUST_EV: f32 = 1.0;
/// Cost of exposure travel, in the subject's EV², per (2^|EV| - 1)²: each
/// stop doubles the light it moves.
const EXPOSURE_COST: f32 = 0.15;
/// ISO doublings over 100 that double the cost of brightening (noise).
const NOISE_STOPS: f32 = 8.0;
/// Cost of a full travel of Highlights or Shadows, in the subject's EV².
const LEVER_COST: f32 = 0.05;
/// Travel Highlights and Shadows are probed at.
const PROBE: f32 = 50.0;
/// Cost of clipping the whole frame, or the whole skin, in the subject's EV².
const CLIP_WEIGHT: f32 = 50.0;
/// Cost of losing the whole tonal spread (p25-p75 plus p10-p90).
const FLAT_WEIGHT: f32 = 0.5;
/// Stops between neighbours in the linear scene that read as texture.
const TEXTURE_STOPS: f32 = 0.1;
/// Encoded luma above `1 - ZONE` is the shoulder Highlights works on, below
/// `ZONE` the toe of Shadows.
const ZONE: f32 = 0.25;
/// Coloured light: one channel this many times the weakest (two stops; skin
/// and walls under daylight or tungsten stay well under it).
const COLOURED_LIGHT: f32 = 4.0;
/// A source or a reflection (sun, lamp, specular): two stops above the median
/// of its block on the base. Blocks are this fraction of the long edge, so a
/// blob under half a block cannot move the median it is compared with.
const SOURCE_RATIO: f32 = 4.0;
const BLOCKS_PER_EDGE: usize = 12;
/// Intended black: a block whose brightest channel stays below this encoded
/// level (about L* 9) on nine pixels in ten.
const NEAR_BLACK: u8 = 26;

/// Per-step travel-cost multiplier for Highlights/Shadows taste bias (`-2..=+2`):
/// positive bias lowers travel cost so the optimizer recovers/lifts further when
/// textured content exists; negative bias raises travel cost to keep contrast.
const TASTE_COST_BASE: f32 = 0.72;

/// Cold-start look preference from first-launch onboarding, layered into Auto
/// when no trained style owns the photo. `Default` is neutral (identical to
/// unguided Auto).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutoTaste {
    /// Global look deltas from `fresh`, written only on levers the user has
    /// not moved by hand.
    pub contrast: i32,
    pub blacks: i32,
    pub whites: i32,
    pub vibrance: i32,
    pub clarity: i32,
    pub texture: i32,
    /// White-balance warmth bias in mireds (positive = warmer, negative =
    /// cooler), applied when Auto handles white and attenuated under coloured
    /// stage light.
    pub white_mired: f32,
    /// Subject brightness band shift in EV (positive = open/brighter,
    /// negative = deep/moody).
    pub band_ev: f32,
    /// Highlight recovery preference in `-2..=+2` (`+` recovers more, `-` keeps crisp).
    pub highlight_bias: i8,
    /// Shadow lift preference in `-2..=+2` (`+` opens more, `-` keeps dense).
    pub shadow_bias: i8,
}

/// How the Develop's Auto treats the white point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoWhite {
    /// Leave the photo's temperature and tint untouched.
    #[default]
    Keep,
    /// Keep the photo's balanced white point (already solved by the wand) and
    /// apply the onboarding warmth bias on top.
    BiasOnly,
    /// Compute the Develop's automatic white point and apply the warmth bias.
    Compute,
}

/// Options for [`auto_develop_with_options`] and [`auto_develop_under_mood`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutoOptions {
    pub white: AutoWhite,
    pub taste: AutoTaste,
}

/// The Develop's Auto, the faces it metered on and what it read.
pub struct AutoDevelop {
    pub adjustments: DevelopSettings,
    pub faces: usize,
    pub reading: Reading,
}

/// What the Auto read off the photo.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Reading {
    /// Scene light (`LV_NORMAL`), `None` without an exposure triplet.
    pub light: Option<f32>,
    /// Stops between the base's brightest content and the sensor's clip.
    pub headroom: f32,
    /// How dark the scene is by nature, from 0 (lit) to 1.
    pub dark: f32,
    /// Share of the camera's white point kept under coloured light.
    pub colour_kept: f32,
    /// The candidate kept.
    pub chosen: &'static str,
    /// Every candidate rendered, by name: exposure, Highlights, Shadows and
    /// score.
    pub candidates: Vec<(&'static str, [f32; 3], f32)>,
}

/// The Develop's Auto on a photo's pre-develop `base`: exposure, Highlights
/// and Shadows decided again from `fresh` (the photo with no edit) on
/// `edit`'s profile, look and framing, with `edit`'s own levers as a
/// candidate; the white decided again with `white`, else as `edit` has it.
/// The rest of `edit` stays as it was. Local work stays out of the measure.
/// The develop's record takes the white when it is decided again, and each
/// tone lever the decision moves off the value `edit` has.
pub fn auto_develop(
    base: &PreviewBase,
    edit: &DevelopSettings,
    fresh: &DevelopSettings,
    exif: &ExifMetadata,
    seam: SeamVersion,
    white: bool,
) -> Result<AutoDevelop, String> {
    let options = AutoOptions {
        white: if white {
            AutoWhite::Compute
        } else {
            AutoWhite::Keep
        },
        taste: AutoTaste::default(),
    };
    auto_develop_with_options(base, edit, fresh, exif, seam, options)
}

/// Whether Auto may set look lever `key` from `fresh + taste`: true when the
/// lever still sits at `fresh` or at the value an earlier Auto wrote. Hand
/// edits and style/preset writes are preserved untouched.
fn auto_owned(edit: &DevelopSettings, fresh: &DevelopSettings, key: &str) -> bool {
    let Some(spec) = crate::mood::levers::lever(key) else {
        return false;
    };
    let stands = (spec.getter)(edit);
    if crate::develop_record::same(key, stands, (spec.getter)(fresh)) {
        return true;
    }
    edit.record.as_ref().is_some_and(|record| {
        record.writes.iter().any(|write| {
            matches!(write.by, Writer::Auto { .. })
                && write
                    .levers
                    .get(key)
                    .is_some_and(|written| crate::develop_record::same(key, *written, stands))
        })
    })
}

/// Apply onboarding look deltas onto `start` for levers owned by Auto, before
/// the tonescale probes run so clipping and subject exposure adapt to the look.
fn apply_taste_look(
    start: &mut DevelopSettings,
    edit: &DevelopSettings,
    fresh: &DevelopSettings,
    taste: AutoTaste,
) {
    let set = |dest: &mut i32, base_val: i32, delta: i32, key: &str| {
        if auto_owned(edit, fresh, key) {
            *dest = (base_val + delta).clamp(-100, 100);
        }
    };
    set(
        &mut start.contrast,
        fresh.contrast,
        taste.contrast,
        "contrast",
    );
    set(&mut start.blacks, fresh.blacks, taste.blacks, "blacks");
    set(&mut start.whites, fresh.whites, taste.whites, "whites");
    set(
        &mut start.vibrance,
        fresh.vibrance,
        taste.vibrance,
        "vibrance",
    );
    set(&mut start.clarity, fresh.clarity, taste.clarity, "clarity");
    set(&mut start.texture, fresh.texture, taste.texture, "texture");
}

/// [`auto_develop`] with explicit white handling and optional onboarding
/// [`AutoTaste`]. Neutral taste reproduces [`auto_develop`] identically.
pub fn auto_develop_with_options(
    base: &PreviewBase,
    edit: &DevelopSettings,
    fresh: &DevelopSettings,
    exif: &ExifMetadata,
    seam: SeamVersion,
    options: AutoOptions,
) -> Result<AutoDevelop, String> {
    let taste = options.taste;
    let mut start = DevelopSettings {
        exposure: fresh.exposure,
        highlights: fresh.highlights,
        shadows: fresh.shadows,
        spots: fresh.spots.clone(),
        masks: fresh.masks.clone(),
        subject_masks: fresh.subject_masks.clone(),
        sky_mask: fresh.sky_mask.clone(),
        background_mask: fresh.background_mask.clone(),
        ..edit.clone()
    };
    apply_taste_look(&mut start, edit, fresh, taste);
    let small = base.downscaled_to(MEASURE_MAX_DIM);
    let linear = crate::manual_white_balance::metered_input(&small, edit)?;
    let colour_kept = coloured_share(&linear.pixels);
    let mut balanced = match options.white {
        AutoWhite::Compute => {
            let as_shot = DevelopSettings {
                temperature: fresh.temperature,
                tint: fresh.tint,
                ..start
            };
            auto_white(base, &as_shot, seam, colour_kept)
        }
        AutoWhite::BiasOnly | AutoWhite::Keep => start,
    };
    if options.white != AutoWhite::Keep && taste.white_mired != 0.0 {
        let effective_mired = taste.white_mired * (1.0 - colour_kept);
        let base_temp = if balanced.temperature > 0 {
            balanced.temperature as f32
        } else {
            base.as_shot_cct
        };
        if effective_mired.abs() >= 0.5 && base_temp > 0.0 {
            let mired = (1e6 / base_temp - effective_mired).clamp(1e6 / 50_000.0, 1e6 / 2_000.0);
            balanced.temperature = (1e6 / mired).round() as i32;
        }
    }
    let (light, headroom, mut dark) = key(&linear.pixels, exif);
    if !film_negative::is_identity(&edit.film_negative) {
        // The exposure of a film scan, when the file has one, is the scan's
        // and says nothing of the scene.
        dark = 0.0;
    }
    let faces = faces(base, &balanced)?;
    let noise = exif.iso.map_or(0.0, |iso| {
        (iso.max(100) as f32 / 100.0).log2() / NOISE_STOPS
    });
    let kept = [
        edit.exposure - fresh.exposure,
        (edit.highlights - fresh.highlights) as f32,
        (edit.shadows - fresh.shadows) as f32,
    ];
    let (adjustments, chosen, candidates) =
        tone(&small, &balanced, &faces, dark, noise, kept, taste)?;
    let mut adjustments = with_levers(edit, &adjustments);
    let moved: Vec<&str> = TONE_LEVERS
        .into_iter()
        .chain(LOOK_LEVERS)
        .filter(|key| crate::develop_record::moved(key, edit, &adjustments))
        .collect();
    let stamp_white = options.white == AutoWhite::Compute
        || (options.white == AutoWhite::BiasOnly
            && crate::develop_record::moved("temperature", edit, &adjustments));
    if !moved.is_empty() || stamp_white {
        crate::develop_record::stamp(&mut adjustments, writer(seam), |key| {
            moved.contains(&key) || (stamp_white && WHITE_LEVERS.contains(&key))
        });
    }
    Ok(AutoDevelop {
        adjustments,
        faces: faces.len(),
        reading: Reading {
            light,
            headroom,
            dark,
            colour_kept,
            chosen,
            candidates,
        },
    })
}

/// [`auto_develop_with_options`] on a photo that may carry a Mood: decided on
/// the develop under the Mood, which then goes back on top for the photo's
/// `facts`, so the Mood's record matches what its levers carry and its next
/// move takes away exactly that. The Auto's levers are recorded as decided,
/// under the Mood.
pub fn auto_develop_under_mood(
    base: &PreviewBase,
    edit: &DevelopSettings,
    fresh: &DevelopSettings,
    exif: &ExifMetadata,
    seam: SeamVersion,
    facts: Option<&MoodFacts>,
    options: AutoOptions,
) -> Result<AutoDevelop, String> {
    let under = crate::mood::without_mood(edit);
    let mut auto = auto_develop_with_options(base, &under, fresh, exif, seam, options)?;
    let mut adjustments = edit.clone();
    crate::mood::rebase(&mut adjustments, auto.adjustments, facts);
    auto.adjustments = adjustments;
    Ok(auto)
}

/// The photo's light on its pre-develop `base` at the automatic white point
/// `white` (native Kelvin and tint), read in linear light before any tone
/// operator, in EV from `MIDDLE_GREY`: the subject (the median of the faces'
/// skin as the Auto meters it, else of the pixels that vote on the frame), the
/// diffuse highlights (the p95 of the blocks' median brightest channel, light
/// sources and clipped pixels left out) and the shadows (the p10 of the
/// voters' luminance); then the headroom and the scene light [`key`] reads,
/// and 1 when a face was found, else 0. What a style's light is learned from.
/// An error without an exposure triplet, which leaves the scene light unread,
/// or with no pixel left to read the frame or the highlights on.
pub fn measure(
    base: &PreviewBase,
    white: (u32, f32),
    exif: &ExifMetadata,
) -> Result<[f32; 6], String> {
    let start = DevelopSettings {
        temperature: white.0 as i32,
        tint: white.1.round() as i32,
        ..DevelopSettings::user_defaults()
    };
    let small = base.downscaled_to(MEASURE_MAX_DIM);
    let linear = small.image.read_host().map_err(|e| e.to_string())?;
    let (light, headroom, _) = key(&linear.pixels, exif);
    let light = light.ok_or("Auto: no scene light without an exposure triplet")?;
    let faces = faces(base, &start)?;
    // The faces are found upright: the base is read on the upright grid.
    let orientation = small.orientation_for(&start.transform).unwrap_or(1);
    let (w, h) = display_dimensions(linear.width, linear.height, orientation);
    let (w, h) = (w as usize, h as usize);
    let mut scene = LinearImage {
        width: w as u32,
        height: h as u32,
        pixels: aligned(&small, &start, w, h)?,
    };
    let clipped: Vec<bool> = scene.pixels.iter().map(|p| top(*p) >= CLIP).collect();
    white_balance::apply_with_white(
        &mut scene,
        start.temperature,
        start.tint,
        small.as_shot_cct,
        small.as_shot_tint,
        small.capture_white,
    );
    let scene = scene.pixels;
    let brightest: Vec<f32> = scene.iter().map(|p| top(*p)).collect();
    let near_black = srgb_decode(NEAR_BLACK as f32 / 255.0);
    let (voting, sources) = voters(&scene, (w, h), &brightest, near_black, &faces);
    let skin = skin(&faces, w, h);
    let mut skinned: Vec<f32> = (0..w * h)
        .filter(|i| skin[*i])
        .map(|i| skin_light(luma_linear(scene[i]), brightest[i]))
        .collect();
    let mut lit: Vec<f32> = (0..w * h)
        .filter(|i| voting[*i])
        .map(|i| luma_linear(scene[i]))
        .collect();
    let (count, block) = blocks(w, h);
    let mut highs = vec![Vec::new(); count];
    for i in (0..w * h).filter(|i| !sources[*i] && !clipped[*i]) {
        highs[block[i]].push(brightest[i]);
    }
    let mut highs: Vec<f32> = highs
        .iter_mut()
        .filter(|block| !block.is_empty())
        .map(|block| quantile(block, 0.5))
        .collect();
    if lit.is_empty() || highs.is_empty() {
        return Err("Auto: no pixel to measure the light on".into());
    }
    let face = !skinned.is_empty();
    let subject = quantile(if face { &mut skinned } else { &mut lit }, 0.5);
    let ev = |y: f32| (y.max(1e-6) / MIDDLE_GREY).log2();
    let read = [
        ev(subject),
        ev(quantile(&mut highs, 0.95)),
        ev(quantile(&mut lit, 0.1)),
        headroom,
        light,
        if face { 1.0 } else { 0.0 },
    ];
    // On hundredths: a readback differs from run to run in its last bits,
    // which must not reach a plan.
    Ok(read.map(|v| (v * 100.0).round() / 100.0))
}

/// `dest` with the levers the Auto decides taken from `src`.
fn with_levers(dest: &DevelopSettings, src: &DevelopSettings) -> DevelopSettings {
    DevelopSettings {
        temperature: src.temperature,
        tint: src.tint,
        exposure: src.exposure,
        highlights: src.highlights,
        shadows: src.shadows,
        contrast: src.contrast,
        blacks: src.blacks,
        whites: src.whites,
        vibrance: src.vibrance,
        clarity: src.clarity,
        texture: src.texture,
        ..dest.clone()
    }
}

/// The faces on a render of `adj`, as normalized `[x, y, width, height]`.
pub fn faces(base: &PreviewBase, adj: &DevelopSettings) -> Result<Vec<[f32; 4]>, String> {
    let image = render_from_base(&base.downscaled_to(FACE_MAX_DIM), adj)
        .map_err(|e| format!("Auto face render: {e}"))?;
    let image = DynamicImage::ImageRgb8(redlnx_render::pipeline::to_srgb_u8(&image));
    Ok(crate::face_light::detect_face_boxes(&image).unwrap_or_default())
}

fn top(p: [f32; 3]) -> f32 {
    p[0].max(p[1]).max(p[2])
}

/// Skin's light from its luminance `y` and its `brightest` channel: their
/// smooth maximum (power `SMOOTH`), the channel at `SKIN_CHANNEL_SHARE`.
fn skin_light(y: f32, brightest: f32) -> f32 {
    let lit = SKIN_CHANNEL_SHARE * brightest;
    (y.powf(SMOOTH) + lit.powf(SMOOTH)).powf(1.0 / SMOOTH)
}

/// The `q` quantile of `values`, reordering them.
fn quantile(values: &mut [f32], q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let rank = ((q * values.len() as f32) as usize).min(values.len() - 1);
    *values.select_nth_unstable_by(rank, f32::total_cmp).1
}

/// Share of the lit half of the base (luminance over its median) under
/// `COLOURED_LIGHT`: a stage's light, which the white keeps instead of
/// neutralizing.
fn coloured_share(pixels: &[[f32; 3]]) -> f32 {
    let mut y: Vec<f32> = pixels.iter().map(|p| luma_linear(*p)).collect();
    let median = quantile(&mut y, 0.5);
    let lit: Vec<&[f32; 3]> = pixels
        .iter()
        .filter(|p| luma_linear(**p) > median)
        .collect();
    let coloured = lit
        .iter()
        .filter(|p| top(***p) >= COLOURED_LIGHT * p[0].min(p[1]).min(p[2]).max(1e-6))
        .count();
    coloured as f32 / lit.len().max(1) as f32
}

/// Scene light, headroom and darkness by nature. The base median is read
/// against EV100, so an exposure error cancels: an underexposed day stays a
/// day and a stage stays dark. A scene dark by nature also has its sources
/// near the clip, where an underexposure leaves the top empty: the darkness
/// is halved as the headroom grows. Without an exposure triplet the light
/// reads half dark.
fn key(pixels: &[[f32; 3]], exif: &ExifMetadata) -> (Option<f32>, f32, f32) {
    let mut y: Vec<f32> = pixels.iter().map(|p| luma_linear(*p)).collect();
    let median = quantile(&mut y, 0.5).max(1e-6);
    let mut tops: Vec<f32> = pixels.iter().map(|p| top(*p)).collect();
    let headroom = (CLIP / quantile(&mut tops, 0.995).max(1e-6))
        .log2()
        .max(0.0);
    let light = match (exif.aperture, exif.shutter_speed, exif.iso) {
        (Some(aperture), Some(shutter), Some(iso))
            if aperture > 0.0 && shutter > 0.0 && iso > 0 =>
        {
            let ev100 = (aperture * aperture / shutter).log2() - (iso as f32 / 100.0).log2();
            Some(ev100 + median.log2())
        }
        _ => None,
    };
    let lit = light.map_or(0.5, |lv| ((LV_NORMAL - lv) / LV_SPAN).clamp(0.0, 1.0));
    (light, headroom, lit * (1.0 + (-headroom).exp2()) / 2.0)
}

/// The Auto as a writer of the develop's record.
fn writer(seam: SeamVersion) -> Writer {
    Writer::Auto {
        version: VERSION,
        seam: seam.provenance_tag().to_string(),
        personal: false,
    }
}

/// The record of `edit` once the Develop's automatic white, `temperature`
/// and `tint`, is put on it outside the Auto: the Auto's all the same.
pub fn white_record(edit: &DevelopSettings, white: (i32, i32), seam: SeamVersion) -> DevelopRecord {
    let mut develop = edit.clone();
    (develop.temperature, develop.tint) = white;
    crate::develop_record::stamp(&mut develop, writer(seam), |key| {
        WHITE_LEVERS.contains(&key)
    });
    develop.record.unwrap_or_default()
}

/// `start` with the Develop's automatic white point
/// (`manual_white_balance::auto_white_solution`), keeping `kept` of the
/// camera's; unchanged where none fits.
fn auto_white(
    base: &PreviewBase,
    start: &DevelopSettings,
    seam: SeamVersion,
    kept: f32,
) -> DevelopSettings {
    let mut adj = start.clone();
    match crate::manual_white_balance::auto_white_solution(base, start, seam, kept) {
        Ok(Some(solution)) => {
            adj.temperature = solution.temperature;
            adj.tint = solution.tint;
        }
        Ok(None) => {}
        Err(error) => tracing::debug!(%error, "auto develop keeps the as-shot white"),
    }
    adj
}

/// A render at the measuring size, one encoded sRGB pixel per entry.
struct View {
    width: usize,
    height: usize,
    rgb: Vec<[u8; 3]>,
}

impl View {
    fn new(tonescale: &BaseTonescale, adj: &DevelopSettings) -> Result<Self, String> {
        let image = tonescale
            .render(adj)
            .map_err(|e| format!("Auto render: {e}"))?;
        let rgb = redlnx_render::pipeline::to_srgb_u8(&image);
        Ok(Self {
            width: rgb.width() as usize,
            height: rgb.height() as usize,
            rgb: rgb.pixels().map(|p| p.0).collect(),
        })
    }

    fn luma(&self, i: usize) -> u8 {
        let p = self.rgb[i];
        ((54 * p[0] as u32 + 183 * p[1] as u32 + 19 * p[2] as u32) >> 8) as u8
    }

    /// Mean encoded step to the right and lower neighbours over `set`, plus
    /// half a code value so a flat region reads finite.
    fn detail(&self, set: &[bool]) -> f32 {
        let (mut sum, mut count) = (0u64, 0u64);
        for (i, _) in set.iter().enumerate().filter(|(_, s)| **s) {
            let (x, y) = (i % self.width, i / self.width);
            let l = self.luma(i) as i32;
            if x + 1 < self.width {
                sum += (self.luma(i + 1) as i32 - l).unsigned_abs() as u64;
            }
            if y + 1 < self.height {
                sum += (self.luma(i + self.width) as i32 - l).unsigned_abs() as u64;
            }
            count += 1;
        }
        (sum as f32 / count.max(1) as f32 + 0.5) / 255.0
    }

    /// Encoded p75 - p25 plus p90 - p10.
    fn spread(&self) -> f32 {
        let mut bins = [0u32; 256];
        for i in 0..self.rgb.len() {
            bins[self.luma(i) as usize] += 1;
        }
        let at = |q: f32| {
            let rank = (q * self.rgb.len() as f32) as u32;
            let mut seen = 0;
            for (bin, n) in bins.iter().enumerate() {
                seen += n;
                if seen > rank {
                    return bin as f32 / 255.0;
                }
            }
            1.0
        };
        at(0.75) - at(0.25) + at(0.9) - at(0.1)
    }

    fn reaches(&self, i: usize, level: u8) -> bool {
        self.rgb[i].iter().any(|v| *v >= level)
    }

    /// Display-linear median of the skin's smooth maximum (`SKIN_CHANNEL_SHARE`)
    /// over `skin`, and of the luminance over `voters`.
    fn subjects(&self, skin: &[bool], voters: &[bool]) -> [Option<f32>; 2] {
        let lin = |i: usize| self.rgb[i].map(|v| srgb_decode(v as f32 / 255.0));
        let y = |p: [f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        let mut face: Vec<f32> = (0..self.rgb.len())
            .filter(|i| skin[*i])
            .map(|i| {
                let p = lin(i);
                skin_light(y(p), p[0].max(p[1]).max(p[2]))
            })
            .collect();
        let mut frame: Vec<f32> = (0..self.rgb.len())
            .filter(|i| voters[*i])
            .map(|i| y(lin(i)))
            .collect();
        let median = |v: &mut Vec<f32>| (!v.is_empty()).then(|| quantile(v, 0.5).max(1e-4));
        [median(&mut face), median(&mut frame)]
    }
}

/// Signed EV that bring `m` into `band` (display light), zero inside it.
fn distance(m: f32, band: (f32, f32)) -> f32 {
    if m < band.0 {
        (band.0 / m).log2()
    } else if m > band.1 {
        -(m / band.1).log2()
    } else {
        0.0
    }
}

/// Squared near zero, logarithmic past `ROBUST_EV`.
fn robust(x: f32) -> f32 {
    ROBUST_EV * ROBUST_EV * (x * x / (ROBUST_EV * ROBUST_EV)).ln_1p()
}

/// What a candidate render is judged on, read once on the photo as it is
/// and on the exposure probe.
struct Judge {
    skin: Vec<bool>,
    voters: Vec<bool>,
    /// Textured diffuse content in the shoulder, and in the toe.
    zones: [Vec<bool>; 2],
    /// A channel near white (`SKIN_CEILING`) on the photo as it is.
    white: Vec<bool>,
    spread: f32,
    detail: [f32; 2],
    bands: [(f32, f32); 2],
    weights: [f32; 2],
    /// Cost factor of brightening: noise and darkness by nature.
    brighten: f32,
    /// Taste multipliers on Highlights and Shadows travel cost (1.0 when neutral).
    hi_cost: f32,
    sh_cost: f32,
    skin_count: usize,
    /// The exposure at which each pixel not `white` clips, and each such
    /// skin pixel reaches `SKIN_CEILING`, ascending: read off how the
    /// exposure probe moved it.
    clip_at: Vec<f32>,
    hot_at: Vec<f32>,
}

impl Judge {
    /// Subject error, clipping, flattening and detail of `view`, in the
    /// subject's EV², higher is better; then the same without the subject's
    /// error.
    fn gain(&self, view: &View) -> [f32; 2] {
        let subjects = view.subjects(&self.skin, &self.voters);
        let error: f32 = (0..2)
            .filter_map(|i| {
                subjects[i].map(|m| self.weights[i] * robust(distance(m, self.bands[i])))
            })
            .sum();
        let n = view.rgb.len() as f32;
        // A pixel already near white clips on any step: it is not clipped anew.
        let new = |i: usize, level: u8| view.reaches(i, level) && !self.white[i];
        let clip = (0..view.rgb.len()).filter(|i| new(*i, 254)).count() as f32 / n;
        let hot = (0..view.rgb.len())
            .filter(|i| self.skin[*i] && new(*i, SKIN_CEILING))
            .count() as f32
            / self.skin_count.max(1) as f32;
        let flat = (1.0 - view.spread() / self.spread.max(1e-3)).max(0.0);
        let detail: f32 = (0..2)
            .map(|z| {
                let share = self.zones[z].iter().filter(|s| **s).count() as f32 / n;
                share * (view.detail(&self.zones[z]) / self.detail[z]).log2()
            })
            .sum();
        [error, 0.0].map(|error| -error - CLIP_WEIGHT * (clip + hot) - FLAT_WEIGHT * flat + detail)
    }

    fn up(&self, v: f32) -> f32 {
        if v > 0.0 { self.brighten } else { 1.0 }
    }

    /// Cost of the travel of `exposure`, `highlights` and `shadows`.
    fn travel(&self, [exposure, highlights, shadows]: [f32; 3]) -> f32 {
        EXPOSURE_COST * self.up(exposure) * (exposure.abs().exp2() - 1.0).powi(2)
            + LEVER_COST
                * (self.hi_cost * (highlights / 100.0).powi(2)
                    + self.sh_cost * self.up(shadows) * (shadows / 100.0).powi(2))
    }

    /// The exposure that best trades the subjects' `needs` (the EV each
    /// wants and the stops it answers each EV with) for the clipping it would
    /// cause and its travel, searched by hundredths of a stop.
    fn exposure(&self, needs: [Option<(f32, f32)>; 2]) -> f32 {
        let share = |at: &[f32], ev: f32| at.partition_point(|e| *e <= ev) as f32;
        let n = self.white.len().max(1) as f32;
        let cost = |ev: f32| {
            let error: f32 = (0..2)
                .filter_map(|i| {
                    needs[i].map(|(need, slope)| self.weights[i] * robust(slope * (need - ev)))
                })
                .sum();
            let clip = share(&self.clip_at, ev) / n;
            let hot = share(&self.hot_at, ev) / self.skin_count.max(1) as f32;
            error + CLIP_WEIGHT * (clip + hot) + self.travel([ev, 0.0, 0.0])
        };
        (-400..=400)
            .map(|h| h as f32 / 100.0)
            .min_by(|a, b| {
                cost(*a)
                    .total_cmp(&cost(*b))
                    .then(a.abs().total_cmp(&b.abs()))
            })
            .unwrap_or(0.0)
    }

    /// The travel a probe's `gain` at `PROBE` pays for, on a gain that grows
    /// less with every step and stops growing at full travel.
    fn amount(&self, gain: f32, brightening: bool) -> f32 {
        if gain <= 0.0 {
            return 0.0;
        }
        let curve = gain / (PROBE * (200.0 - PROBE));
        let factor = if brightening {
            self.sh_cost * self.brighten
        } else {
            self.hi_cost
        };
        let cost = LEVER_COST * factor / 1e4;
        (100.0 * curve / (curve + cost)).round()
    }
}

/// The base's linear pixels, a film negative's positive, under each pixel of a
/// `width` x `height` render of `adj`: the frame's corners mapped back through
/// its framing, the rest between them (exact for a crop and a rotation, close
/// under perspective).
fn aligned(
    base: &PreviewBase,
    adj: &DevelopSettings,
    width: usize,
    height: usize,
) -> Result<Vec<[f32; 3]>, String> {
    use redlnx_render::operators::geometry::transform::display_to_pre_geometry_normalized_oriented as source;
    let linear = crate::manual_white_balance::scene_input(base, adj)?;
    let orientation = base.orientation_for(&adj.transform);
    let (bw, bh) = (linear.width as usize, linear.height as usize);
    let corner = |x: f32, y: f32| {
        source(x, y, bw as u32, bh as u32, &adj.transform, orientation)
            .ok_or("Auto: the framing has no way back to the photo")
    };
    let (upper, lower) = (
        [corner(0.0, 0.0)?, corner(1.0, 0.0)?],
        [corner(0.0, 1.0)?, corner(1.0, 1.0)?],
    );
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    Ok((0..width * height)
        .map(|i| {
            let (x, y) = (
                ((i % width) as f32 + 0.5) / width as f32,
                ((i / width) as f32 + 0.5) / height as f32,
            );
            let edge = |[a, b]: [(f32, f32); 2]| (mix(a.0, b.0, x), mix(a.1, b.1, x));
            let (sx, sy) = (
                mix(edge(upper).0, edge(lower).0, y),
                mix(edge(upper).1, edge(lower).1, y),
            );
            let bx = ((sx * bw as f32) as usize).min(bw.saturating_sub(1));
            let by = ((sy * bh as f32) as usize).min(bh.saturating_sub(1));
            linear.pixels[by * bw + bx]
        })
        .collect())
}

/// Each pixel's block of a `w` x `h` frame cut into `BLOCKS_PER_EDGE` along
/// its long edge, and how many blocks there are.
fn blocks(w: usize, h: usize) -> (usize, Vec<usize>) {
    let side = w.max(h).div_ceil(BLOCKS_PER_EDGE).max(1);
    let cols = w.div_ceil(side);
    let block = (0..w * h)
        .map(|i| (i / w) / side * cols + (i % w) / side)
        .collect();
    (cols * h.div_ceil(side), block)
}

/// Per pixel of a `w` x `h` scene: not a source and not intended black
/// (`SOURCE_RATIO`, `NEAR_BLACK`, read by block on `brightest`, each pixel's
/// brightest channel on the scale of `near_black`), and whether it is a
/// source.
fn voters(
    scene: &[[f32; 3]],
    (w, h): (usize, usize),
    brightest: &[f32],
    near_black: f32,
    faces: &[[f32; 4]],
) -> (Vec<bool>, Vec<bool>) {
    let (count, block) = blocks(w, h);
    let (mut light, mut bright) = (vec![Vec::new(); count], vec![Vec::new(); count]);
    for ((&at, pixel), &level) in block.iter().zip(scene).zip(brightest) {
        light[at].push(top(*pixel));
        bright[at].push(level);
    }
    let medians: Vec<f32> = light.iter_mut().map(|v| quantile(v, 0.5)).collect();
    let black: Vec<bool> = bright
        .iter_mut()
        .map(|v| quantile(v, 0.9) < near_black)
        .collect();
    let mut voting = Vec::with_capacity(w * h);
    let mut sources = Vec::with_capacity(w * h);
    for (i, pixel) in scene.iter().enumerate().take(w * h) {
        let (nx, ny) = (
            ((i % w) as f32 + 0.5) / w as f32,
            ((i / w) as f32 + 0.5) / h as f32,
        );
        let face = faces
            .iter()
            .any(|b| nx >= b[0] && nx <= b[0] + b[2] && ny >= b[1] && ny <= b[1] + b[3]);
        let source = top(*pixel) > SOURCE_RATIO * medians[block[i]];
        sources.push(source && !face);
        voting.push(face || (!source && !black[block[i]]));
    }
    (voting, sources)
}

/// Per pixel of a `w` x `h` frame: inside the skin of one of `faces`, the
/// centre `SKIN_BOX_SHARE` of its box.
fn skin(faces: &[[f32; 4]], w: usize, h: usize) -> Vec<bool> {
    let share = redlnx_core::raw_processor::SKIN_BOX_SHARE;
    (0..w * h)
        .map(|i| {
            let (x, y) = (
                ((i % w) as f32 + 0.5) / w as f32,
                ((i / w) as f32 + 0.5) / h as f32,
            );
            faces.iter().any(|b| {
                (x - b[0] - b[2] / 2.0).abs() <= b[2] * share / 2.0
                    && (y - b[1] - b[3] / 2.0).abs() <= b[3] * share / 2.0
            })
        })
        .collect()
}

/// Stops of linear luminance to the right and lower neighbours.
fn texture(scene: &[[f32; 3]], width: usize, height: usize) -> Vec<f32> {
    let stops: Vec<f32> = scene
        .iter()
        .map(|p| luma_linear(*p).max(1e-5).log2())
        .collect();
    (0..width * height)
        .map(|i| {
            let (x, y) = (i % width, i / width);
            let right = if x + 1 < width {
                (stops[i + 1] - stops[i]).abs()
            } else {
                0.0
            };
            let down = if y + 1 < height {
                (stops[i + width] - stops[i]).abs()
            } else {
                0.0
            };
            right + down
        })
        .collect()
}

/// A candidate: its name, exposure, Highlights and Shadows, and its score.
type Candidate = (&'static str, [f32; 3], f32);

/// Exposure, Highlights and Shadows on `small` from `balanced`, with the
/// candidate kept and every candidate's score. Renders: the photo with no
/// lever moved, the exposure the subjects ask for, that exposure with
/// Highlights and with Shadows probed at `PROBE`, the combination the probes
/// pay for and its half, then `kept`, the levers the photo has now. The best
/// of the seven by gain less travel is kept. The candidates differ only in
/// levers the tonescale tail reads: they render from one Tonescale checkpoint.
fn tone(
    small: &PreviewBase,
    balanced: &DevelopSettings,
    faces: &[[f32; 4]],
    dark: f32,
    noise: f32,
    kept: [f32; 3],
    taste: AutoTaste,
) -> Result<(DevelopSettings, &'static str, Vec<Candidate>), String> {
    let with = |[exposure, highlights, shadows]: [f32; 3]| DevelopSettings {
        exposure: balanced.exposure + exposure,
        highlights: balanced.highlights + highlights.round() as i32,
        shadows: balanced.shadows + shadows.round() as i32,
        ..balanced.clone()
    };
    let tonescale = BaseTonescale::new(small, balanced).map_err(|e| format!("Auto render: {e}"))?;
    let zero = View::new(&tonescale, balanced)?;
    let (w, h) = (zero.width, zero.height);
    let scene = aligned(small, balanced, w, h)?;
    let skin = skin(faces, w, h);
    let brightest: Vec<f32> = zero
        .rgb
        .iter()
        .map(|p| p.iter().copied().max().unwrap_or(0) as f32)
        .collect();
    let (voting, sources) = voters(&scene, (w, h), &brightest, NEAR_BLACK as f32, faces);
    let frame_band = (-dark * KEY_DEPTH).exp2();
    let band_shift = taste.band_ev.clamp(-0.35, 0.35).exp2();
    let skin_count = skin.iter().filter(|s| **s).count();
    let has_skin = skin_count > 0;
    let mut judge = Judge {
        skin,
        voters: voting,
        zones: [Vec::new(), Vec::new()],
        white: (0..w * h).map(|i| zero.reaches(i, SKIN_CEILING)).collect(),
        skin_count,
        spread: zero.spread(),
        detail: [1.0, 1.0],
        bands: [
            (
                (srgb_decode(FACE_BAND.0) * band_shift).clamp(0.02, 0.85),
                (srgb_decode(FACE_BAND.1) * band_shift).clamp(0.05, 0.92),
            ),
            (
                (srgb_decode(MID_BAND.0) * frame_band * band_shift).clamp(0.01, 0.80),
                (srgb_decode(MID_BAND.1) * frame_band * band_shift).clamp(0.02, 0.88),
            ),
        ],
        weights: [if has_skin { 1.0 } else { 0.0 }, FRAME_WEIGHT + dark],
        brighten: (1.0 + noise) * (1.0 + dark),
        hi_cost: TASTE_COST_BASE.powi(taste.highlight_bias.clamp(-2, 2) as i32),
        sh_cost: TASTE_COST_BASE.powi(taste.shadow_bias.clamp(-2, 2) as i32),
        clip_at: Vec::new(),
        hot_at: Vec::new(),
    };

    let at_zero = zero.subjects(&judge.skin, &judge.voters);
    let first =
        judge.exposure([0, 1].map(|i| at_zero[i].map(|m| (distance(m, judge.bands[i]), 1.0))));
    let exposed = if first == 0.0 {
        None
    } else {
        Some(View::new(&tonescale, &with([first, 0.0, 0.0]))?)
    };
    let probe = exposed.as_ref().unwrap_or(&zero);
    // Each subject's remaining distance at the slope its light answered the
    // exposure probe with.
    let full_exposure = match &exposed {
        None => first,
        Some(view) => {
            let peak = |v: &View, i: usize| {
                srgb_decode(*v.rgb[i].iter().max().unwrap_or(&0) as f32 / 255.0).max(1e-4)
            };
            let reach = |pixels: &mut dyn Iterator<Item = usize>, level: f32| {
                let mut at: Vec<f32> = pixels
                    .filter_map(|i| {
                        let (p0, p1) = (peak(&zero, i), peak(view, i));
                        let rate = (p1 / p0).log2() / first;
                        (rate > 0.0).then(|| (level / p0).log2() / rate)
                    })
                    .collect();
                at.sort_by(f32::total_cmp);
                at
            };
            judge.clip_at = reach(
                &mut (0..w * h).filter(|i| !judge.white[*i]),
                srgb_decode(254.0 / 255.0),
            );
            judge.hot_at = reach(
                &mut (0..w * h).filter(|i| judge.skin[*i] && !judge.white[*i]),
                srgb_decode(SKIN_CEILING as f32 / 255.0),
            );
            let at_first = view.subjects(&judge.skin, &judge.voters);
            judge.exposure([0, 1].map(|i| {
                let (m0, m1) = (at_zero[i]?, at_first[i]?);
                let slope = ((m1 / m0).log2() / first).clamp(0.25, 4.0);
                Some((first + distance(m1, judge.bands[i]) / slope, slope))
            }))
        }
    };

    let texture = texture(&scene, w, h);
    let shoulder = 255.0 * (1.0 - ZONE);
    let toe = 255.0 * ZONE;
    judge.zones = [
        (0..w * h)
            .map(|i| probe.luma(i) as f32 >= shoulder && texture[i] >= TEXTURE_STOPS && !sources[i])
            .collect(),
        (0..w * h)
            .map(|i| {
                probe.luma(i) as f32 <= toe
                    && texture[i] >= TEXTURE_STOPS * (1.0 + noise)
                    && judge.voters[i]
            })
            .collect(),
    ];
    judge.detail = [zero.detail(&judge.zones[0]), zero.detail(&judge.zones[1])];

    // Highlights and Shadows are paid by what they show, not by the subject:
    // moving the subject is the exposure's.
    let zero_gain = judge.gain(&zero);
    let probe_gain = exposed.as_ref().map_or(zero_gain, |view| judge.gain(view));
    let mut candidates: Vec<Candidate> = vec![("zero", [0.0; 3], zero_gain[0])];
    if exposed.is_some() {
        candidates.push(("exposure", [first, 0.0, 0.0], probe_gain[0]));
    }
    let mut amounts = [0.0f32; 2];
    for lever in 0..2 {
        if !judge.zones[lever].iter().any(|s| *s) {
            continue;
        }
        let levers = [[first, -PROBE, 0.0], [first, 0.0, PROBE]][lever];
        let gain = judge.gain(&View::new(&tonescale, &with(levers))?);
        candidates.push((["highlights", "shadows"][lever], levers, gain[0]));
        amounts[lever] = judge.amount(gain[1] - probe_gain[1], lever == 1);
    }
    let paid = [("full", 1.0f32), ("half", 0.5)].map(|(name, scale)| {
        let levers = [
            (full_exposure * scale * 100.0).round() / 100.0,
            (-amounts[0] * scale).round(),
            (amounts[1] * scale).round(),
        ];
        (name, levers)
    });
    for (name, levers) in paid.into_iter().chain([("kept", kept)]) {
        // Under half a step of exposure apart is the same candidate.
        let same = |l: &[f32; 3]| l.iter().zip(levers).all(|(a, b)| (a - b).abs() < 0.005);
        if candidates.iter().any(|(_, l, _)| same(l)) {
            continue;
        }
        let gain = judge.gain(&View::new(&tonescale, &with(levers))?);
        candidates.push((name, levers, gain[0]));
    }
    for candidate in &mut candidates {
        candidate.2 -= judge.travel(candidate.1);
    }
    let (chosen, levers, _) = candidates
        .iter()
        .copied()
        .reduce(|best, c| if c.2 > best.2 { c } else { best })
        .expect("the photo as it is is always a candidate");
    Ok((with(levers), chosen, candidates))
}
