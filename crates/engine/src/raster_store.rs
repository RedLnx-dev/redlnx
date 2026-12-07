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
// Mask weight rasters never ride inside the RenderSession edit-state
// snapshot: they enter it as immutable content-addressed references
// ([`RasterId`]). Bytes are uploaded once ([`RasterStore::upload`], idempotent
// by content) and live in an `Arc`; a 60 Hz drag re-serializes only the id.
//
// [`RasterStore::snapshot`] resolves bound rasters as a
// `masks_semantic::MaskRasterSource`, so editorial / SAM / depth / brush
// producers all feed the same masks consumer.
//
// Render checkpoints hash the adjustments, which carry no raster bytes: after
// re-binding a raster for an open photo, call `RenderSession::invalidate()`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use redlnx_render::operators::masks_semantic::{
    ImmutableMaskRaster, MaskRasterSource, OwnedMaskRaster, RasterRef, SemanticMaskKind,
};
use redlnx_render::retouch_fills::RetouchFills;
use serde::{Deserialize, Serialize};

/// Immutable, content-addressed handle to one uploaded raster: the blake3 hex
/// of (width, height, weights). Equal content ⇒ equal id: re-uploading is a
/// no-op and a snapshot referencing it never dangles or mutates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RasterId(String);

impl RasterId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One uploaded weight raster: `width x height` soft weights in 0..1,
/// row-major. Immutable by construction (only ever handed out behind `Arc`).
#[derive(Debug, PartialEq)]
pub struct RasterEntry {
    pub width: u32,
    pub height: u32,
    pub weights: Vec<f32>,
}

/// Why a required exact selection resolves to nothing. A binding whose
/// geometry stopped matching is held, so returning to that geometry restores
/// it without reloading the asset.
#[derive(Clone)]
struct UnavailableMask {
    reason: String,
    held: Option<(RasterId, String)>,
}

/// Content-addressed, upload-once store of mask weight rasters plus the
/// binding table the render seam resolves through (mask id → raster, semantic
/// kind → raster). One store per manual-edit session (per-photo cache).
#[derive(Default)]
pub struct RasterStore {
    pub(crate) depth_producer_gate: std::sync::Mutex<()>,
    entries: RwLock<HashMap<RasterId, Arc<RasterEntry>>>,
    by_mask_id: RwLock<HashMap<String, RasterId>>,
    by_kind: RwLock<HashMap<SemanticMaskKind, RasterId>>,
    required_exact_ids: RwLock<HashSet<String>>,
    kind_geometry: RwLock<HashMap<SemanticMaskKind, String>>,
    mask_geometry: RwLock<HashMap<String, String>>,
    unavailable: RwLock<HashMap<String, UnavailableMask>>,
    /// Who drew each raster that says so, keyed by its content address: a
    /// rebind or a copy between stores cannot relabel the pixels.
    producers: RwLock<HashMap<RasterId, String>>,
    /// Real insertions only; a content-address hit does not count. A drag must
    /// keep it at ≤1 per stroke.
    uploads: std::sync::atomic::AtomicU64,
    /// The photo's Remove fills, handed to the render with the rasters.
    retouch_fills: RwLock<Option<RetouchFills>>,
}

