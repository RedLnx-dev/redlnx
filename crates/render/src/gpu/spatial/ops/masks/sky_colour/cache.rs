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

use super::policy::KEPT;
use crate::gpu::context::ResidentSlot;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Which sky and vegetation rasters a grid was measured for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct StatsKey {
    pub sky: String,
    pub vegetation: String,
}

pub(super) struct Kept {
    pub(super) key: StatsKey,
    pub(super) grid: (u32, u32),
    pub(super) stats: Arc<wgpu::Buffer>,
    pub(super) device: Arc<wgpu::Device>,
}

/// The kept grids, most recent first, in a slot a device pause empties.
static KEPT_STATS: OnceLock<ResidentSlot<Mutex<Vec<Kept>>>> = OnceLock::new();

pub(super) fn with_kept<R>(f: impl FnOnce(&mut Vec<Kept>) -> R) -> Option<R> {
    let slot = KEPT_STATS.get_or_init(ResidentSlot::new);
    let mut f = Some(f);
    let mut run = |kept: &Mutex<Vec<Kept>>| {
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        f.take().expect("kept closure is available")(&mut kept)
    };
    if let Some(result) = slot.map(&mut run) {
        return Some(result);
    }
    if crate::gpu::context::external_compute_paused() {
        return None;
    }
    let _ = slot.replace_or_keep(Mutex::new(Vec::new()), |_, _| true);
    slot.map(run)
}

pub(super) fn kept(
    key: &StatsKey,
    device: &Arc<wgpu::Device>,
) -> Option<((u32, u32), Arc<wgpu::Buffer>)> {
    with_kept(|kept| {
        let index = kept
            .iter()
            .position(|entry| &entry.key == key && Arc::ptr_eq(&entry.device, device))?;
        let entry = kept.remove(index);
        let found = (entry.grid, entry.stats.clone());
        kept.insert(0, entry);
        Some(found)
    })
    .flatten()
}

pub(super) fn keep(entry: Kept) {
    let _ = with_kept(|kept| {
        kept.retain(|kept| kept.key != entry.key || !Arc::ptr_eq(&kept.device, &entry.device));
        kept.insert(0, entry);
        kept.truncate(KEPT);
    });
}
