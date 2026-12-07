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

//! The Mood a develop made outside it reads as.
//!
//! A develop is its Mood plus an edit of its own: the Mood's record says how
//! much of each lever the controls added, the rest is the photo's. A develop
//! made in Manual carries no record, so this finds the control positions
//! whose recipes leave the smallest edit of its own and writes the record for
//! them. No lever moves: the picture stays, and the next move of a control
//! takes away exactly what the record holds.
//!
//! The recipes are read, never mirrored: every candidate goes through
//! `recipes::contribution`. It is admitted only when every lever, the Mood
//! taken away and put back, reads the photo's own again (inside its travel,
//! or held there by the lever's own rounding), so no later move jumps; among
//! those the one nearest `fresh` wins, each
//! lever counted in the amount the controls give it at the end of their
//! travel. The white balance is two controls of one lever each: they stand
//! where the shift from As Shot lands on the photo's temperature and tint, or
//! stay at rest.

use std::cell::RefCell;
use std::collections::BTreeMap;

use redlnx_common::{DevelopSettings, MOOD_KNOB_LIMIT, MoodFacts, MoodPositions, MoodState};

use super::{CURVE_ON, ZONES, add, grading_keys, levers, recipes, withdraw};
use crate::adaptive_model::SliderSpec;

/// The controls searched together: the knobs and the rose's two axes.
const AXES: usize = 7;
const COLOR: usize = 2;
const ROSE: [usize; 2] = [5, 6];
/// The order of a round. The rose first: its poles write effects no knob
/// does, and a knob searched before them takes the share of a lever they have
/// in common, which the pole then cannot claim.
const ROUND: [usize; AXES] = [5, 6, 0, 1, 2, 3, 4];
/// The white balance controls and the lever each one writes.
const WHITE_BALANCE: [(usize, &str); 2] = [(7, "temperature"), (8, "tint")];

fn axis(positions: &mut MoodPositions, index: usize) -> &mut f32 {
    match index {
        0 => &mut positions.brightness,
        1 => &mut positions.contrast,
        COLOR => &mut positions.color,
        3 => &mut positions.presence,
        4 => &mut positions.recovery,
        5 => &mut positions.rose_x,
        6 => &mut positions.rose_y,
        7 => &mut positions.warmth,
        _ => &mut positions.tint,
    }
}

/// The ends of a control's travel, as [`MoodPositions::clamped`] bounds it.
fn travel(index: usize) -> [f32; 2] {
    [f32::MIN, f32::MAX].map(|far| {
        let mut positions = MoodPositions::default();
        *axis(&mut positions, index) = far;
        *axis(&mut positions.clamped(), index)
    })
}

/// Rounds of the controls before the search rests where it is.
const SWEEPS: usize = 16;
/// Golden-section narrowings of a control's travel: down to one unit.
const NARROWINGS: usize = 13;
/// Halvings of a white balance control's travel: down to one Kelvin.
const HALVINGS: usize = 24;

/// How a candidate fares: `jump` is how far past their travel it takes the
/// levers that do not come back to the photo's (zero admits it), `own` how
/// much edit it leaves to the photo.
#[derive(Clone, Copy)]
struct Fit {
    jump: f32,
    own: f32,
}

impl Fit {
    fn beats(self, other: Self) -> bool {
        self.jump < other.jump || (self.jump <= other.jump && self.own < other.own)
    }
}

/// A lever the controls write, on this photo.
struct Lever {
    spec: SliderSpec,
    /// Where the photo has it, and the fresh photo.
    at: f32,
    fresh: f32,
    /// The most the controls give it at an end of their travel.
    reach: f32,
}

impl Lever {
    /// The lever without the `given` of the Mood. On its stop the Mood may
    /// have pushed past it: the lever then started anywhere up to there, and
    /// is read nearest the fresh photo.
    fn before(&self, given: f32) -> f32 {
        let plain = self.at - given;
        if self.at <= self.spec.min && given < 0.0 {
            self.fresh.clamp(self.spec.min, plain)
        } else if self.at >= self.spec.max && given > 0.0 {
            self.fresh.clamp(plain, self.spec.max)
        } else {
            plain
        }
    }