impl RasterStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_retouch_fills(&self, fills: Option<RetouchFills>) {
        *self.retouch_fills.write().expect("retouch fills poisoned") = fills;
    }

    pub fn retouch_fills(&self) -> Option<RetouchFills> {
        self.retouch_fills
            .read()
            .expect("retouch fills poisoned")
            .clone()
    }

    /// Register raster content and get its immutable reference. Idempotent:
    /// the same content returns the same [`RasterId`] without storing twice.
    pub fn upload(&self, width: u32, height: u32, weights: Vec<f32>) -> RasterId {
        debug_assert_eq!(
            weights.len(),
            (width as usize) * (height as usize),
            "raster weights must match width*height"
        );
        let id = RasterId(content_hash(width, height, &weights));
        let mut entries = self.entries.write().expect("raster entries poisoned");
        entries.entry(id.clone()).or_insert_with(|| {
            self.uploads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Arc::new(RasterEntry {
                width,
                height,
                weights,
            })
        });
        id
    }

    /// Publish an already uploaded immutable raster without copying its weights.
    pub fn import_raster(&self, id: RasterId, entry: Arc<RasterEntry>) {
        self.entries
            .write()
            .expect("raster entries poisoned")
            .entry(id)
            .or_insert_with(|| {
                self.uploads
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                entry
            });
    }

    /// Record the producer identity that drew `id`.
    pub fn set_producer(&self, id: &RasterId, producer: &str) {
        self.producers
            .write()
            .expect("raster producers poisoned")
            .insert(id.clone(), producer.to_owned());
    }

    pub fn producer(&self, id: &RasterId) -> Option<String> {
        self.producers
            .read()
            .expect("raster producers poisoned")
            .get(id)
            .cloned()
    }

    pub fn kind_geometry_key(&self, kind: SemanticMaskKind) -> Option<String> {
        self.kind_geometry
            .read()
            .expect("kind geometry poisoned")
            .get(&kind)
            .cloned()
    }

    pub fn mask_geometry_key(&self, mask_id: &str) -> Option<String> {
        self.mask_geometry
            .read()
            .expect("mask geometry poisoned")
            .get(mask_id)
            .cloned()
    }

    pub fn bind_kind_with_geometry(
        &self,
        kind: SemanticMaskKind,
        id: RasterId,
        geometry_key: &str,
    ) {
        self.bind_kind(kind, id);
        self.kind_geometry
            .write()
            .expect("kind geometry poisoned")
            .insert(kind, geometry_key.to_owned());
    }

    pub fn bind_mask_with_geometry(&self, mask_id: &str, id: RasterId, geometry_key: &str) {
        self.bind_mask(mask_id, id);
        self.mask_geometry
            .write()
            .expect("mask geometry poisoned")
            .insert(mask_id.to_owned(), geometry_key.to_owned());
    }

    pub fn unbind_kind(&self, kind: SemanticMaskKind) {
        self.by_kind
            .write()
            .expect("kind bindings poisoned")
            .remove(&kind);
        self.kind_geometry
            .write()
            .expect("kind geometry poisoned")
            .remove(&kind);
    }

    pub fn unbind_mask(&self, mask_id: &str) {
        self.by_mask_id
            .write()
            .expect("mask bindings poisoned")
            .remove(mask_id);
        self.mask_geometry
            .write()
            .expect("mask geometry poisoned")
            .remove(mask_id);
        self.required_exact_ids
            .write()
            .expect("exact mask requirements poisoned")
            .remove(mask_id);
        self.unavailable
            .write()
            .expect("unavailable masks poisoned")
            .remove(mask_id);
    }

    /// Keep `mask_id` required but unresolved, so the render applies nothing
    /// for it instead of another map. A geometry-bound binding is held.
    pub fn mark_mask_unavailable(&self, mask_id: &str, reason: impl Into<String>) {
        let bound = self
            .by_mask_id
            .write()
            .expect("mask bindings poisoned")
            .remove(mask_id);
        let geometry = self
            .mask_geometry
            .write()
            .expect("mask geometry poisoned")
            .remove(mask_id);
        self.require_exact_mask(mask_id);
        let mut unavailable = self
            .unavailable
            .write()
            .expect("unavailable masks poisoned");
        let held = bound
            .zip(geometry)
            .or_else(|| unavailable.get(mask_id).and_then(|mask| mask.held.clone()));
        unavailable.insert(
            mask_id.to_owned(),
            UnavailableMask {
                reason: reason.into(),
                held,
            },
        );
    }

    pub fn unavailable_mask_reason(&self, mask_id: &str) -> Option<String> {
        self.unavailable
            .read()
            .expect("unavailable masks poisoned")
            .get(mask_id)
            .map(|mask| mask.reason.clone())
    }

    /// The binding held for an unavailable selection and its geometry.
    pub fn held_mask_entry(&self, mask_id: &str) -> Option<(RasterId, Arc<RasterEntry>, String)> {
        let (id, geometry) = self
            .unavailable
            .read()
            .expect("unavailable masks poisoned")
            .get(mask_id)?
            .held
            .clone()?;
        let entry = self.get(&id)?;
        Some((id, entry, geometry))
    }

    /// Rebind a held selection once the session is back on its geometry.
    pub fn restore_held_mask(&self, mask_id: &str, geometry_key: &str) -> bool {
        let mut unavailable = self
            .unavailable
            .write()
            .expect("unavailable masks poisoned");
        let Some((id, geometry)) = unavailable
            .get(mask_id)
            .and_then(|mask| mask.held.clone())
            .filter(|(_, geometry)| geometry == geometry_key)
        else {
            return false;
        };
        unavailable.remove(mask_id);
        drop(unavailable);
        self.by_mask_id
            .write()
            .expect("mask bindings poisoned")
            .insert(mask_id.to_owned(), id);
        self.mask_geometry
            .write()
            .expect("mask geometry poisoned")
            .insert(mask_id.to_owned(), geometry);
        true
    }

    /// The shared, immutable entry for `id` (an `Arc` clone, no byte copy).
    pub fn get(&self, id: &RasterId) -> Option<Arc<RasterEntry>> {
        self.entries
            .read()
            .expect("raster entries poisoned")
            .get(id)
            .cloned()
    }

    /// Resolve an exact-id binding with its immutable raster entry.
    pub fn bound_mask_entry(&self, mask_id: &str) -> Option<(RasterId, Arc<RasterEntry>)> {
        let id = self
            .by_mask_id
            .read()
            .expect("mask bindings poisoned")
            .get(mask_id)
            .cloned()?;
        Some((id.clone(), self.get(&id)?))
    }

    /// Bind an uploaded raster to one mask id (a refined selection — wins
    /// over the kind binding at resolve time).
    pub fn bind_mask(&self, mask_id: &str, id: RasterId) {
        self.unavailable
            .write()
            .expect("unavailable masks poisoned")
            .remove(mask_id);
        self.mask_geometry
            .write()
            .expect("mask geometry poisoned")
            .remove(mask_id);
        self.by_mask_id
            .write()
            .expect("mask bindings poisoned")
            .insert(mask_id.to_string(), id);
    }

    /// A persisted click selection must resolve only its own raster. Keep the
    /// requirement even when its asset cannot be loaded, so a later editorial
    /// Subject binding cannot silently change the selected pixels.
    pub fn require_exact_mask(&self, mask_id: &str) {
        self.required_exact_ids
            .write()
            .expect("exact mask requirements poisoned")
            .insert(mask_id.to_string());
    }

    pub fn missing_required_masks(&self) -> Vec<String> {
        let bindings = self.by_mask_id.read().expect("mask bindings poisoned");
        self.required_exact_ids
            .read()
            .expect("exact mask requirements poisoned")
            .iter()
            .filter(|id| !bindings.contains_key(*id))
            .cloned()
            .collect()
    }

    /// Every exact-id binding, as `(mask id, raster id)`. The save path reads
    /// this to learn which exact click and depth-reference bindings the edit
    /// uses. Per-kind semantic layers are listed separately by `kind_binding`.
    /// Order is unspecified — the caller joins against its own mask list.
    pub fn mask_bindings(&self) -> Vec<(String, RasterId)> {
        self.by_mask_id
            .read()
            .expect("mask bindings poisoned")
            .iter()
            .map(|(mask_id, id)| (mask_id.clone(), id.clone()))
            .collect()
    }

    pub fn kind_binding(&self, kind: SemanticMaskKind) -> Option<(RasterId, Arc<RasterEntry>)> {
        let id = self
            .by_kind
            .read()
            .expect("kind bindings poisoned")
            .get(&kind)
            .cloned()?;
        Some((id.clone(), self.get(&id)?))
    }

    /// Bind an uploaded raster to a semantic kind (the per-photo editorial
    /// batch layer every mask of that family falls back to).
    pub fn bind_kind(&self, kind: SemanticMaskKind, id: RasterId) {
        self.kind_geometry
            .write()
            .expect("kind geometry poisoned")
            .remove(&kind);
        self.by_kind
            .write()
            .expect("kind bindings poisoned")
            .insert(kind, id);
    }

    /// Real insertions so far (content-address hits excluded).
    pub fn upload_count(&self) -> u64 {
        self.uploads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Immutable resolve-time view for one render: `Arc` clones of the bound
    /// rasters, cheap per frame, read as the `MaskRasterSource` behind
    /// `masks::apply_with_rasters`.
    pub fn snapshot(&self) -> RasterSnapshot {
        let entries = self.entries.read().expect("raster entries poisoned");
        let resolve = |id: &RasterId| Some((id.clone(), entries.get(id)?.clone()));
        RasterSnapshot {
            by_mask_id: self
                .by_mask_id
                .read()
                .expect("mask bindings poisoned")
                .iter()
                .filter_map(|(mask_id, id)| Some((mask_id.clone(), resolve(id)?)))
                .collect(),
            by_kind: self
                .by_kind
                .read()
                .expect("kind bindings poisoned")
                .iter()
                .filter_map(|(kind, id)| Some((*kind, resolve(id)?)))
                .collect(),
            required_exact_ids: self
                .required_exact_ids
                .read()
                .expect("exact mask requirements poisoned")
                .clone(),
            retouch_fills: self.retouch_fills(),
        }
    }
}

