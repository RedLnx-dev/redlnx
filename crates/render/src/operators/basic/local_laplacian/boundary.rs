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
//! 1px / 2px boundary replication for the gaussian pyramid buffers.
//! Mirrors darktable `ll_fill_boundary1` / `ll_fill_boundary2`.

pub(super) fn fill_boundary1(buf: &mut [f32], width: usize, height: usize) {
    if width == 0 || height == 0 {
        return;
    }

    if width > 1 {
        for y in 1..height.saturating_sub(1) {
            let row = y * width;
            buf[row] = buf[row + 1];
            buf[row + width - 1] = buf[row + width - 2];
        }
    }

    if height > 1 {
        buf.copy_within(width..2 * width, 0);
        let last = (height - 1) * width;
        let prev = (height - 2) * width;
        buf.copy_within(prev..prev + width, last);
    }
}

pub(super) fn fill_boundary2(buf: &mut [f32], width: usize, height: usize) {
    if width == 0 || height == 0 {
        return;
    }

    if width > 1 {
        for y in 1..height.saturating_sub(1) {
            let row = y * width;
            buf[row] = buf[row + 1];
            if width & 1 == 1 {
                buf[row + width - 1] = buf[row + width - 2];
            } else if width > 2 {
                let value = buf[row + width - 3];
                buf[row + width - 2] = value;
                buf[row + width - 1] = value;
            } else {
                buf[row + width - 1] = buf[row];
            }
        }
    }

    if height > 1 {
        buf.copy_within(width..2 * width, 0);
        if height & 1 == 0 && height > 2 {
            let dst = (height - 2) * width;
            let src = (height - 3) * width;
            buf.copy_within(src..src + width, dst);
        }
        let last = (height - 1) * width;
        let prev = (height - 2) * width;
        buf.copy_within(prev..prev + width, last);
    }
}