    /// Whether the lever of `photo`, the `given` taken away and put back,
    /// reads the same again. `photo` comes back as it was.
    fn lands(&self, photo: &mut DevelopSettings, given: f32) -> bool {
        let spec = &self.spec;
        (spec.setter)(photo, (self.at - given).clamp(spec.min, spec.max));
        let back = ((spec.getter)(photo) + given).clamp(spec.min, spec.max);
        (spec.setter)(photo, back);
        let landed = (spec.getter)(photo);
        (spec.setter)(photo, self.at);
        landed == self.at
    }
}

fn wheels(develop: &DevelopSettings) -> [[f32; 2]; 4] {
    let mut develop = develop.clone();
    ZONES.map(|zone| {
        levers::grading(&mut develop, zone).map_or([0.0; 2], |g| levers::grading_point(g))
    })
}

struct Reading<'a> {
    photo: &'a DevelopSettings,
    /// The photo left As Shot: what a white balance shift starts from.
    as_shot_photo: DevelopSettings,
    /// A copy of the photo to try a lever on.
    trial: RefCell<DevelopSettings>,
    facts: Option<&'a MoodFacts>,
    as_shot: Option<[f32; 2]>,
    monochrome: bool,
    levers: Vec<Lever>,
}

impl<'a> Reading<'a> {
    fn of(
        photo: &'a DevelopSettings,
        fresh: &DevelopSettings,
        facts: Option<&'a MoodFacts>,
        as_shot: Option<[f32; 2]>,
    ) -> Self {
        let mut reading = Self {
            photo,
            as_shot_photo: DevelopSettings {
                temperature: 0,
                tint: 0,
                ..photo.clone()
            },
            trial: RefCell::new(photo.clone()),
            facts,
            as_shot,
            monochrome: photo.convert_to_grayscale && !fresh.convert_to_grayscale,
            levers: Vec::new(),
        };
        // Each end and just inside it: an end stop may be a switch (Color's
        // is B&W), which writes its own lever and none of the control's.
        let ends = |index: usize| travel(index).map(|end| end * (1.0 - f32::EPSILON));
        let mut far: Vec<MoodPositions> = Vec::new();
        for index in 0..AXES {
            for end in travel(index).into_iter().chain(ends(index)) {
                let mut positions = MoodPositions::default();
                *axis(&mut positions, index) = end;
                far.push(positions);
            }
        }
        for x in ends(ROSE[0]) {
            for y in ends(ROSE[1]) {
                far.push(MoodPositions {
                    rose_x: x,
                    rose_y: y,
                    ..MoodPositions::default()
                });
            }
        }
        let mut most: BTreeMap<&'static str, f32> = BTreeMap::new();
        for positions in &far {
            for (key, amount) in reading.contribution(positions).levers {
                let reach = most.entry(key).or_insert(0.0);
                *reach = reach.max(amount.abs());
            }
        }
        reading.levers = most
            .into_iter()
            .filter_map(|(key, reach)| {
                let spec = *levers::lever(key)?;
                Some(Lever {
                    spec,
                    at: (spec.getter)(photo),
                    fresh: (spec.getter)(fresh),
                    reach,
                })
            })
            .collect();
        reading
    }

    /// The photo as the Mood of `positions` finds it.
    fn base(&self, positions: &MoodPositions) -> &DevelopSettings {
        if positions.warmth != 0.0 || positions.tint != 0.0 {
            &self.as_shot_photo
        } else {
            self.photo
        }
    }

    fn contribution(&self, positions: &MoodPositions) -> recipes::Contribution {
        let base = self.base(positions);
        recipes::contribution(
            positions,
            self.monochrome,
            false,
            self.facts,
            self.as_shot,
            base,
        )
    }

