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
// Immutable active Bayer codes for models that replace demosaic. The ordinary
// frame remains rawler-normalized; this opt-in plane preserves RawNIND's one
// global black/white transform before rawler clips and scales per CFA site.

use std::sync::Arc;

/// The four RGB 2x2 CFA phases accepted by the RawNIND Bayer model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BayerCfaPattern {
    Rggb,
    Grbg,
    Gbrg,
    Bggr,
}

impl BayerCfaPattern {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rggb => "RGGB",
            Self::Grbg => "GRBG",
            Self::Gbrg => "GBRG",
            Self::Bggr => "BGGR",
        }
    }

    /// Active-coordinate parity at which the red site occurs.
    pub fn red_offset(self) -> (usize, usize) {
        match self {
            Self::Rggb => (0, 0),
            Self::Grbg => (1, 0),
            Self::Gbrg => (0, 1),
            Self::Bggr => (1, 1),
        }
    }

    pub(crate) fn from_cfa(cfa: &rawler::CFA) -> Option<Self> {
        if cfa.width != 2 || cfa.height != 2 || !cfa.is_rgb() {
            return None;
        }
        let pattern = (0..2)
            .flat_map(|y| (0..2).map(move |x| cfa_colour(cfa.color_at(y, x))))
            .collect::<String>();
        match pattern.as_str() {
            "RGGB" => Some(Self::Rggb),
            "GRBG" => Some(Self::Grbg),
            "GBRG" => Some(Self::Gbrg),
            "BGGR" => Some(Self::Bggr),
            _ => None,
        }
    }
}

fn cfa_colour(index: usize) -> char {
    match index {
        0 => 'R',
        1 => 'G',
        2 => 'B',
        _ => '?',
    }
}

/// Numeric provenance retained beside the normalized active plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BayerSourceProvenance {
    pub black_level_0: f32,
    pub white_level_global: f32,
    pub source_data_width: usize,
    pub active_crop_x: usize,
    pub active_crop_y: usize,
}

/// Contiguous active Bayer plane prepared for RawNIND, shared cheaply by clone.
#[derive(Clone, Debug)]
pub struct BayerModelSource {
    width: usize,
    height: usize,
    cfa: BayerCfaPattern,
    samples: Arc<[f32]>,
    provenance: BayerSourceProvenance,
}

impl BayerModelSource {
    pub(crate) fn from_raw_image(
        raw: &rawler::RawImage,
        width: usize,
        height: usize,
        crop_x: usize,
        crop_y: usize,
        cfa: &rawler::CFA,
    ) -> Result<Option<Self>, String> {
        let Some(cfa) = BayerCfaPattern::from_cfa(cfa) else {
            return Ok(None);
        };
        if raw.cpp != 1 {
            return Ok(None);
        }
        let black_level_0 = raw
            .blacklevel
            .as_vec()
            .first()
            .copied()
            .ok_or_else(|| "Bayer model source has no black level".to_string())?;
        let white_level_global = raw
            .whitelevel
            .0
            .iter()
            .copied()
            .max()
            .map(|value| value as f32)
            .ok_or_else(|| "Bayer model source has no white level".to_string())?;
        let range = white_level_global - black_level_0;
        if !black_level_0.is_finite() || !white_level_global.is_finite() || range <= 0.0 {
            return Err(format!(
                "invalid RawNIND black/white points: {black_level_0}/{white_level_global}"
            ));
        }

        let raw_samples = raw.data.as_f32();
        let expected = width
            .checked_mul(height)
            .ok_or_else(|| "Bayer model source dimensions overflow".to_string())?;
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(expected)
            .map_err(|error| format!("reserve Bayer model source: {error}"))?;
        for y in 0..height {
            let start = (crop_y + y)
                .checked_mul(raw.width)
                .and_then(|offset| offset.checked_add(crop_x))
                .ok_or_else(|| "Bayer model source row offset overflow".to_string())?;
            let row = raw_samples
                .get(start..start.saturating_add(width))
                .ok_or_else(|| "Bayer model source crop exceeds decoded storage".to_string())?;
            for &code in row {
                if !code.is_finite() {
                    return Err("Bayer model source contains a non-finite RAW code".to_string());
                }
                samples.push(normalize_rawnind_sample(code, black_level_0, range));
            }
        }

        Ok(Some(Self {
            width,
            height,
            cfa,
            samples: samples.into(),
            provenance: BayerSourceProvenance {
                black_level_0,
                white_level_global,
                source_data_width: raw.width,
                active_crop_x: crop_x,
                active_crop_y: crop_y,
            },
        }))
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn cfa(&self) -> BayerCfaPattern {
        self.cfa
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples
    }

    pub fn provenance(&self) -> BayerSourceProvenance {
        self.provenance
    }

    pub fn resident_bytes(&self) -> usize {
        self.samples
            .len()
            .saturating_mul(std::mem::size_of::<f32>())
    }

    pub fn from_normalized_for_test(
        width: usize,
        height: usize,
        cfa: BayerCfaPattern,
        samples: Vec<f32>,
    ) -> Self {
        assert_eq!(samples.len(), width * height);
        Self {
            width,
            height,
            cfa,
            samples: samples.into(),
            provenance: BayerSourceProvenance {
                black_level_0: 0.0,
                white_level_global: 1.0,
                source_data_width: width,
                active_crop_x: 0,
                active_crop_y: 0,
            },
        }
    }
}

#[inline]
fn normalize_rawnind_sample(code: f32, black_level_0: f32, range: f32) -> f32 {
    // Keep the two FP32 operations in the order used by raw.py.
    let mut value = code;
    value -= black_level_0;
    value /= range;
    value
}

/// Opt-in decode products; default decoding deliberately requests none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawDecodeOptions {
    pub bayer_model_source: bool,
}
