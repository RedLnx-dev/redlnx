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
// Per-tier checkpoint slots of the open develop session. Each cache cut keeps
// its latest `(max_dim, params_hash, pixels)` entry for the recently rendered
// tiers. Every checkpoint holds its pixels wherever its cut left them: a
// device-only checkpoint is revocable cache recomputed from its input, and a
// host copy of it exists only where a host consumer asked for one. The
// session budget counts host bytes; device bytes count against the device.
//
// The collection owns residency only. The render path still decides validity,
// and context revision guards insertion against base or raster replacement.

use std::sync::Arc;

use redlnx_render::preview::PreviewCheckpoint;

use super::tier_cache::{TierCache, TierPixels};

pub struct CheckpointSlot {
    pub params_hash: u64,
    pub checkpoint: PreviewCheckpoint,
}

impl TierPixels for CheckpointSlot {
    fn dimensions(&self) -> (u32, u32) {
        self.checkpoint.dimensions()
    }

    fn bytes(&self) -> usize {
        self.checkpoint.host_bytes()
    }
}

pub type CheckpointSlots = TierCache<CheckpointSlot>;

pub struct TonescaleCheckpointSlot {
    pub params_hash: u64,
    /// Host and/or device pixels. With a twin the host side is usually absent:
    /// the display tail reads the twin and a CPU fallback reads it back.
    pub checkpoint: PreviewCheckpoint,
    pub local_curves: Option<Arc<redlnx_render::LocalCurveSelections>>,
    /// The full-canvas regional analysis resolved from this checkpoint, so a
    /// pan of the same canvas does not rerun the EIGF and the chroma map. It
    /// dies with the slot.
    pub analysis: Option<Arc<redlnx_render::pipeline::RegionAnalysis>>,
    #[cfg(feature = "gpu")]
    pub device_twin: Option<redlnx_render::TonescaleDeviceCheckpoint>,
}

impl TierPixels for TonescaleCheckpointSlot {
    fn dimensions(&self) -> (u32, u32) {
        self.checkpoint.dimensions()
    }

    /// Host bytes only: the twin, the mask measures and a device analysis
    /// live on the device.
    fn bytes(&self) -> usize {
        self.checkpoint.host_bytes()
            + self
                .local_curves
                .as_ref()
                .map_or(0, |curves| curves.host_bytes())
            + self
                .analysis
                .as_ref()
                .filter(|analysis| {
                    analysis.producer == redlnx_render::pipeline::AnalysisProducer::Host
                })
                .map_or(0, |analysis| analysis.resident_bytes())
    }
}

pub type TonescaleCheckpointSlots = TierCache<TonescaleCheckpointSlot>;
