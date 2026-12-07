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
// Identity of a render: a fingerprint of the resolved adjustments and options,
// and whether two paths produced the same output.
//
// For the measurement harnesses: pixels from a hand-assembled
// `prepare_render` + `encoders::encode` count as product numbers only if they
// match the product entry point (`render_to_file`) on the same inputs;
// otherwise a forgotten option reads as a fidelity result.
//
// TIFF16 is lossless, so "same" means bit-exact decoded samples, identical
// dimensions and an identical embedded profile. Callers refuse formats that
// cannot promise that.

use std::path::Path;

use redlnx_common::DevelopSettings;
use serde::Serialize;

use crate::{RenderError, RenderOptions, Result};

/// FNV-1a over bytes, rendered as `fnv1a64:<16 hex>`. The crate's single copy,
/// so two harnesses cannot fingerprint the same bytes differently.
pub struct Fnv1a64(u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    pub fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    pub fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    pub fn finish(self) -> String {
        format!("fnv1a64:{:016x}", self.0)
    }

    pub fn of(bytes: &[u8]) -> String {
        let mut hash = Self::new();
        hash.update(bytes);
        hash.finish()
    }
}

/// Fingerprint of everything a render was asked to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenderIdentity {
    pub adjustments_hash: String,
    pub options_hash: String,
}

/// Fold both inputs through `Debug`, which covers every field by construction.
/// Blind spots: `mask_rasters` prints opaquely, and float formatting means equal
/// fingerprints imply equal values, not the reverse.
pub fn render_identity(adjustments: &DevelopSettings, options: &RenderOptions) -> RenderIdentity {
    RenderIdentity {
        adjustments_hash: Fnv1a64::of(format!("{:?}", adjustments.render_view()).as_bytes()),
        options_hash: Fnv1a64::of(format!("{options:?}").as_bytes()),
    }
}

/// A decoded TIFF16, reduced to what parity is defined over.
pub struct Tiff16Samples {
    pub width: u32,
    pub height: u32,
    /// Embedded ICC (tag 34675). `None` for sRGB, which ships untagged under
    /// the no-ICC-for-sRGB convention the TIFF encoder documents.
    pub icc_profile: Option<Vec<u8>>,
    pub samples: Vec<u16>,
}

pub fn decode_tiff16(path: &Path) -> Result<Tiff16Samples> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    use tiff::tags::Tag;

    let file = std::fs::File::open(path)?;
    let mut decoder = Decoder::new(file)
        .map_err(|error| RenderError::Encode(format!("tiff16 decode {path:?}: {error}")))?
        .with_limits(Limits::unlimited());
    let (width, height) = decoder
        .dimensions()
        .map_err(|error| RenderError::Encode(format!("tiff16 dimensions {path:?}: {error}")))?;
    let icc_profile = decoder.get_tag_u8_vec(Tag::IccProfile).ok();
    match decoder
        .read_image()
        .map_err(|error| RenderError::Encode(format!("tiff16 read {path:?}: {error}")))?
    {
        DecodingResult::U16(samples) => Ok(Tiff16Samples {
            width,
            height,
            icc_profile,
            samples,
        }),
        _ => Err(RenderError::Encode(format!(
            "tiff16 decode {path:?}: not 16-bit samples"
        ))),
    }
}

/// Whether two deliveries agree, broken down so a red canary says where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OutputParity {
    pub dimensions_match: bool,
    pub icc_profile_match: bool,
    pub pixels_match: bool,
}

impl OutputParity {
    pub fn of(left: &Tiff16Samples, right: &Tiff16Samples) -> Self {
        Self {
            dimensions_match: left.width == right.width && left.height == right.height,
            icc_profile_match: left.icc_profile == right.icc_profile,
            pixels_match: left.samples == right.samples,
        }
    }

    pub fn is_exact(&self) -> bool {
        self.dimensions_match && self.icc_profile_match && self.pixels_match
    }
}
