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

//! The Develop's automatic white point per light sequence, planned alike for
//! training and style application. Photos shot in a row under one light take
//! the point of the sequence's first photo, its probe: only probes are read,
//! and consecutive shots share one white. A photo alone is its own probe.
//!
//! The same base of the probe gives the photo's light measured at that white
//! ([`crate::auto_develop::measure`]), which the other photos of the sequence
//! take moved by their own exposure value: what a style's light is learned
//! from.
//!
//! A sequence runs on while the same body's next shot comes at most
//! [`MAX_GAP_SECONDS`] later, within [`MAX_EV_STEP`] of its exposure and
//! [`MAX_CAMERA_WHITE_STEP`] mired of its camera white, with the same flash
//! state. Thresholds measured on reference jobs against each photo's own point.
//!
//! The same sequences tell which photos of a job were shot under one light
//! ([`series_lights`]): a correction made by hand on one of them holds for the
//! others.

use std::borrow::Borrow;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use redlnx_common::{ExifMetadata, ImageFeatures, LightMeasure};
use redlnx_core::RawLinearFrame;

use crate::adaptive_model::features::{
    LIGHT_COLUMNS, LIGHT_EV100, LIGHT_LIGHTNESS, LIGHT_P95, light_row,
};
use crate::adaptive_model::training::median;
use crate::auto_white_archive::{LIGHT, MEASURE_VERSION, WHITE};

const MAX_GAP_SECONDS: i64 = 30;
const MAX_EV_STEP: f32 = 0.5;
const MAX_CAMERA_WHITE_STEP: f32 = 10.0;

/// What places a photo in a sequence.
struct Shot<'a> {
    body: (Option<&'a str>, Option<&'a str>),
    time: i64,
    /// Exposure value at ISO 100.
    ev: f32,
    camera_mired: f32,
    flash: bool,
}

impl<'a> Shot<'a> {
    /// `None` when a reading is missing: the photo stays alone.
    fn of(features: &'a ImageFeatures) -> Option<Self> {
        let exif = &features.exif;
        let date = exif.date_taken.as_deref()?.trim();
        let time = chrono::NaiveDateTime::parse_from_str(date, "%Y:%m:%d %H:%M:%S")
            .ok()?
            .and_utc()
            .timestamp();
        let ev = (exif.aperture?.powi(2) / exif.shutter_speed?).log2()
            - (exif.iso? as f32 / 100.0).log2();
        let cct = features.color_distribution.camera_neutral_cct;
        (ev.is_finite() && cct > 0).then(|| Self {
            body: (exif.make.as_deref(), exif.model.as_deref()),
            time,
            ev,
            camera_mired: 1e6 / cct as f32,
            flash: exif.flash.unwrap_or(false),
        })
    }

    /// Whether `next`, the body's following shot, continues this one's
    /// sequence.
    fn continues_into(&self, next: &Self) -> bool {
        self.body == next.body
            && next.time - self.time <= MAX_GAP_SECONDS
            && (next.ev - self.ev).abs() <= MAX_EV_STEP
            && (next.camera_mired - self.camera_mired).abs() <= MAX_CAMERA_WHITE_STEP
            && self.flash == next.flash
    }
}

/// Each photo's probe, as an index into `photos`.
pub(crate) fn probe_of<F: Borrow<ImageFeatures>>(photos: &[(&Path, F)]) -> Vec<usize> {
    let mut shots: Vec<(usize, Shot<'_>)> = photos
        .iter()
        .enumerate()
        .filter_map(|(index, (_, features))| Some((index, Shot::of(features.borrow())?)))
        .collect();
    shots.sort_by(|(a, x), (b, y)| {
        (x.body, x.time, photos[*a].0).cmp(&(y.body, y.time, photos[*b].0))
    });
    let mut probe: Vec<usize> = (0..photos.len()).collect();
    for pair in shots.windows(2) {
        let ((previous, shot), (next, next_shot)) = (&pair[0], &pair[1]);
        if shot.continues_into(next_shot) {
            probe[*next] = probe[*previous];
        }
    }
    probe
}

/// The light of the sequence a photo was shot in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeriesLight {
    /// The sequence's probe, as an index into the photos read together.
    series: usize,
    /// Median exposure value at ISO 100 of the sequence's shots.
    ev: f32,
    flash: bool,
    /// The probe's automatic white point, in mired; `None` when it has none.
    white_mired: Option<f32>,
}

