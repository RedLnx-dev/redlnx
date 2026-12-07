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

//! Mood: where a photo's Mood controls stand and what they put on its levers.
//!
//! The controls write [`crate::DevelopSettings`] levers; the engine
//! (`redlnx_engine::mood`) computes them. Beside the levers each photo keeps
//! its control positions — the set's value plus the photo's own offset — and
//! the amount the Mood added to every lever, so a new position takes the old
//! contribution away before adding its own and an edit made in Manual stays.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Knob travel either side (Recovery's only side): 100 is the recipe, past it
/// extrapolates.
pub const MOOD_KNOB_LIMIT: f32 = 200.0;
/// Rose travel either side of each axis, and radius of each colour wheel.
pub const MOOD_PAD_LIMIT: f32 = 100.0;

/// The Mood controls. Knobs run `-200..=200`, Recovery `0..=200`; the rose
/// runs `-100..=100` on each axis, as do the white balance controls; each
/// wheel point lies within radius 100.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MoodPositions {
    pub brightness: f32,
    pub contrast: f32,
    pub color: f32,
    pub presence: f32,
    /// Dynamic-range recovery, `0..=200`: zero is untouched, 100 is full
    /// highlight/shadow rescue, past 100 extrapolates for extreme backlight.
    pub recovery: f32,
    /// The rose, horizontal axis: Dreamy at `-100`, Crispy at `+100`.
    pub rose_x: f32,
    /// The rose, vertical axis: Airy at `-100`, Moody at `+100`.
    pub rose_y: f32,
    /// Colour wheel point per tonal zone, Cartesian: the angle is the grading
    /// hue, the distance from the centre its saturation.
    pub shadows: [f32; 2],
    pub midtones: [f32; 2],
    pub highlights: [f32; 2],
    /// The global grading's point, on the same wheel.
    pub global: [f32; 2],
    /// White balance from the photo's own: cooler (`-`) or warmer (`+`).
    pub warmth: f32,
    /// White balance tint from the photo's own: green (`-`) or magenta (`+`).
    pub tint: f32,
}

impl MoodPositions {
    /// Every control inside its travel; a non-finite value reads as 0.
    pub fn clamped(self) -> Self {
        let knob = |v: f32| finite(v).clamp(-MOOD_KNOB_LIMIT, MOOD_KNOB_LIMIT);
        let axis = |v: f32| finite(v).clamp(-MOOD_PAD_LIMIT, MOOD_PAD_LIMIT);
        let disc = |p: [f32; 2]| {
            let [x, y] = p.map(finite);
            let r = x.hypot(y);
            if r > MOOD_PAD_LIMIT {
                [x * MOOD_PAD_LIMIT / r, y * MOOD_PAD_LIMIT / r]
            } else {
                [x, y]
            }
        };
        Self {
            brightness: knob(self.brightness),
            contrast: knob(self.contrast),
            color: knob(self.color),
            presence: knob(self.presence),
            recovery: finite(self.recovery).clamp(0.0, MOOD_KNOB_LIMIT),
            rose_x: axis(self.rose_x),
            rose_y: axis(self.rose_y),
            shadows: disc(self.shadows),
            midtones: disc(self.midtones),
            highlights: disc(self.highlights),
            global: disc(self.global),
            warmth: axis(self.warmth),
            tint: axis(self.tint),
        }
    }

    /// The set's value plus a photo's offset, inside the travel.
    pub fn plus(self, other: Self) -> Self {
        let add = |a: [f32; 2], b: [f32; 2]| [a[0] + b[0], a[1] + b[1]];
        Self {
            brightness: self.brightness + other.brightness,
            contrast: self.contrast + other.contrast,
            color: self.color + other.color,
            presence: self.presence + other.presence,
            recovery: self.recovery + other.recovery,
            rose_x: self.rose_x + other.rose_x,
            rose_y: self.rose_y + other.rose_y,
            shadows: add(self.shadows, other.shadows),
            midtones: add(self.midtones, other.midtones),
            highlights: add(self.highlights, other.highlights),
            global: add(self.global, other.global),
            warmth: self.warmth + other.warmth,
            tint: self.tint + other.tint,
        }
        .clamped()
    }

    /// The offset that takes `set` to `self`.
    pub fn minus(self, set: Self) -> Self {
        let sub = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
        Self {
            brightness: self.brightness - set.brightness,
            contrast: self.contrast - set.contrast,
            color: self.color - set.color,
            presence: self.presence - set.presence,
            recovery: self.recovery - set.recovery,
            rose_x: self.rose_x - set.rose_x,
            rose_y: self.rose_y - set.rose_y,
            shadows: sub(self.shadows, set.shadows),
            midtones: sub(self.midtones, set.midtones),
            highlights: sub(self.highlights, set.highlights),
            global: sub(self.global, set.global),
            warmth: self.warmth - set.warmth,
            tint: self.tint - set.tint,
        }
    }

    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// A photo's Mood: control positions and what they added to the levers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MoodState {
    /// The set's control positions when the photo last took them.
    pub set: MoodPositions,
    /// The photo's own offset from the set.
    pub offset: MoodPositions,
    /// The Mood's black-and-white switch.
    pub monochrome: bool,
    /// The Mood's smart noise reduction switch.
    pub smart_nr: bool,
    /// The photo's as-shot white balance (Kelvin, tint), once a control gave
    /// it: what a warmth or tint move starts from on a photo left As Shot.
    pub as_shot: Option<[f32; 2]>,
    /// Lever key → amount the Mood added to that lever, in lever units.
    pub applied: BTreeMap<String, f32>,
}

impl MoodState {
    /// Where this photo's controls stand: the set's value plus its offset.
    pub fn positions(&self) -> MoodPositions {
        self.set.plus(self.offset)
    }

    /// Nothing moved and nothing added: the photo carries no Mood.
    pub fn is_neutral(&self) -> bool {
        self.set.is_neutral()
            && self.offset.is_neutral()
            && !self.monochrome
            && !self.smart_nr
            && self.applied.is_empty()
    }
}

/// What the recipes read about a photo, measured once from its rendition and
/// kept in the catalog. A photo without facts takes the rows without scene.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MoodFacts {
    /// Native scene key (`"event:<value>"`); empty when the classifier did
    /// not run or named no event.
    pub scene: String,
    /// The classifier found a person.
    pub person: bool,
    /// Mean display luma, `0..=1`.
    pub luma: f32,
    /// Share of pixels near white, `0..=1`.
    pub highlights: f32,
    /// Colour cast of the midtones, `-1` cool … `+1` warm.
    pub warmth: f32,
    /// Spread of display luma (standard deviation), `0..=0.5`.
    pub contrast: f32,
}
