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
// Bounded per-tier residency for the open develop session. Preview bases and
// every checkpoint cut share this one storage policy: latest completed tier
// first, at most three distinct tiers, and largest pixel plane first under the
// session residency ceiling.
//
// The cache owns neither validity nor invalidation. Callers retain their
// domain-specific baked-state/hash checks and clear the collection at the
// context boundaries they own.

/// The interactive renderer has three resident tier positions. A native refine
/// can occupy one, so a fourth distinct tier costs the oldest completed entry.
const MAX_TIERS: usize = 3;

pub trait TierPixels {
    /// Pixel dimensions of the resident plane.
    fn dimensions(&self) -> (u32, u32);

    /// Host bytes, counted against the session budget. Device bytes count
    /// against the device: its room releases them (`reclaim_device_caches`).
    fn bytes(&self) -> usize;
}

pub struct TierCache<T> {
    entries: Vec<(u32, T)>,
    /// A tier of a previous source, see [`TierCache::clear_keeping`].
    kept: Option<(u32, T)>,
}

impl<T> Default for TierCache<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            kept: None,
        }
    }
}

impl<T> TierCache<T> {
    pub fn get(&self, max_dim: u32) -> Option<&T> {
        self.entries
            .iter()
            .find(|(dim, _)| *dim == max_dim)
            .map(|(_, resident)| resident)
    }

    pub fn get_mut(&mut self, max_dim: u32) -> Option<&mut T> {
        self.entries
            .iter_mut()
            .find(|(dim, _)| *dim == max_dim)
            .map(|(_, resident)| resident)
    }

    pub fn insert(&mut self, max_dim: u32, resident: T) {
        if self.kept.as_ref().is_some_and(|(dim, _)| *dim == max_dim) {
            self.kept = None;
        }
        self.entries.retain(|(dim, _)| *dim != max_dim);
        self.entries.insert(0, (max_dim, resident));
        self.entries.truncate(MAX_TIERS);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.kept = None;
    }

    /// [`TierCache::clear`] for a new source of `max_dim`, keeping the largest
    /// tier below it that `keep` accepts, the one kept before included. A kept
    /// tier is never a hit ([`TierCache::get`] does not see it): it is read
    /// only through [`TierCache::kept`], as a lower tier stands in for a tier
    /// never developed whole.
    pub fn clear_keeping(&mut self, max_dim: u32, keep: impl Fn(&T) -> bool) {
        let previous = self.kept.take();
        self.kept = self
            .entries
            .drain(..)
            .chain(previous)
            .filter(|(dim, resident)| *dim < max_dim && keep(resident))
            .max_by_key(|(dim, _)| *dim);
    }

    pub fn kept(&self) -> Option<(u32, &T)> {
        self.kept.as_ref().map(|(dim, resident)| (*dim, resident))
    }

    /// Drop the kept tier; `false` when there was none.
    pub fn drop_kept(&mut self) -> bool {
        self.kept.take().is_some()
    }

    pub fn remove(&mut self, max_dim: u32) {
        self.entries.retain(|(dim, _)| *dim != max_dim);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.entries.iter().map(|(dim, resident)| (*dim, resident))
    }
}

impl<T: TierPixels> TierCache<T> {
    pub fn bytes(&self) -> usize {
        self.entries
            .iter()
            .chain(&self.kept)
            .map(|(_, resident)| resident.bytes())
            .sum()
    }

    pub fn smallest(&self) -> Option<&T> {
        self.entries
            .iter()
            .map(|(_, resident)| resident)
            .min_by_key(|resident| long_side(*resident))
    }

    pub fn largest(&self) -> Option<&T> {
        self.entries
            .iter()
            .map(|(_, resident)| resident)
            .max_by_key(|resident| long_side(*resident))
    }

    /// Drop the largest real pixel plane first, maximizing bytes freed per
    /// cache miss even when a small photo never reaches its requested tier.
    pub fn evict_largest(&mut self) -> bool {
        let Some(index) = self
            .entries
            .iter()
            .enumerate()
            .max_by_key(|(_, (_, resident))| long_side(resident))
            .map(|(index, _)| index)
        else {
            return false;
        };
        self.entries.remove(index);
        true
    }
}

fn long_side(resident: &impl TierPixels) -> u32 {
    let (width, height) = resident.dimensions();
    width.max(height)
}