impl SeriesLight {
    /// How much of a correction made under `other` holds under this light,
    /// from 0 to 1: all of it inside one sequence; between two sequences with
    /// the same flash state, a Gaussian of their distance in exposure and in
    /// white point, on the scales [`MAX_EV_STEP`] and
    /// [`MAX_CAMERA_WHITE_STEP`]; nothing otherwise. The scales are the
    /// sequence's own thresholds, not measured for this use. Both lights come
    /// from one [`series_lights`] call.
    pub(crate) fn shares(&self, other: &Self) -> f32 {
        if self.series == other.series {
            return 1.0;
        }
        match (self.white_mired, other.white_mired) {
            (Some(own), Some(theirs)) if self.flash == other.flash => {
                let ev = (self.ev - other.ev) / MAX_EV_STEP;
                let white = (own - theirs) / MAX_CAMERA_WHITE_STEP;
                (-0.5 * (ev * ev + white * white)).exp()
            }
            _ => 0.0,
        }
    }
}

/// Each photo's sequence light, once [`record_sequence_points`] has written
/// the probes' points into the same `photos`; `None` for a photo no sequence
/// can place.
pub(crate) fn series_lights<F: Borrow<ImageFeatures>>(
    photos: &[(&Path, F)],
) -> Vec<Option<SeriesLight>> {
    let probe = probe_of(photos);
    let shots: Vec<Option<Shot<'_>>> = photos
        .iter()
        .map(|(_, features)| Shot::of(features.borrow()))
        .collect();
    let mut evs = vec![Vec::new(); photos.len()];
    for (shot, series) in shots.iter().zip(&probe) {
        evs[*series].extend(shot.as_ref().map(|shot| shot.ev));
    }
    let evs: Vec<f32> = evs.into_iter().map(median).collect();
    shots
        .iter()
        .zip(&probe)
        .map(|(shot, &series)| {
            let cct = photos[series]
                .1
                .borrow()
                .color_distribution
                .develop_auto_cct;
            Some(SeriesLight {
                series,
                ev: evs[series],
                flash: shot.as_ref()?.flash,
                white_mired: (cct > 0).then(|| 1e6 / cct as f32),
            })
        })
        .collect()
}

/// What a probe reads: its automatic white point (Kelvin, tint) and its light
/// measured at it ([`crate::auto_develop::measure`]).
type Reading = (Option<(u32, f32)>, Option<[f32; 6]>);

/// A probe's reading: what the archives hold of it, the rest read off one
/// base of `frame` (the photo decoded without a DCP) or of a decode, and
/// archived. The light only with `light`.
fn read_probe(
    path: &Path,
    exif: &ExifMetadata,
    light: bool,
    frame: Option<&RawLinearFrame>,
    computed: &AtomicUsize,
) -> Reading {
    let key = crate::auto_white_archive::key(path);
    let mut white = key
        .and_then(|key| WHITE.lookup(key))
        .map(|[kelvin, tint]| (kelvin as u32, tint));
    let mut tone = key.filter(|_| light).and_then(|key| LIGHT.lookup(key));
    if white.is_some() && (tone.is_some() || !light) {
        return (white, tone);
    }
    computed.fetch_add(1, Ordering::Relaxed);
    let decoded;
    let frame = match frame {
        Some(frame) => frame,
        None => match redlnx_render::nonraw::decode_photo_frame(path, None, Default::default()) {
            Ok(frame) => {
                decoded = frame;
                &decoded
            }
            Err(_) => return (white, tone),
        },
    };
    let Some(base) = crate::manual_white_balance::probe_base(frame, exif) else {
        return (white, tone);
    };
    if white.is_none() {
        white = crate::manual_white_balance::auto_white_point(&base);
        if let (Some(key), Some((kelvin, tint))) = (key, white) {
            WHITE.record(key, [kelvin as f32, tint]);
        }
    }
    if let Some(white) = white.filter(|_| light) {
        match crate::auto_develop::measure(&base, white, exif) {
            Ok(reading) => {
                tone = Some(reading);
                if let Some(key) = key {
                    LIGHT.record(key, reading);
                }
            }
            Err(error) => {
                tracing::debug!(path = %path.display(), %error, "probe's light not measured")
            }
        }
    }
    (white, tone)
}

