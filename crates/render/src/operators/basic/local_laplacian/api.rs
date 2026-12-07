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

// SPDX-License-Identifier: GPL-3.0-or-later
//! One-shot convenience entry points layered over `LocalContrastLuma`.

use super::pyramid::choose_last_level;
use super::util::{checked_len, downsampled_size};
use super::{LocalContrastError, LocalContrastLuma, LocalContrastParams, NUM_GAMMA};

/// One-shot helper. Use LocalContrastLuma directly for repeated calls.
pub fn process_luma(
    input: &[f32],
    output: &mut [f32],
    width: usize,
    height: usize,
    params: LocalContrastParams,
) -> Result<(), LocalContrastError> {
    LocalContrastLuma::new().process(input, output, width, height, params)
}

/// Conservative scratch estimate for the configured image/parameters.
pub fn estimated_scratch_bytes(
    width: usize,
    height: usize,
    params: LocalContrastParams,
) -> Result<usize, LocalContrastError> {
    let _ = checked_len(width, height)?;
    if width <= 1 || height <= 1 {
        return Ok(0);
    }

    let params = params.sanitized();
    let (last_level, max_support) = choose_last_level(width, height, params);
    if last_level == 0 {
        return Ok(0);
    }

    let padded_w = width
        .checked_add(max_support)
        .and_then(|v| v.checked_add(max_support))
        .ok_or(LocalContrastError::DimensionsOverflow)?;
    let padded_h = height
        .checked_add(max_support)
        .and_then(|v| v.checked_add(max_support))
        .ok_or(LocalContrastError::DimensionsOverflow)?;

    let mut total_values = 0usize;
    for level in 0..=last_level {
        let w = downsampled_size(padded_w, level);
        let h = downsampled_size(padded_h, level);
        let level_values = checked_len(w, h)?;
        // input pyramid + output pyramid + six remapped gamma pyramids.
        total_values = total_values
            .checked_add(
                level_values
                    .checked_mul(2 + NUM_GAMMA)
                    .ok_or(LocalContrastError::DimensionsOverflow)?,
            )
            .ok_or(LocalContrastError::DimensionsOverflow)?;
    }

    total_values
        .checked_mul(core::mem::size_of::<f32>())
        .ok_or(LocalContrastError::DimensionsOverflow)
}
