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

use redlnx_render::LinearImage;

/// The transfer fields of the `preview render` line on a build without a
/// device: always zero.
#[cfg(not(feature = "gpu"))]
#[derive(Default)]
pub(super) struct TransferTrace {
    pub(super) host_to_device: TransferCount,
    pub(super) device_to_host: TransferCount,
    pub(super) device_to_device: TransferCount,
}

#[cfg(not(feature = "gpu"))]
#[derive(Default)]
pub(super) struct TransferCount {
    pub(super) count: u64,
    pub(super) bytes: u64,
}

/// The owned host pixels of a checkpoint for a CPU fallback: a copy of its
/// host side, or a readback of its device frame when it has none.
pub(super) fn checkpoint_host(
    checkpoint: &redlnx_render::preview::PreviewCheckpoint,
    elapsed_us: &mut u128,
) -> Result<LinearImage, String> {
    let started_at = std::time::Instant::now();
    let image = checkpoint
        .to_host()
        .ok_or("the tonescale checkpoint was revoked before its host fallback")?;
    *elapsed_us += started_at.elapsed().as_micros();
    Ok(image)
}

pub(super) fn timed_clone<T: Clone>(value: &T, elapsed_us: &mut u128) -> T {
    let started_at = std::time::Instant::now();
    let cloned = value.clone();
    *elapsed_us += started_at.elapsed().as_micros();
    cloned
}

pub(super) struct ElapsedTimer<'a> {
    pub(super) started_at: std::time::Instant,
    pub(super) elapsed_us: &'a mut u128,
}

impl<'a> ElapsedTimer<'a> {
    pub(super) fn start(elapsed_us: &'a mut u128) -> Self {
        Self {
            started_at: std::time::Instant::now(),
            elapsed_us,
        }
    }
}

impl Drop for ElapsedTimer<'_> {
    fn drop(&mut self) {
        *self.elapsed_us = self.started_at.elapsed().as_micros();
    }
}