    /// Each lever the controls write, with what `contribution` gives it:
    /// as the recipes say it, and on the step the lever is written in.
    fn given<'b>(
        &'b self,
        contribution: &'b recipes::Contribution,
    ) -> impl Iterator<Item = (&'b Lever, f32, f32)> {
        self.levers.iter().map(|lever| {
            let key = lever.spec.key;
            let given = contribution.levers.get(key).copied().unwrap_or(0.0);
            (lever, given, levers::stepped(key, given))
        })
    }

    fn weigh(&self, positions: &MoodPositions) -> Fit {
        let mut fit = Fit {
            jump: 0.0,
            own: 0.0,
        };
        for (lever, given, stepped) in self.given(&self.contribution(positions)) {
            let spec = &lever.spec;
            let before = lever.before(stepped);
            let outside = (spec.min - before).max(before - spec.max).max(0.0);
            if outside > 0.0 && !lever.lands(&mut self.trial.borrow_mut(), stepped) {
                fit.jump += (outside / (spec.max - spec.min)).powi(2);
            }
            // Off the step: a search needs it to move with the control.
            fit.own += ((lever.before(given) - lever.fresh) / lever.reach).powi(2);
        }
        fit
    }

    /// The Mood of `positions` taken off the photo and put back as a move of
    /// a control does it: where the levers land, and the record it writes.
    fn landed(&self, positions: &MoodPositions) -> (DevelopSettings, BTreeMap<String, f32>) {
        let mut develop = self.base(positions).clone();
        let contribution = self.contribution(positions);
        let mut taken: BTreeMap<String, f32> = self
            .given(&contribution)
            .map(|(lever, _, stepped)| {
                (lever.spec.key.to_string(), lever.at - lever.before(stepped))
            })
            .filter(|(_, taken)| *taken != 0.0)
            .collect();
        for (&zone, point) in &contribution.grading {
            taken.extend(grading_keys(zone).into_iter().zip(*point));
        }
        // A point curve that draws nothing once the Mood is off was the Mood's.
        if develop.tone_curve_settings.use_point_curve && taken.contains_key("curve_black") {
            taken.insert(CURVE_ON.to_string(), 1.0);
        }
        withdraw(&mut develop, &taken);
        let applied = add(&mut develop, &contribution);
        (develop, applied)
    }

    /// Golden-section search of `origin` moved by `from..=to` times `along`,
    /// on whole units: a control moved by less would claim what a lever's
    /// rounding lets through and stand in the way of the others.
    fn search(
        &self,
        origin: MoodPositions,
        along: [f32; AXES],
        from: f32,
        to: f32,
        best: &mut (MoodPositions, Fit),
    ) {
        let mut probe = |step: f32| {
            let mut positions = origin;
            for (index, slope) in along.into_iter().enumerate() {
                let value = axis(&mut positions, index);
                *value = (*value + step * slope).round();
            }
            let positions = positions.clamped();
            let fit = self.weigh(&positions);
            if fit.beats(best.1) {
                *best = (positions, fit);
            }
            fit
        };
        let ratio = (5f32.sqrt() - 1.0) / 2.0;
        let (mut low, mut high) = (from, to);
        probe(low);
        probe(high);
        let mut inner = [high - ratio * (high - low), low + ratio * (high - low)];
        let mut fits = [probe(inner[0]), probe(inner[1])];
        for _ in 0..NARROWINGS {
            if fits[0].beats(fits[1]) {
                high = inner[1];
                inner = [high - ratio * (high - low), inner[0]];
                fits = [probe(inner[0]), fits[0]];
            } else {
                low = inner[0];
                inner = [inner[1], low + ratio * (high - low)];
                fits = [fits[1], probe(inner[1])];
            }
        }
    }

    /// The admitted positions that leave the least to the photo: each control
    /// searched in turn either side of its rest, then all together further the
    /// way the round took them, until a round improves none.
    fn settle(&self, start: MoodPositions) -> MoodPositions {
        let mut best = (start, self.weigh(&start));
        for _ in 0..SWEEPS {
            let before = best;
            for index in ROUND
                .into_iter()
                .filter(|&index| !(self.monochrome && index == COLOR))
            {
                let mut origin = best.0;
                *axis(&mut origin, index) = 0.0;
                let along = std::array::from_fn(|other| f32::from(u8::from(other == index)));
                let [low, high] = travel(index);
                for (from, to) in [(low, 0.0), (0.0, high)] {
                    if from < to {
                        self.search(origin, along, from, to, &mut best);
                    }
                }
            }
            if !best.1.beats(before.1) {
                break;
            }
            let (mut from, mut to) = (before.0, best.0);
            let along: [f32; AXES] =
                std::array::from_fn(|index| *axis(&mut to, index) - *axis(&mut from, index));
            // As far as the first control to reach an end of its travel.
            let room = (0..AXES)
                .filter(|&index| along[index] != 0.0)
                .map(|index| {
                    let end = travel(index)[usize::from(along[index] > 0.0)];
                    (end - *axis(&mut to, index)) / along[index]
                })
                .fold(f32::INFINITY, f32::min);
            if room.is_finite() && room > 0.0 {
                self.search(best.0, along, 0.0, room, &mut best);
            }
        }
        best.0
    }

    /// Where white balance control `index` lands `lever` on the photo's, the
    /// rest of `positions` held: by bisection, the lever following its control
    /// one way. `None` when no position in its travel does.
    fn shift(&self, positions: MoodPositions, index: usize, lever: &str) -> Option<f32> {
        let spec = levers::lever(lever)?;
        let apart = |value: f32| {
            let mut positions = positions;
            // At rest a control writes nothing, not even As Shot: read just off it.
            *axis(&mut positions, index) = if value == 0.0 {
                f32::MIN_POSITIVE
            } else {
                value
            };
            (spec.getter)(&self.landed(&positions).0) - (spec.getter)(self.photo)
        };
        let [mut low, mut high] = travel(index);
        let rising = apart(low) < apart(high);
        for _ in 0..HALVINGS {
            let middle = (low + high) / 2.0;
            let gap = apart(middle);
            if gap == 0.0 {
                return Some(middle);
            }
            if (gap < 0.0) == rising {
                low = middle;
            } else {
                high = middle;
            }
        }
        None
    }

    /// The white balance controls that give the photo's own from As Shot, at
    /// rest when they do not.
    fn white_balance(&self, start: MoodPositions) -> MoodPositions {
        let mut shifted = start;
        for (index, lever) in WHITE_BALANCE {
            match self.shift(shifted, index, lever) {
                Some(value) => *axis(&mut shifted, index) = value,
                None => return start,
            }
        }
        shifted
    }

    /// `positions` with the grading wheels turned to the photo's, when that
    /// is where the wheels then land.
    fn turned(&self, positions: MoodPositions, fresh: &DevelopSettings) -> MoodPositions {
        let (photo, fresh) = (wheels(self.photo), wheels(fresh));
        let [shadows, midtones, highlights, global] =
            std::array::from_fn(|zone| [0, 1].map(|c| photo[zone][c] - fresh[zone][c]));
        let turned = MoodPositions {
            shadows,
            midtones,
            highlights,
            global,
            ..positions
        }
        .clamped();
        let apart = wheels(&self.landed(&turned).0)
            .into_iter()
            .zip(photo)
            .any(|(landed, photo)| landed != photo);
        if apart { positions } else { turned }
    }
}

/// The Mood of `photo`, a develop that carries none: where its controls
/// stand and what they account for on its levers, against `fresh`, the same
/// photo with no edit. Black and white reads as Color at its lower stop, the
/// grading wheels as the wheels they are. A develop the controls account for
/// in nothing comes back neutral.
pub fn estimate(
    photo: &DevelopSettings,
    fresh: &DevelopSettings,
    facts: Option<&MoodFacts>,
    as_shot: Option<[f32; 2]>,
) -> MoodState {
    let reading = Reading::of(photo, fresh, facts, as_shot);
    let mut start = MoodPositions::default();
    if reading.monochrome {
        start.color = -MOOD_KNOB_LIMIT;
    }
    let positions = reading.turned(reading.settle(reading.white_balance(start)), fresh);
    MoodState {
        offset: positions,
        monochrome: reading.monochrome,
        as_shot,
        applied: reading.landed(&positions).1,
        ..MoodState::default()
    }
}
