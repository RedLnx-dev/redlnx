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

use rayon::prelude::*;
use redlnx_common::utils::smoothstep;
use redlnx_common::{MAX_TONAL_ZONES, TonalZoneSet};

use super::{cam_jmh, chroma_contrast, tone_log};
use crate::pipeline::LinearImage;

const LEVER_EPS: f32 = 1e-4;
const SCALE_PER_UNIT: f32 = 0.45;
pub const MIN_SCALE: f32 = 0.25;
/// Upper clamp, mirrored by the WGSL literal.
pub const MAX_SCALE: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
pub struct ChromaScaleParams {
    /// Contrast on the chroma axis. Unlike the zones it is not a gain and does
    /// not read the EV plane: see `chroma_contrast.rs`.
    pub chroma_contrast: f32,
    pub exposure_ev: f32,
    /// User-defined zones. [`TonalZoneTable::EMPTY`] = no zone term.
    pub zones: TonalZoneTable,
}

/// One zone in the form the CPU loop and the GPU kernel consume: resolved out
/// of the persisted set (enable applied, values sanitized).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedTonalZone {
    pub center_ev: f32,
    pub half_width_ev: f32,
    pub transition_ev: f32,
    pub chroma: f32,
}

/// Bounded zone table carried by value in [`ChromaScaleParams`] and in the GPU
/// payload. The cap is [`MAX_TONAL_ZONES`], shared with the UI.
#[derive(Clone, Copy, Debug)]
pub struct TonalZoneTable {
    zones: [ResolvedTonalZone; MAX_TONAL_ZONES],
    count: u8,
}

impl TonalZoneTable {
    pub const EMPTY: Self = Self {
        zones: [ResolvedTonalZone {
            center_ev: 0.0,
            half_width_ev: 0.0,
            transition_ev: 0.0,
            chroma: 0.0,
        }; MAX_TONAL_ZONES],
        count: 0,
    };

    /// Enabled zones with a non-neutral amount, sanitized and bounded. A
    /// neutral zone is dropped, so adding one changes nothing until it is moved.
    pub fn from_set(set: &TonalZoneSet) -> Self {
        let mut table = Self::EMPTY;
        for zone in set.zones.iter().filter(|zone| zone.enabled) {
            let zone = zone.sanitized();
            if zone.chroma.abs() < LEVER_EPS {
                continue;
            }
            let index = usize::from(table.count);
            if index == MAX_TONAL_ZONES {
                break;
            }
            table.zones[index] = ResolvedTonalZone {
                center_ev: zone.center_ev.clamp(tone_log::MIN_EV, tone_log::MAX_EV),
                half_width_ev: zone.half_width_ev,
                transition_ev: zone.transition_ev,
                chroma: zone.chroma,
            };
            table.count += 1;
        }
        table
    }

    pub fn zones(&self) -> &[ResolvedTonalZone] {
        &self.zones[..usize::from(self.count)]
    }

    pub fn is_active(&self) -> bool {
        self.count > 0
    }
}

impl ChromaScaleParams {
    /// The single engagement predicate for the scene-chroma lever, shared by
    /// the CPU arm here and the GPU planner: a map exists iff a tonal zone or
    /// the chroma-contrast axis is off neutral.
    pub fn is_active(&self) -> bool {
        self.zone_active() || self.chroma_contrast_active()
    }

    /// Whether anything in this composer needs the EV plane. The chroma-contrast
    /// axis is pointwise in M, so a frame where it is the only live control must
    /// not pay for EIGF and the EV passes.
    pub fn zone_active(&self) -> bool {
        self.zones.is_active()
    }

    pub fn chroma_contrast_active(&self) -> bool {
        self.chroma_contrast.abs() >= LEVER_EPS
    }
}

pub fn scale_map(image: &LinearImage, params: &ChromaScaleParams) -> Option<Vec<f32>> {
    if !params.is_active() {
        return None;
    }
    let chroma_contrast = params.chroma_contrast.clamp(-1.0, 1.0);
    let axis_active = params.chroma_contrast_active();

    // The zone terms need the EV plane; the chroma-contrast axis does not, so a
    // frame driving only the axis skips EIGF (the GPU planner makes the same split).
    let ev = params
        .zone_active()
        .then(|| tone_log::local_ev_map(image, params.exposure_ev));

    // M_ref is read from the buffer at the tail input, before ToneLog's gain. The
    // GPU arm must sample the same stage or the two arms classify the same pixel
    // differently (`gpu/spatial/ops/tone_log.rs`).
    let reference_chroma = axis_active.then(|| {
        let mut chroma = vec![0.0_f32; image.pixels.len()];
        chroma
            .par_iter_mut()
            .zip(image.pixels.par_iter())
            .for_each(|(out, pixel)| {
                *out = cam_jmh::linear_rec2020_to_jmh(pixel[0], pixel[1], pixel[2])[1];
            });
        chroma
    });

    let zone_scale = |index: usize| -> f32 {
        let Some(ev) = ev.as_ref() else {
            return 1.0;
        };
        1.0 + SCALE_PER_UNIT * custom_zone_amount(&params.zones, ev[index])
    };

    let mut scales = vec![0.0_f32; image.pixels.len()];
    scales
        .par_iter_mut()
        .enumerate()
        .for_each(|(index, scale)| {
            let axis = reference_chroma.as_ref().map_or(1.0, |chroma| {
                chroma_contrast::factor(chroma[index], chroma_contrast)
            });
            *scale = (zone_scale(index) * axis).clamp(MIN_SCALE, MAX_SCALE);
        });
    Some(scales)
}

