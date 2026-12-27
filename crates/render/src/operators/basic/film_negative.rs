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
//
// Inversion of a photographed film negative into a scene-linear positive.
//
// The per-channel power law and its default exponents are RawTherapee's Film
// Negative (`rtengine/filmnegativeproc.cc`, copyright 2019 Alberto Romei,
// GPL-3.0-or-later). The clear film as the fulcrum of the densities is
// darktable's negadoctor (`src/iop/negadoctor.c`, copyright 2020-2026
// darktable developers, GPL-3.0-or-later); its paper curve is left out, because
// the output goes on to the scene tone mapping.

use rayon::prelude::*;
use redlnx_common::{DevelopSettings, FilmNegativeSettings, FilmNegativeStock};

use crate::pipeline::LinearImage;

mod scan;
pub use scan::{
    FilmFrame, FilmNegativeScope, FilmReading, detect, frame, measure, measure_film, scope,
};

/// Scene light the white point prints at.
const WHITE: f32 = 1.0;
/// Scene grey, which the midtone sets the place of.
const GREY: f32 = 0.18;
/// Ends of the midtone. Every place between black and white has a curve; these
/// keep its steepness finite.
const GREY_RANGE: std::ops::RangeInclusive<f32> = 0.02..=0.9;
/// The densest film read, in densities of the white point: past it is the film
/// holder or sensor noise.
const DEEPEST: f32 = 2.0;
/// Rec.2020 luminance, the light one silver layer lets through.
const LUMA: [f32; 3] = [0.262_7, 0.678, 0.059_3];

/// The inversion with its settings resolved, as both backends apply it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Kernel {
    /// Per-channel scale to transmission relative to the clear film; of a
    /// silver layer, to the channel's share of its one transmission.
    pub scale: [f32; 3],
    /// Least transmission read.
    pub floor: [f32; 3],
    pub exponent: [f32; 3],
    pub gain: f32,
    /// One silver layer: the three channels read the same transmission, the sum
    /// of their shares.
    pub monochrome: bool,
}

/// The print at the share `u` of the way from black to white, over `WHITE`.
fn print(u: f32, steepness: f32) -> f32 {
    (10.0_f32.powf(steepness * u) - 1.0) / (10.0_f32.powf(steepness) - 1.0)
}

/// Steepness of the curve that prints scene grey at `grey`: the print there
/// falls as the steepness rises, through a straight line at zero.
fn steepness(grey: f32) -> f32 {
    let grey = grey.clamp(*GREY_RANGE.start(), *GREY_RANGE.end());
    let (mut low, mut high) = (-8.0_f32, 8.0_f32);
    for _ in 0..32 {
        let middle = 0.5 * (low + high);
        // Zero, the straight line, has no quotient: one step beside it stands in.
        let middle = if middle == 0.0 { 1e-3 } else { middle };
        if WHITE * print(grey, middle) > GREY {
            low = middle;
        } else {
            high = middle;
        }
    }
    let found = 0.5 * (low + high);
    if found.abs() < 1e-3 { 1e-3 } else { found }
}

/// `None` when the inversion is off or was never measured.
pub(crate) fn resolve(settings: &FilmNegativeSettings) -> Option<Kernel> {
    let measured = |levels: [f32; 3]| levels.iter().all(|v| v.is_normal() && *v > 0.0);
    if !settings.enabled || !measured(settings.base) || !measured(settings.white) {
        return None;
    }
    let monochrome = settings.stock == FilmNegativeStock::BlackAndWhite;
    let white = if monochrome {
        [settings.white[1]; 3]
    } else {
        settings.white
    };
    let steepness = steepness(settings.grey);
    Some(Kernel {
        scale: std::array::from_fn(|c| {
            let share = if monochrome { LUMA[c] } else { 1.0 };
            share / settings.base[c]
        }),
        floor: white.map(|density| 10.0_f32.powf(-DEEPEST * density).max(f32::MIN_POSITIVE)),
        exponent: white.map(|density| steepness / density),
        gain: WHITE / (10.0_f32.powf(steepness) - 1.0),
        monochrome,
    })
}

pub fn is_identity(settings: &FilmNegativeSettings) -> bool {
    resolve(settings).is_none()
}

/// The temperature the camera profile is calibrated at (`0` = as shot). A
/// negative was shot under the light behind the film, which the Temperature of
/// its positive does not name.
pub fn camera_temperature(adj: &DevelopSettings) -> i32 {
    if is_identity(&adj.film_negative) {
        adj.temperature
    } else {
        0
    }
}

impl Kernel {
    pub(crate) fn pixel(&self, px: [f32; 3]) -> [f32; 3] {
        let mut transmission: [f32; 3] = std::array::from_fn(|c| px[c] * self.scale[c]);
        if self.monochrome {
            transmission = [transmission.iter().sum(); 3];
        }
        std::array::from_fn(|c| {
            let light = transmission[c].max(self.floor[c]).powf(-self.exponent[c]);
            (self.gain * (light - 1.0)).max(0.0)
        })
    }
}

pub fn apply(image: &mut LinearImage, settings: &FilmNegativeSettings) {
    if let Some(kernel) = resolve(settings) {
        image
            .pixels
            .par_iter_mut()
            .for_each(|px| *px = kernel.pixel(*px));
    }
}

/// [`apply`] on one colour, for a reader that samples the pre-develop frame.
pub fn positive(rgb: [f32; 3], settings: &FilmNegativeSettings) -> [f32; 3] {
    resolve(settings).map_or(rgb, |kernel| kernel.pixel(rgb))
}
