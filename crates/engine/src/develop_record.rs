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

//! The develop's record of machine writes, stamped and read lever by lever.
//! A writer stamps once, when it writes; a reader (the batch plan's anchors,
//! training) compares when it runs. Nothing here is on the slider path or in
//! the save.

use std::collections::BTreeMap;

use redlnx_common::{ColourSets, DevelopSettings, Writer};

use crate::adaptive_model::provenance::SLIDER_HASH_QUANTUM;
use crate::adaptive_model::{SLIDER_SPECS, SliderSpec};
use crate::mood::levers;

/// Training weight of a lever left where its writer put it, against 1 for a
/// lever the photographer set. Provisional: not measured yet. The white's
/// offset from the automatic point leaves an accepted white out instead.
pub const ACCEPTED_LEVER_WEIGHT: f32 = 0.25;

/// The name [`stamp`] asks its writer for the Perceptual and Colorist sets by.
const COLOUR: &str = "colour";

fn colour(adjustments: &DevelopSettings) -> ColourSets {
    (adjustments.hsl_perceptual, adjustments.colorist)
}

/// Records as `by`'s the levers `wrote` names, at the values they stand on.
pub fn stamp(adjustments: &mut DevelopSettings, by: Writer, wrote: impl Fn(&str) -> bool) {
    let levers: BTreeMap<String, f32> = levers::all()
        .filter(|spec| wrote(spec.key))
        .map(|spec| (spec.key.to_string(), (spec.getter)(adjustments)))
        .collect();
    let colour = wrote(COLOUR).then(|| colour(adjustments));
    let record = adjustments.record.get_or_insert_default();
    record.write(by, levers, colour);
}

/// [`stamp`] on the levers `by` moved from `before`; none moved, none recorded.
pub fn stamp_moved(before: &DevelopSettings, after: &mut DevelopSettings, by: Writer) {
    let moved: Vec<&str> = levers::all()
        .filter(|spec| !same(spec.key, (spec.getter)(before), (spec.getter)(after)))
        .map(|spec| spec.key)
        .chain((colour(before) != colour(after)).then_some(COLOUR))
        .collect();
    if !moved.is_empty() {
        stamp(after, by, |key| moved.contains(&key));
    }
}

/// `key` stands in `after` off the value it has in `before`, at the step the
/// record compares at.
pub(crate) fn moved(key: &str, before: &DevelopSettings, after: &DevelopSettings) -> bool {
    levers::lever(key).is_some_and(|spec| !same(key, (spec.getter)(before), (spec.getter)(after)))
}

/// A lever stands where it was written within the step the sidecar keeps it
/// in, so a develop read back from its XMP compares as the one that wrote it.
pub(crate) fn same(key: &str, written: f32, stands: f32) -> bool {
    // Two decimals for the parametric curve and the calibration, one for the
    // sharpening radius, 1/255 on both axes of a point curve as steep as 3.
    let step = match key {
        "sharpen_radius" => 0.1,
        key if key.starts_with("tc_point_y_") => 4.0 / 255.0,
        key if key.starts_with("tc_param_") || key.starts_with("cal_") => 0.01,
        key => levers::xmp_step(key).unwrap_or(0.0),
    };
    (written - stands).abs() <= step * 0.5 + SLIDER_HASH_QUANTUM
}

/// The lever still stands where a writer of the record left it.
pub(crate) fn accepted(adjustments: &DevelopSettings, spec: &SliderSpec) -> bool {
    adjustments
        .record
        .as_ref()
        .and_then(|record| record.lever(spec.key))
        .is_some_and(|written| same(spec.key, written, (spec.getter)(adjustments)))
}

/// What a lever of a training sample weighs beside the sample's own weight.
pub(crate) fn lever_weight(adjustments: &DevelopSettings, spec: &SliderSpec) -> f32 {
    if accepted(adjustments, spec) {
        ACCEPTED_LEVER_WEIGHT
    } else {
        1.0
    }
}

/// The photographer's hand shows on the develop: a lever moved from the value
/// its writer left, a slider no writer wrote away from its default, or the
/// Perceptual and Colorist sets moved ([`colour_moved`]).
pub fn has_user_levers(adjustments: &DevelopSettings) -> bool {
    let untouched = DevelopSettings::default();
    let writes = adjustments.record.as_ref().map_or(&[][..], |r| &r.writes);
    levers::all().enumerate().any(|(index, spec)| {
        let stands = (spec.getter)(adjustments);
        match writes.iter().find_map(|w| w.levers.get(spec.key)) {
            Some(written) => !same(spec.key, *written, stands),
            None => {
                index < SLIDER_SPECS.len()
                    && (stands - (spec.getter)(&untouched)).abs() > SLIDER_HASH_QUANTUM
            }
        }
    }) || colour_moved(adjustments)
}

/// The Perceptual and Colorist sets as the last writer that wrote them left
/// them.
pub(crate) fn written_colour(adjustments: &DevelopSettings) -> Option<ColourSets> {
    adjustments
        .record
        .as_ref()?
        .writes
        .iter()
        .rev()
        .find_map(|w| w.colour)
}

/// The Perceptual and Colorist sets are not as their last writer left them,
/// or not at rest when no writer wrote them.
fn colour_moved(adjustments: &DevelopSettings) -> bool {
    match written_colour(adjustments) {
        Some(left) => left != colour(adjustments),
        None => !adjustments.hsl_perceptual.is_identity() || !adjustments.colorist.is_identity(),
    }
}

/// A writer left the Perceptual and Colorist sets and they still stand so.
pub(crate) fn colour_accepted(adjustments: &DevelopSettings) -> bool {
    written_colour(adjustments).is_some() && !colour_moved(adjustments)
}

/// Writers made the develop and no hand shows on it since.
pub fn is_machine_only(adjustments: &DevelopSettings) -> bool {
    adjustments.record.is_some() && !has_user_levers(adjustments)
}

/// `after` is `before` expressed on other levers (a colour set folded into
/// another): a lever that stood on its writer's value still does, unless the
/// sets folded were moved since, and the levers they land on with them. When
/// every lever the conversion moved stood on its writer's value, the colour
/// the sets now hold is the writers': the record's colour entry follows it.
pub fn carry(before: &DevelopSettings, after: &mut DevelopSettings) {
    if colour_moved(before) {
        return;
    }
    let writers = levers::all()
        .filter(|spec| moved(spec.key, before, after))
        .all(|spec| accepted(before, spec));
    let sets = colour(after);
    let Some(mut record) = after.record.take() else {
        return;
    };
    for (key, written) in record.writes.iter_mut().flat_map(|w| &mut w.levers) {
        if let Some(spec) = levers::lever(key)
            && same(key, *written, (spec.getter)(before))
        {
            *written = (spec.getter)(after);
        }
    }
    if writers && let Some(write) = record.writes.iter_mut().rev().find(|w| w.colour.is_some()) {
        write.colour = Some(sets);
    }
    after.record = Some(record);
}