/// A probe's light measures on a photo of its sequence, from the light rows
/// of both: the subject, highlights and shadows darker, and the headroom
/// wider, by the stops the camera exposed the photo under the probe; scene
/// light and face as measured. `None` without the measures or either row.
fn carried(
    reading: Option<[f32; 6]>,
    probe: Option<[f32; LIGHT_COLUMNS]>,
    own: Option<[f32; LIGHT_COLUMNS]>,
) -> Option<LightMeasure> {
    let [subject, highlight, shadow, headroom, scene_light, face] = reading?;
    let (probe, own) = (probe?, own?);
    let ev_step = own[LIGHT_EV100] - probe[LIGHT_EV100];
    Some(LightMeasure {
        version: MEASURE_VERSION,
        subject_ev: subject - ev_step,
        highlight_ev: highlight - ev_step,
        shadow_ev: shadow - ev_step,
        headroom: headroom + ev_step,
        scene_light,
        face: face > 0.0,
        ev_step,
        lightness_step: own[LIGHT_LIGHTNESS] - probe[LIGHT_LIGHTNESS],
        p95_step: own[LIGHT_P95] - probe[LIGHT_P95],
    })
}

/// How far [`record_sequence_points`] has got, for a progress display: the
/// probes it plans, set once the sequences are formed, and the probes done.
#[derive(Default)]
pub struct ProbeProgress {
    pub planned: OnceLock<usize>,
    pub done: AtomicUsize,
}

/// Writes the Develop's automatic white point into each photo's features: its
/// sequence probe's, found on up to `threads` threads; `frame` spares the
/// decode of the photo it holds. `proceed` hears each probe first and skips
/// it on `false` (a cancelled run); `progress` counts the probes, skipped
/// ones included. A photo whose probe has no point carries none.
///
/// With `light` the probe's light is measured on the same base, where the
/// probe has a light row to answer with, and written carried into each photo
/// of its sequence; without it no photo carries one.
pub fn record_sequence_points(
    photos: &mut [(&Path, &mut ImageFeatures)],
    threads: usize,
    frame: Option<(&Path, &RawLinearFrame)>,
    light: bool,
    proceed: &(dyn Fn(&Path) -> bool + Sync),
    progress: Option<&ProbeProgress>,
) {
    let started = std::time::Instant::now();
    let probe = probe_of(photos);
    let mut probes = probe.clone();
    probes.sort_unstable();
    probes.dedup();
    if let Some(progress) = progress {
        progress.planned.get_or_init(|| probes.len());
    }
    let rows: Vec<Option<[f32; LIGHT_COLUMNS]>> = photos
        .iter()
        .map(|(_, features)| light_row(features).filter(|_| light))
        .collect();
    let read: Vec<(&Path, &ExifMetadata, bool)> = probes
        .iter()
        .map(|&index| {
            (
                photos[index].0,
                &photos[index].1.exif,
                rows[index].is_some(),
            )
        })
        .collect();
    let computed = AtomicUsize::new(0);
    let readings = crate::photo_threads::map_on(threads, read.len(), |slot| {
        let (path, exif, light) = read[slot];
        let reading = if proceed(path) {
            let frame = frame
                .filter(|(open, _)| *open == path)
                .map(|(_, frame)| frame);
            read_probe(path, exif, light, frame, &computed)
        } else {
            (None, None)
        };
        if let Some(progress) = progress {
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
        reading
    });
    for (index, (_, features)) in photos.iter_mut().enumerate() {
        let slot = probes
            .binary_search(&probe[index])
            .expect("every probe is listed");
        let (white, tone) = readings[slot];
        let (kelvin, tint) = white.unwrap_or_default();
        features.color_distribution.develop_auto_cct = kelvin;
        features.color_distribution.develop_auto_tint = tint;
        features.light_measure = carried(tone, rows[probe[index]], rows[index]);
    }
    tracing::info!(
        photos = photos.len(),
        probes = probes.len(),
        computed = computed.into_inner(),
        light,
        elapsed_ms = started.elapsed().as_millis() as u64,
        "automatic white points per light sequence"
    );
}
