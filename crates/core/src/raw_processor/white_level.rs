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

//! LibRaw-faithful white-level normalization.
//!
//! `rawler` normalizes the mosaic to 0..1 (`apply_scaling`,
//! `correct_blacklevel_cfa`) with the levels its decoders read. rawler keeps
//! the decode; only the white level is re-based where it diverges from LibRaw.
//!
//! Measured against rawpy / LibRaw 0.22.1, one body per vendor, rawler's
//! effective white/black (post `make_whitelevel`) vs LibRaw's `white_level` /
//! `black_level_per_channel`:
//!
//! | vendor       | rawler white | LibRaw white | black (both) | data max |
//! |--------------|--------------|--------------|--------------|----------|
//! | Canon 6D     | 15179        | 15490        | 2047/2048    | 15603    |
//! | **Sony A7II**| **15360**    | **16383**    | 512          | 16383    |
//! | Nikon D5100  | 15892        | 15846        | 0            | 16384    |
//! | Fuji X-S10   | 16382        | 16383        | 1022         | 16383    |
//!
//! Black matches LibRaw on every vendor, so only white is touched. Sony's
//! ARW2 path (`get_whitelevel`, SR2 tag `0x787f`) uses the declared saturation
//! (15360 at 14 bit) while samples run to the ADC ceiling 16383: the top
//! ~0.4 EV clamps flat and highlight recovery turns orange-pink. LibRaw,
//! rawspeed and darktable use the 14-bit ceiling. Nikon and Fuji agree with
//! LibRaw; Canon's 2% gap is below the demosaic noise floor and LibRaw clips
//! its blooming the same way.
//!
//! The rule is vendor-keyed, as in LibRaw: Nikon 15846 and Canon 15490 sit
//! below their ADC ceilings on purpose, so "lift to the ceiling" would be
//! wrong for them. The white is uniform across channels on every body here.

/// Standard ADC ceilings (`2^bits - 1` for 12 / 14 / 16-bit sensors).
const STANDARD_ADC_CEILINGS: [u32; 3] = [4095, 16383, 65535];

/// Smallest standard ADC ceiling at or above `white`. `None` if `white`
/// exceeds the largest 16-bit ceiling (never, for u16 sensor data).
fn standard_adc_ceiling_at_or_above(white: u32) -> Option<u32> {
    STANDARD_ADC_CEILINGS.into_iter().find(|&c| white <= c)
}

/// Decide a LibRaw-faithful white level for a CFA frame, given rawler's
/// effective (decoded) white. Returns `Some(per_channel_white)` to override,
/// or `None` to keep rawler's value unchanged.
///
/// - `clean_make`: rawler `clean_make` (e.g. `"Sony"`, `"Nikon"`).
/// - `is_cfa`: true for Bayer/X-Trans mosaics; the correction is mosaic-only
///   (3-channel LinearRaw / sRAW are already developed, left untouched).
/// - `rawler_white`: rawler's effective white in RGBE order (length 1 = scalar
///   broadcast, or per-channel).
pub(crate) fn libraw_faithful_white(
    clean_make: &str,
    is_cfa: bool,
    rawler_white: &[u32],
) -> Option<Vec<u32>> {
    if !is_cfa || rawler_white.is_empty() {
        return None;
    }
    match clean_make {
        // Sony ARW: snap to the standard ADC ceiling of the bit depth (14-bit
        // 15360 → 16383; 12-bit ~3840 → 4095), no model list. Lifts only a
        // uniform white strictly below that ceiling, so a genuine per-channel
        // white is never flattened.
        "Sony" => {
            let first = rawler_white[0];
            if rawler_white.iter().any(|&w| w != first) {
                return None;
            }
            let ceiling = standard_adc_ceiling_at_or_above(first)?;
            (ceiling > first).then(|| vec![ceiling; rawler_white.len()])
        }
        // Other vendors match LibRaw within the demosaic noise floor.
        _ => None,
    }
}

#[cfg(test)]
#[path = "white_level_tests.rs"]
mod tests;