/// Point-in-time resolve view: owns `Arc`s to the bound rasters, hands out
/// borrowed [`RasterRef`]s to the render seam. Mask-id binding wins over the
/// kind fallback (the source contract documented on `MaskRasterSource`).
pub struct RasterSnapshot {
    by_mask_id: HashMap<String, (RasterId, Arc<RasterEntry>)>,
    by_kind: HashMap<SemanticMaskKind, (RasterId, Arc<RasterEntry>)>,
    required_exact_ids: HashSet<String>,
    retouch_fills: Option<RetouchFills>,
}

impl ImmutableMaskRaster for RasterEntry {
    fn view(&self) -> RasterRef<'_> {
        RasterRef {
            width: self.width,
            height: self.height,
            weights: &self.weights,
        }
    }
}

impl MaskRasterSource for RasterSnapshot {
    fn requires_exact_id(&self, mask_id: &str) -> bool {
        self.required_exact_ids.contains(mask_id)
    }

    fn owned_raster(&self, mask_id: &str, kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
        let (id, entry) = self.resolve(mask_id, kind)?;
        Some(OwnedMaskRaster {
            content_id: id.as_str().to_owned(),
            data: entry.clone(),
        })
    }

    fn kind_raster(&self, kind: SemanticMaskKind) -> Option<OwnedMaskRaster> {
        let (id, entry) = self.by_kind.get(&kind)?;
        Some(OwnedMaskRaster {
            content_id: id.as_str().to_owned(),
            data: entry.clone(),
        })
    }

