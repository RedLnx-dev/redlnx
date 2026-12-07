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
// On-disk form of the AI-denoised camera-linear plane: the operator's output,
// not the network tensor, so a hit skips the whole inference leg. Fresh
// inference stays authoritative in memory; persistence runs after frame
// delivery. The versioned codec's difference from fresh f32 is representation
// only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::pipeline::LinearImage;
use redlnx_core::BayerModelSource;

pub use crate::denoise_plane_codec::{DenoisePlaneCodec, JxlDomain, JxlSettings};
use crate::denoise_plane_codec::{DomainMap, EncodedPayload};

const MAGIC: &[u8; 8] = b"RLNRPLN\0";
const FORMAT_VERSION: u16 = 2;
const LEGACY_FORMAT_VERSION: u16 = 1;
const LEGACY_HEADER_BYTES: usize = 60;
const HEADER_BYTES: usize = 84;
/// Refuse a header whose dimensions cannot be a photo before allocating.
const MAX_PLANE_PIXELS: usize = 512 * 1024 * 1024;

pub const DEFAULT_DENOISE_PLANE_CODEC: DenoisePlaneCodec = DenoisePlaneCodec::Jxl;
pub(crate) const CLASSIC_CAMERA_RGB_GPU_CACHE_KEY: &str = "classic-camera-rgb-v1-wgpu";
pub(crate) const CLASSIC_CAMERA_RGB_CPU_CACHE_KEY: &str = "classic-camera-rgb-v1-cpu";

/// What the render did with the plane collateral for one photo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DenoisePlaneOutcome {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub codec: DenoisePlaneCodec,
    pub encode_micros: u64,
    pub decode_micros: u64,
    /// True when the plane was read back, false when inference regenerated it.
    pub reused: bool,
}

/// The photo's plane file plus the slot the operator reports through: the
/// denoise seam sits many layers below the owner of the catalog row.
#[derive(Debug, Clone)]
pub struct DenoisePlaneStore {
    path: PathBuf,
    codec: DenoisePlaneCodec,
    outcome: Arc<Mutex<Option<DenoisePlaneOutcome>>>,
    memory: DenoisePlaneMemoryCache,
}

#[derive(Debug, Clone, Default)]
pub struct DenoisePlaneMemoryCache {
    inner: Arc<Mutex<DenoisePlaneMemoryEntries>>,
}

type DenoisePlaneMemoryEntries = HashMap<(String, u32), MemoryEntry>;

#[derive(Debug, Clone)]
struct MemoryEntry {
    image: Arc<LinearImage>,
    facts: Option<ClassicFacts>,
}

/// What the highlight rebuild found on the frame a classic camera-RGB entry was
/// developed from. The NR Bayer admission reads it, so a hit that skips the
/// rebuild still answers it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClassicFacts {
    pub highlights: crate::operators::highlights::HighlightOutcome,
}

impl DenoisePlaneMemoryCache {
    pub fn bytes(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .map(|entry| std::mem::size_of_val(entry.image.pixels.as_slice()))
            .sum()
    }

    pub fn clear(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    /// RAW correction edits invalidate the unkeyed classic RGB entries. Model
    /// outputs carry their complete input identity and remain reusable.
    pub fn clear_classic(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|_, entry| entry.facts.is_none());
    }

    pub fn evict_largest(&self) -> bool {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let key = inner
            .iter()
            .max_by_key(|(_, entry)| entry.image.pixels.len())
            .map(|(key, _)| key.clone());
        key.is_some_and(|key| inner.remove(&key).is_some())
    }

    fn entry(&self, key: &str, max_dim: u32) -> Option<MemoryEntry> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&(key.to_string(), max_dim))
            .cloned()
    }

    pub fn get(&self, key: &str, max_dim: u32) -> Option<Arc<LinearImage>> {
        self.entry(key, max_dim).map(|entry| entry.image)
    }

    pub fn insert(&self, key: String, max_dim: u32, image: LinearImage) {
        self.insert_shared(key, max_dim, Arc::new(image));
    }

    fn insert_shared(&self, key: String, max_dim: u32, image: Arc<LinearImage>) {
        self.insert_entry(key, max_dim, MemoryEntry { image, facts: None });
    }

    fn insert_entry(&self, key: String, max_dim: u32, entry: MemoryEntry) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert((key, max_dim), entry);
    }
}

impl DenoisePlaneStore {
    pub fn at(path: PathBuf) -> Self {
        Self::at_with_codec(path, DEFAULT_DENOISE_PLANE_CODEC)
    }

