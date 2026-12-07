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

// SPDX-License-Identifier: AGPL-3.0-only

use super::planes::{resampled_to, within};

/// How near the sky, as a fraction of the sky raster's long side, a person
/// stands in it; there the subject's matte draws the sky's edge on its
/// background side instead of the landscape model.
pub(super) const PEOPLE_REACH: f32 = 0.015;
/// The least subject weight that is part of a person at the sky's edge:
/// hair, not a hill beside it.
pub(super) const PEOPLE_EDGE: f32 = 0.02;
/// How far from the people the light matting found the subject's matte is
/// taken: past it the subject model may have drawn something else.
pub(super) const PEOPLE_SUBJECT_REACH: f32 = 0.02;
/// The subject's weight past which a pixel by the sky is inside the person,
/// beyond the matting band's edge.
pub(super) const SUBJECT_INSIDE: f32 = 0.98;
/// The least fraction of the frame the light matting must cover to be people.
pub const PEOPLE_MIN_COVERAGE: f32 = 0.005;

/// Whether the people the light matting found (`people`, over
/// [`PEOPLE_MIN_COVERAGE`] of the frame) stand within reach of the `sky`.
pub fn people_by_sky(
    sky: &crate::raster_store::RasterEntry,
    people: &crate::raster_store::RasterEntry,
) -> bool {
    let (width, height) = (sky.width as usize, sky.height as usize);
    let people = resampled_to(people, sky.width, sky.height);
    let over_half = people.iter().filter(|weight| **weight > 0.5).count();
    if (over_half as f32) < PEOPLE_MIN_COVERAGE * people.len().max(1) as f32 {
        return false;
    }
    let reach = PEOPLE_REACH * width.max(height) as f32;
    within(&sky.weights, width, height, reach)
        .iter()
        .zip(&people)
        .any(|(near_sky, person)| *near_sky && *person > 0.5)
}

/// The `sky` with the people taken out: a person in front of the sky is
/// never sky, and at the sky's edge the subject's matte (`subject`, taken
/// within reach of the light matting's `people`) draws it, hair included,
/// instead of the landscape model.
pub fn sky_without_people(
    sky: &crate::raster_store::RasterEntry,
    people: &crate::raster_store::RasterEntry,
    subject: &crate::raster_store::RasterEntry,
) -> Vec<f32> {
    let (width, height) = (sky.width as usize, sky.height as usize);
    let reach = PEOPLE_SUBJECT_REACH * width.max(height) as f32;
    let people = resampled_to(people, sky.width, sky.height);
    let subject = resampled_to(subject, sky.width, sky.height);
    let near_people = within(&people, width, height, reach);
    let person: Vec<f32> = (0..width * height)
        .map(|i| if near_people[i] { subject[i] } else { 0.0 })
        .collect();
    let near_sky = within(
        &sky.weights,
        width,
        height,
        PEOPLE_REACH * width.max(height) as f32,
    );
    // On the matte's background side (hair strands, the halo the landscape
    // model left round a head) the matte decides; on its person
    // side (a veil over a shoulder it reads as part clear) the
    // landscape model's sky stays, less the person.
    (0..width * height)
        .map(|i| {
            let p = person[i];
            let landscape = sky.weights[i] * (1.0 - p);
            if near_sky[i] && p > PEOPLE_EDGE && p < 0.5 {
                // No step where p crosses 0.5: the render's rule.
                let t = ((0.5 - p) / (0.5 - PEOPLE_EDGE)).clamp(0.0, 1.0);
                let t = t * t * (3.0 - 2.0 * t);
                landscape + (1.0 - p - landscape) * t
            } else {
                landscape
            }
        })
        .collect()
}
