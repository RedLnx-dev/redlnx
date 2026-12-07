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
// Per-tier derived preview bases of the open develop session: one downscale
// of the session's `preview_base` per render tier (provisional, drag, idle),
// so returning to a tier is a lookup, not a resize.
//
// Pixels only: the caller checks the baked state (HL recon, raw auto CA,
// denoise, demosaic intent) as on the main base, so this map has no cache key
// of its own.
//
// Invariant: every entry is a downscale of the current `preview_base`, so the
// map is cleared wherever that base is replaced or dropped.

use redlnx_render::PreviewBase;
use std::sync::Arc;

use super::tier_cache::{TierCache, TierPixels};

impl TierPixels for Arc<PreviewBase> {
    fn dimensions(&self) -> (u32, u32) {
        (self.image.width, self.image.height)
    }

    fn bytes(&self) -> usize {
        self.image.resident_bytes()
    }
}

pub type DerivedBases = TierCache<Arc<PreviewBase>>;