    pub fn at_with_codec(path: PathBuf, codec: DenoisePlaneCodec) -> Self {
        Self {
            path,
            codec,
            outcome: Arc::new(Mutex::new(None)),
            memory: DenoisePlaneMemoryCache::default(),
        }
    }

    pub fn with_memory_cache(mut self, memory: DenoisePlaneMemoryCache) -> Self {
        self.memory = memory;
        self
    }

    pub(crate) fn memory_get(&self, key: &str, max_dim: u32) -> Option<Arc<LinearImage>> {
        self.memory.get(key, max_dim)
    }

    pub(crate) fn memory_put(&self, key: String, max_dim: u32, image: LinearImage) {
        self.memory.insert(key, max_dim, image);
    }

    pub(crate) fn memory_put_shared(&self, key: String, max_dim: u32, image: Arc<LinearImage>) {
        self.memory.insert_shared(key, max_dim, image);
    }

    /// A classic camera-RGB entry, only with the facts of the frame it came from.
    pub(crate) fn memory_get_classic(
        &self,
        key: &str,
        max_dim: u32,
    ) -> Option<(Arc<LinearImage>, ClassicFacts)> {
        let entry = self.memory.entry(key, max_dim)?;
        Some((entry.image, entry.facts?))
    }

    pub(crate) fn memory_put_classic(
        &self,
        key: String,
        max_dim: u32,
        image: LinearImage,
        facts: ClassicFacts,
    ) {
        self.memory.insert_entry(
            key,
            max_dim,
            MemoryEntry {
                image: Arc::new(image),
                facts: Some(facts),
            },
        );
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn codec(&self) -> DenoisePlaneCodec {
        self.codec
    }

    pub(crate) fn with_codec(mut self, codec: DenoisePlaneCodec) -> Self {
        self.codec = codec;
        self
    }

    /// What the last render through this store did, if it reached the denoiser.
    pub fn outcome(&self) -> Option<DenoisePlaneOutcome> {
        self.outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn report(&self, outcome: DenoisePlaneOutcome) {
        *self
            .outcome
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome);
    }
}

/// Identity of a denoised plane: everything that changes the network's output.
/// The input buffer is hashed whole: demosaic, hot pixels, highlight recon and
/// camera profile all reach it, and an enumeration would go stale.
pub fn plane_key(
    model_sha256: &str,
    cam_to_xyz: &[[f32; 4]; 3],
    tile: usize,
    overlap: usize,
    input: &LinearImage,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-ai-denoise-plane-v1\0");
    hasher.update(model_sha256.as_bytes());
    hasher.update(&[0]);
    for row in cam_to_xyz {
        for value in row {
            hasher.update(&value.to_le_bytes());
        }
    }
    hasher.update(&(tile as u64).to_le_bytes());
    hasher.update(&(overlap as u64).to_le_bytes());
    hasher.update(&input.width.to_le_bytes());
    hasher.update(&input.height.to_le_bytes());
    hasher.update(bytemuck::cast_slice(&input.pixels));
    hasher.finalize().to_hex().to_string()
}

/// Bayer producer identity. Strength is deliberately absent: it is a camera-RGB
/// blend after this native plane has been decoded from the shared collateral.
pub fn bayer_plane_key(
    model_sha256: &str,
    source: &BayerModelSource,
    sensor_tile: usize,
    overlap: usize,
    packer_version: u32,
    padding_policy: &str,
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-ai-denoise-bayer-plane-v1\0");
    hasher.update(model_sha256.as_bytes());
    hasher.update(&[0]);
    hasher.update(&(source.width() as u64).to_le_bytes());
    hasher.update(&(source.height() as u64).to_le_bytes());
    hasher.update(source.cfa().as_str().as_bytes());
    let (red_x, red_y) = source.cfa().red_offset();
    hasher.update(&[red_x as u8, red_y as u8]);
    hasher.update(&(sensor_tile as u64).to_le_bytes());
    hasher.update(&(overlap as u64).to_le_bytes());
    hasher.update(&packer_version.to_le_bytes());
    hasher.update(padding_policy.as_bytes());
    hasher.update(b"\0camera-rgb-stitch-v1\0global-mean-match-gain-v1");
    let provenance = source.provenance();
    hasher.update(&provenance.black_level_0.to_le_bytes());
    hasher.update(&provenance.white_level_global.to_le_bytes());
    hasher.update(&(provenance.source_data_width as u64).to_le_bytes());
    hasher.update(&(provenance.active_crop_x as u64).to_le_bytes());
    hasher.update(&(provenance.active_crop_y as u64).to_le_bytes());
    hasher.update(bytemuck::cast_slice(source.samples()));
    hasher.finalize().to_hex().to_string()
}

pub struct EncodedDenoisePlane {
    bytes: Vec<u8>,
}

impl EncodedDenoisePlane {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Encode the producer's output into the complete versioned file image. The
/// caller decodes these exact bytes before exposing pixels to the pipeline.
pub fn encode_plane(
    key: &str,
    image: &LinearImage,
    codec: DenoisePlaneCodec,
) -> Result<EncodedDenoisePlane, String> {
    let EncodedPayload {
        bytes: payload,
        map,
    } = crate::denoise_plane_codec::encode(codec, image)?;
    encode_payload(key, image, codec, payload, map)
}

pub fn encode_jxl_plane(
    key: &str,
    image: &LinearImage,
    settings: JxlSettings,
) -> Result<EncodedDenoisePlane, String> {
    let EncodedPayload {
        bytes: payload,
        map,
    } = crate::denoise_plane_codec::encode_jxl_with_settings(image, settings)?;
    encode_payload(key, image, DenoisePlaneCodec::Jxl, payload, map)
}

fn encode_payload(
    key: &str,
    image: &LinearImage,
    codec: DenoisePlaneCodec,
    payload: Vec<u8>,
    map: DomainMap,
) -> Result<EncodedDenoisePlane, String> {
    let digest = parse_key(key)?;
    let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(codec as u16).to_le_bytes());
    bytes.extend_from_slice(&image.width.to_le_bytes());
    bytes.extend_from_slice(&image.height.to_le_bytes());
    bytes.extend_from_slice(&digest);
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    for value in map.min {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in map.span {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&payload);
    debug_assert_eq!(HEADER_BYTES + payload.len(), bytes.len());
    Ok(EncodedDenoisePlane { bytes })
}

/// Decode an in-memory file image. This is the producer-side fixed point and
/// the same parser used after a collateral read.
pub fn decode_plane(
    encoded: &EncodedDenoisePlane,
    key: &str,
    guide: Option<&LinearImage>,
) -> Result<Option<LinearImage>, String> {
    decode_plane_bytes(&encoded.bytes, key, guide)
}

/// Atomically replace the one plane owned by a photo.
pub fn write_encoded_plane(path: &Path, encoded: &EncodedDenoisePlane) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    redlnx_common::canonical_io::atomic_write_canonical(path, &encoded.bytes)
        .map_err(|error| format!("write {}: {error}", path.display()))?;
    Ok(encoded.bytes.len() as u64)
}

/// Read a matching plane. Missing, stale and structurally unsupported files
/// return `None`; malformed payloads return an error so the caller can log it.
pub fn read_plane(
    path: &Path,
    key: &str,
    guide: Option<&LinearImage>,
) -> Result<Option<LinearImage>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    decode_plane_bytes(&bytes, key, guide)
}

