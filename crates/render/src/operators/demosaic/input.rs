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

use std::borrow::Cow;

use rayon::prelude::*;
use redlnx_core::RawLinearFrame;

pub(crate) fn active_cfa(frame: &RawLinearFrame) -> Cow<'_, [f32]> {
    let (crop_x, crop_y) = frame.crop_offset();
    let stride = frame.data_width();
    if frame.cpp() == 1 && crop_x == 0 && stride == frame.width {
        let start = crop_y * stride;
        let end = start + frame.width * frame.height;
        if let Some(active) = frame.data().get(start..end) {
            if active
                .par_iter()
                .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            {
                return Cow::Borrowed(active);
            }
            return Cow::Owned(active.par_iter().copied().map(clean).collect());
        }
    }
    // Rows in parallel: a 40 MP sensor took 30 ms serially, on every base.
    let mut active = vec![0.0; frame.width * frame.height];
    if frame.width > 0 {
        active
            .par_chunks_mut(frame.width)
            .enumerate()
            .for_each(|(y, out)| {
                let source_y = crop_y + y;
                let start = (source_y * stride + crop_x) * frame.cpp();
                if frame.cpp() == 1
                    && let Some(row) = frame.data().get(start..start + frame.width)
                {
                    for (value, sample) in out.iter_mut().zip(row) {
                        *value = clean(*sample);
                    }
                } else {
                    for (x, value) in out.iter_mut().enumerate() {
                        *value = frame.raw_value(x, y).unwrap_or(0.0);
                    }
                }
            });
    }
    Cow::Owned(active)
}

#[inline]
fn clean(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