/// Normalized partition over the custom zones: the raw weights sum to at most 1,
/// so overlapping zones blend instead of stacking. A neutral zone is absent from
/// the table, so adding one changes nothing until it is moved.
#[inline]
fn custom_zone_amount(zones: &TonalZoneTable, value: f32) -> f32 {
    let mut total = 0.0;
    let mut weighted = 0.0;
    for zone in zones.zones() {
        let weight = zone_weight(zone, value);
        total += weight;
        weighted += weight * zone.chroma;
    }
    weighted / total.max(1.0)
}

/// Full amount on the plateau `[center ± half_width]`, smooth ramp of width
/// `transition` on both sides. `transition = 0` is a hard edge; a zero-width
/// plateau with no transition selects a single EV (measure zero, explicit).
#[inline]
fn zone_weight(zone: &ResolvedTonalZone, value: f32) -> f32 {
    let low = zone.center_ev - zone.half_width_ev;
    let high = zone.center_ev + zone.half_width_ev;
    if zone.transition_ev > 0.0 {
        smoothstep(low - zone.transition_ev, low, value)
            * (1.0 - smoothstep(high, high + zone.transition_ev, value))
    } else if value >= low && value <= high {
        1.0
    } else {
        0.0
    }
}

/// The editor's picture of a zone set over the EV axis it acts on, sampled at
/// `samples` evenly spaced EVs from [`tone_log::MIN_EV`] to [`tone_log::MAX_EV`]:
/// the amount the render adds there, and each zone's own footprint (a neutral
/// or disabled zone still shows where it sits).
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneProfile {
    pub ev_min: f32,
    pub ev_max: f32,
    pub amount: Vec<f32>,
    pub footprints: Vec<Vec<f32>>,
}

pub fn zone_profile(set: &TonalZoneSet, samples: usize) -> ZoneProfile {
    let samples = samples.max(2);
    let table = TonalZoneTable::from_set(set);
    let ev_at = |index: usize| {
        tone_log::MIN_EV
            + (tone_log::MAX_EV - tone_log::MIN_EV) * index as f32 / (samples - 1) as f32
    };
    let footprints = set
        .zones
        .iter()
        .take(MAX_TONAL_ZONES)
        .map(|zone| {
            let zone = zone.sanitized();
            let resolved = ResolvedTonalZone {
                center_ev: zone.center_ev.clamp(tone_log::MIN_EV, tone_log::MAX_EV),
                half_width_ev: zone.half_width_ev,
                transition_ev: zone.transition_ev,
                chroma: zone.chroma,
            };
            (0..samples)
                .map(|index| zone_weight(&resolved, ev_at(index)))
                .collect()
        })
        .collect();
    ZoneProfile {
        ev_min: tone_log::MIN_EV,
        ev_max: tone_log::MAX_EV,
        amount: (0..samples)
            .map(|index| custom_zone_amount(&table, ev_at(index)))
            .collect(),
        footprints,
    }
}

/// Share of the frame at each EV of the plane the zones read, `bins` evenly
/// spaced over [`tone_log::MIN_EV`]..[`tone_log::MAX_EV`] and summing to 1.
pub fn ev_histogram(image: &LinearImage, exposure_ev: f32, bins: usize) -> Vec<f32> {
    let bins = bins.max(1);
    let mut counts = vec![0.0_f32; bins];
    let ev = tone_log::local_ev_map(image, exposure_ev);
    let span = tone_log::MAX_EV - tone_log::MIN_EV;
    for value in &ev {
        let slot = ((value - tone_log::MIN_EV) / span * bins as f32) as usize;
        counts[slot.min(bins - 1)] += 1.0;
    }
    let total = ev.len().max(1) as f32;
    counts.iter_mut().for_each(|count| *count /= total);
    counts
}