fn decode_plane_bytes(
    bytes: &[u8],
    key: &str,
    guide: Option<&LinearImage>,
) -> Result<Option<LinearImage>, String> {
    if bytes.len() < LEGACY_HEADER_BYTES || &bytes[..8] != MAGIC {
        return Ok(None);
    }
    let version = u16::from_le_bytes([bytes[8], bytes[9]]);
    let header_bytes = match version {
        LEGACY_FORMAT_VERSION => LEGACY_HEADER_BYTES,
        FORMAT_VERSION if bytes.len() >= HEADER_BYTES => HEADER_BYTES,
        _ => return Ok(None),
    };
    let Ok(codec) = DenoisePlaneCodec::try_from(u16::from_le_bytes([bytes[10], bytes[11]])) else {
        return Ok(None);
    };
    if version == LEGACY_FORMAT_VERSION && codec != DenoisePlaneCodec::LosslessHalf {
        return Ok(None);
    }
    if bytes[20..52] != parse_key(key)? {
        return Ok(None);
    }
    let width = u32::from_le_bytes(bytes[12..16].try_into().expect("4 bytes"));
    let height = u32::from_le_bytes(bytes[16..20].try_into().expect("4 bytes"));
    let payload_len = usize::try_from(u64::from_le_bytes(
        bytes[52..60].try_into().expect("8 bytes"),
    ))
    .map_err(|_| "denoise plane payload does not fit this platform".to_string())?;
    let count = (width as usize).saturating_mul(height as usize);
    if count == 0
        || count > MAX_PLANE_PIXELS
        || bytes.len() != header_bytes.saturating_add(payload_len)
    {
        return Ok(None);
    }
    let map = if version == FORMAT_VERSION {
        DomainMap {
            min: read_f32x3(&bytes[60..72]),
            span: read_f32x3(&bytes[72..84]),
        }
    } else {
        DomainMap::EMPTY
    };
    crate::denoise_plane_codec::decode(codec, &bytes[header_bytes..], width, height, map, guide)
        .map(Some)
}