    fn raster(&self, mask_id: &str, kind: SemanticMaskKind) -> Option<RasterRef<'_>> {
        let (_, entry) = self.resolve(mask_id, kind)?;
        Some(RasterRef {
            width: entry.width,
            height: entry.height,
            weights: &entry.weights,
        })
    }

    fn retouch_fills(&self) -> Option<&RetouchFills> {
        self.retouch_fills.as_ref()
    }
}

impl RasterSnapshot {
    fn resolve(
        &self,
        mask_id: &str,
        kind: SemanticMaskKind,
    ) -> Option<&(RasterId, Arc<RasterEntry>)> {
        self.by_mask_id.get(mask_id).or_else(|| {
            (!self.required_exact_ids.contains(mask_id))
                .then(|| self.by_kind.get(&kind))
                .flatten()
        })
    }
}

/// blake3 of (width, height, weight bits), streamed in blocks so a
/// megapixel raster hashes without a full byte-buffer copy.
fn content_hash(width: u32, height: u32, weights: &[f32]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&width.to_le_bytes());
    hasher.update(&height.to_le_bytes());
    let mut block = Vec::with_capacity(4 * 16 * 1024);
    for chunk in weights.chunks(16 * 1024) {
        block.clear();
        for weight in chunk {
            block.extend_from_slice(&weight.to_le_bytes());
        }
        hasher.update(&block);
    }
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
#[path = "raster_store_tests.rs"]
mod tests;
