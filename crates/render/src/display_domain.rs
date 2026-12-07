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
// The colour space the display-linear buffer is in at the display-referred
// seam, and the limit gamut the CAM Output Transform closes on.
//
// Two producers share the seam: the RAW tail, whose Output Transform can close
// on any output profile, and the non-raw path, which is always sRGB. Nothing in
// the buffer says which, so [`DisplayLinearDomain`] carries it; an enum, since
// a wrong bool remaps twice or not at all, both silent colour bugs.
//
// Post-develop LUTs declare `colorspace: srgb`, so a render with one engaged
// closes on sRGB, applies the look, then remaps to the requested container.
// That render is not wide-gamut-preserved.

use crate::PostLut;
use crate::color::OutputProfile;

/// The colour space of a display-linear `[0, 1]` buffer at the seam.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayLinearDomain {
    /// Already in this profile's primaries: the seam applies curves and looks
    /// and remaps nothing.
    Output(OutputProfile),
    /// Display-linear sRGB that still owes the requested profile a primary
    /// remap: always for non-raw, and for a RAW render pinned to sRGB by a look
    /// LUT.
    SrgbCompatibility,
}

/// What the display-referred seam owes the encoder once the curves and the
/// looks have run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeamRemap {
    /// The buffer is already in the requested primaries.
    Nothing,
    /// sRGB pixels into a wider (or equal) container.
    SrgbToOutput,
    /// Buffer and file profiles differ. Unreachable through
    /// [`DisplayTailTarget::resolve`]: a wiring bug, not converted here so it
    /// stays visible.
    Mismatch { carried: OutputProfile },
}

impl DisplayLinearDomain {
    pub fn remap_for(self, requested: OutputProfile) -> SeamRemap {
        match self {
            Self::Output(carried) if carried == requested => SeamRemap::Nothing,
            Self::Output(carried) => SeamRemap::Mismatch { carried },
            Self::SrgbCompatibility => SeamRemap::SrgbToOutput,
        }
    }
}

/// The display tail's two decisions: the limit gamut the Output Transform
/// closes on, and what the seam will see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayTailTarget {
    /// Limit gamut of the CAM Output Transform (CPU kernel, GPU shader and the
    /// atomic fallback all take this one).
    pub odt: OutputProfile,
    pub domain: DisplayLinearDomain,
}

impl DisplayTailTarget {
    /// Resolve the RAW tail's target once per render, before the GPU planner,
    /// so device and CPU fallback agree and the compatibility notice fires once.
    pub fn resolve(requested: OutputProfile, post_luts: &[PostLut]) -> Self {
        if requested.is_srgb() || !crate::any_post_lut_engaged(post_luts) {
            return Self {
                odt: requested,
                domain: DisplayLinearDomain::Output(requested),
            };
        }
        tracing::info!(
            target: "redlnx_render::color",
            profile = requested.token(),
            "an sRGB look LUT is engaged: this render closes the Output Transform on sRGB and \
             remaps into the wider container afterwards — its gamut is sRGB, not {}",
            requested.token()
        );
        Self {
            odt: OutputProfile::Srgb,
            domain: DisplayLinearDomain::SrgbCompatibility,
        }
    }
}

#[cfg(test)]
#[path = "display_domain_tests.rs"]
mod tests;
