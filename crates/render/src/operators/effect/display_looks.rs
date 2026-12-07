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
// The pointwise display effects: Bleach bypass, Colorize and Split toning. Each
// is an sRGB-encoded cube applied at the display seam ahead of the user's own
// looks, so the CPU and GPU post-LUT paths carry them alike and the layer
// blend formulas run on the encoded values they were written for.
//
// Colorize: each pixel keeps its HSL lightness `(max + min) / 2` and takes the
// chosen hue and saturation.
// Split toning, a gradient map: shadow tint -> 50% grey -> highlight tint over
// the luminance, in Soft Light. Grey is neutral under
// Soft Light, so midtones stay put and an unsaturated tint does nothing.
// Both layers blend at their opacity through the look weight.

use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

use redlnx_common::{ColorizeSettings, DevelopSettings, SplitToning};

use super::diffusion::unit;
use crate::PostLut;
use crate::color::REC709_LUMA;
use crate::operators::lut3d::{Lut3D, LutEncoding};

/// Both looks are smooth in RGB; 33³ is the cube the post-LUT cache budgets for.
const CUBE_SIZE: usize = 33;

const GREY: [f32; 3] = [0.5; 3];

/// One cube per effect, rebuilt only when its settings change: the GPU keeps a
/// cube resident by its `Arc` address.
static COLORIZE: Mutex<Option<(ColorizeSettings, Arc<Lut3D>)>> = Mutex::new(None);
static SPLIT: Mutex<Option<(SplitToning, Arc<Lut3D>)>> = Mutex::new(None);

/// The effect looks in stacking order: Bleach bypass, Colorize, Split toning.
pub(crate) fn looks(adj: &DevelopSettings) -> Vec<PostLut> {
    [
        super::bleach_bypass::look(&adj.bleach_bypass),
        colorize(&adj.colorize),
        split_toning(&adj.split_toning),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// [`looks`] ahead of `user` looks.
pub(crate) fn prepend<'a>(adj: &DevelopSettings, user: &'a [PostLut]) -> Cow<'a, [PostLut]> {
    let own = looks(adj);
    if own.is_empty() {
        Cow::Borrowed(user)
    } else {
        Cow::Owned(own.into_iter().chain(user.iter().cloned()).collect())
    }
}

pub(crate) fn colorize_is_identity(p: &ColorizeSettings) -> bool {
    !p.enabled || p.strength <= 0.0
}

pub(crate) fn split_toning_is_identity(p: &SplitToning) -> bool {
    !p.enabled
        || p.strength <= 0.0
        || (p.shadows_saturation <= 0.0 && p.highlights_saturation <= 0.0)
}

fn colorize(p: &ColorizeSettings) -> Option<PostLut> {
    (!colorize_is_identity(p)).then(|| PostLut {
        lut: cached(&COLORIZE, *p, || {
            let hue = pure_hue(p.hue);
            let saturation = unit(p.saturation);
            encoded_cube("RedLnx Colorize", |px| {
                // Perceptual Rec.709 luminance keeps tonal separation between
                // bright yellows and deep blues instead of flattening both to 0.5.
                let y = (0..3)
                    .map(|c| px[c] * REC709_LUMA[c])
                    .sum::<f32>()
                    .clamp(0.0, 1.0);
                hsl(hue, saturation, y)
            })
        }),
        weight: unit(p.strength),
    })
}

fn split_toning(p: &SplitToning) -> Option<PostLut> {
    (!split_toning_is_identity(p)).then(|| PostLut {
        lut: cached(&SPLIT, *p, || {
            let shadow = hsl(pure_hue(p.shadows_hue), unit(p.shadows_saturation), 0.5);
            let highlight = hsl(
                pure_hue(p.highlights_hue),
                unit(p.highlights_saturation),
                0.5,
            );
            // Positive balance favours the highlights: the grey stop moves down.
            let grey = 0.5 - 0.45 * (p.balance * 0.01).clamp(-1.0, 1.0);
            encoded_cube("RedLnx Split toning", |px| {
                let y = (0..3).map(|c| px[c] * REC709_LUMA[c]).sum::<f32>();
                let tint = if y < grey {
                    lerp(shadow, GREY, y / grey)
                } else {
                    lerp(GREY, highlight, (y - grey) / (1.0 - grey))
                };
                std::array::from_fn(|c| soft_light(px[c], tint[c]))
            })
        }),
        weight: unit(p.strength),
    })
}

fn cached<K: Copy + PartialEq>(
    slot: &Mutex<Option<(K, Arc<Lut3D>)>>,
    key: K,
    build: impl FnOnce() -> Lut3D,
) -> Arc<Lut3D> {
    let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((held, cube)) = slot.as_ref()
        && *held == key
    {
        return cube.clone();
    }
    let cube = Arc::new(build());
    *slot = Some((key, cube.clone()));
    cube
}

/// A cube authored on sRGB-encoded values; the lattice coordinates are the
/// encoded input.
fn encoded_cube(title: &str, map: impl Fn([f32; 3]) -> [f32; 3]) -> Lut3D {
    let mut lut = Lut3D::identity(CUBE_SIZE);
    lut.encoding = LutEncoding::Srgb;
    lut.title = Some(title.into());
    for px in &mut lut.data {
        *px = map(*px);
    }
    lut
}

/// The fully saturated colour of `hue` (degrees) at HSL lightness 0.5.
fn pure_hue(hue: f32) -> [f32; 3] {
    let h = hue.rem_euclid(360.0) / 60.0;
    [5.0_f32, 3.0, 1.0].map(|n| {
        let k = (n + h) % 6.0;
        1.0 - k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

fn hsl(hue: [f32; 3], saturation: f32, lightness: f32) -> [f32; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    hue.map(|h| lightness + chroma * (h - 0.5))
}

/// Soft Light of `layer` over `base`, both in [0, 1].
fn soft_light(base: f32, layer: f32) -> f32 {
    if layer <= 0.5 {
        2.0 * base * layer + base * base * (1.0 - 2.0 * layer)
    } else {
        2.0 * base * (1.0 - layer) + base.sqrt() * (2.0 * layer - 1.0)
    }
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t)
}