fn read_f32x3(bytes: &[u8]) -> [f32; 3] {
    std::array::from_fn(|index| {
        f32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().expect("4 bytes"))
    })
}

fn parse_key(key: &str) -> Result<[u8; 32], String> {
    let bytes = key.as_bytes();
    if bytes.len() != 64 {
        return Err(format!("denoise plane key is not 32 bytes of hex: {key}"));
    }
    let mut digest = [0u8; 32];
    for (index, pair) in bytes.as_chunks::<2>().0.iter().enumerate() {
        let text = std::str::from_utf8(pair)
            .map_err(|_| format!("denoise plane key is not hex: {key}"))?;
        digest[index] = u8::from_str_radix(text, 16)
            .map_err(|_| format!("denoise plane key is not hex: {key}"))?;
    }
    Ok(digest)
}

#[derive(Debug)]
/// A freshly inferred plane awaiting persistence. The pixels already live in
/// the memory cache and the delivered frame; encoding runs on this snapshot
/// after the frame, and reports through the slot the catalog reads.
#[derive(Clone)]
pub struct PendingDenoiseCollateral {
    pub(crate) store: DenoisePlaneStore,
    pub(crate) key: String,
    plane: std::sync::Arc<LinearImage>,
}

impl PendingDenoiseCollateral {
    /// Extra encode working set beyond the shared plane: JXL holds RGB/XYB,
    /// coefficients, token buffers and the packed u16 input at once, more than
    /// its public 40 B/px estimate.
    pub fn encode_working_bytes(&self) -> u64 {
        (self.plane.pixels.len() as u64).saturating_mul(96)
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn store_path(&self) -> &std::path::Path {
        self.store.path()
    }

    /// Encode and atomically write the collateral file (deferred job or batch
    /// callers). The caller reports errors; a failed write never invalidates
    /// the frame.
    pub fn persist(&self) -> Result<u64, String> {
        self.persist_with_commit(|path, encoded| write_encoded_plane(path, encoded).map(Some))?
            .ok_or_else(|| "denoise persistence cancelled".to_string())
    }

    /// The owner serializes this commit with invalidation. Returning `None`
    /// discards an obsolete encode without reporting it as persisted.
    pub fn persist_with_commit(
        &self,
        commit: impl FnOnce(&Path, &EncodedDenoisePlane) -> Result<Option<u64>, String>,
    ) -> Result<Option<u64>, String> {
        let encoded = encode_plane(&self.key, &self.plane, self.store.codec())?;
        let Some(bytes) = commit(self.store.path(), &encoded)? else {
            return Ok(None);
        };
        self.store.report(DenoisePlaneOutcome {
            key: self.key.clone(),
            width: self.plane.width,
            height: self.plane.height,
            bytes,
            codec: self.store.codec(),
            encode_micros: 0,
            decode_micros: 0,
            reused: false,
        });
        Ok(Some(bytes))
    }
}

/// Header-only check used by memory hits to retry a displaced deferred job
/// without decoding the collateral or retaining another full-frame buffer.
pub(crate) fn persisted_key_matches(path: &Path, key: &str) -> bool {
    persisted_codec(path, key).is_some()
}

pub(crate) fn persisted_codec(path: &Path, key: &str) -> Option<DenoisePlaneCodec> {
    use std::io::Read;
    let digest = parse_key(key).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; HEADER_BYTES];
    let valid = file.read_exact(&mut header).is_ok()
        && &header[..8] == MAGIC
        && header[8..10] == FORMAT_VERSION.to_le_bytes()
        && header[20..52] == digest
        && file.metadata().is_ok_and(|metadata| {
            u64::from_le_bytes(header[52..60].try_into().expect("header payload size"))
                .checked_add(HEADER_BYTES as u64)
                == Some(metadata.len())
        });
    valid
        .then(|| DenoisePlaneCodec::try_from(u16::from_le_bytes([header[10], header[11]])).ok())
        .flatten()
}

/// Capture a fresh inference output for deferred persistence. `None` when
/// there is no store: without a placement there is nothing to persist.
pub fn pending_collateral(
    store: Option<&DenoisePlaneStore>,
    key: String,
    plane: impl Into<Arc<LinearImage>>,
) -> Option<PendingDenoiseCollateral> {
    store.map(|store| {
        let mut persistence_store = store.clone();
        // A queued write owns one plane, not every tier in the session cache.
        persistence_store.memory = DenoisePlaneMemoryCache::default();
        PendingDenoiseCollateral {
            store: persistence_store,
            key,
            plane: plane.into(),
        }
    })
}

#[cfg(test)]
#[path = "denoise_plane_tests.rs"]
mod tests;
