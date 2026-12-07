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
//! The content-aware fills of a photo's Remove spots, kept so a render copies
//! a fill again instead of searching it again (`gpu::spatial::ops::retouch_fill`).
//!
//! What is kept is where each hole pixel copies from, not its colour: the
//! search copies every hole pixel from one known pixel of its window, so the
//! offsets are the whole fill and a re-copy reads the current frame. Upstream
//! edits reach the fill without a new search and the texture stays put. A fill
//! is keyed on its spot's geometry alone ([`fill_key`]): a stale one still
//! copies known pixels from outside the hole; moving or redrawing the spot
//! searches again.
//!
//! A spot keeps one canonical fill, from the largest canvas a render reached.
//! Other canvases seed their search from it, so preview, 1:1 and export show
//! the same fill, and keep their own result in memory. Canonical fills are
//! written beside the photo by a background thread, never inside a frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use redlnx_common::{RetouchSpot, TransformSettings};

const MAGIC: &[u8; 8] = b"RLXFILL\0";
const VERSION: u16 = 1;
/// The offset of a patch pixel that copies nothing.
pub(crate) const NO_COPY: i16 = i16::MIN;
/// Spots one photo keeps; past it the least recently used go.
const MAX_SPOTS: usize = 256;
/// Fills a spot keeps for canvases other than its canonical one.
const DERIVED_PER_SPOT: usize = 2;
/// Bounds a file is held to before anything is allocated for it: a canvas
/// side, one patch and the whole file, in pixels.
const MAX_SIDE: u32 = 1 << 16;
const MAX_PATCH_PIXELS: usize = 16 << 20;
const MAX_FILE_PIXELS: usize = 64 << 20;
/// How long a write waits for the fills a stroke is still changing.
const PERSIST_DELAY: Duration = Duration::from_millis(500);

/// Where one spot's hole pixels copy from: `offsets[y * w + x]` for the patch
/// pixel `(x0 + x, y0 + y)` of `canvas`, in that canvas's pixels.
#[derive(Debug, PartialEq)]
pub(crate) struct FillMap {
    pub(crate) canvas: (u32, u32),
    pub(crate) patch: [u32; 4],
    pub(crate) offsets: Vec<[i16; 2]>,
}

impl FillMap {
    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.offsets.as_slice())
    }

    /// The offsets for `patch` of `canvas`: this map's nearest pixel, its
    /// offset scaled to `canvas`, or `NO_COPY` where it has none.
    pub(crate) fn resampled(&self, canvas: (u32, u32), patch: [u32; 4]) -> Vec<[i32; 2]> {
        let sx = self.canvas.0 as f32 / canvas.0.max(1) as f32;
        let sy = self.canvas.1 as f32 / canvas.1.max(1) as f32;
        let [x0, y0, width, height] = self.patch;
        let nearest = |at: u32, scale: f32, origin: u32| {
            ((at as f32 + 0.5) * scale - 0.5).round() as i64 - i64::from(origin)
        };
        let mut offsets = Vec::with_capacity(patch[2] as usize * patch[3] as usize);
        for y in 0..patch[3] {
            let qy = nearest(patch[1] + y, sy, y0);
            for x in 0..patch[2] {
                let qx = nearest(patch[0] + x, sx, x0);
                let inside = qx >= 0 && qy >= 0 && qx < i64::from(width) && qy < i64::from(height);
                let offset = inside
                    .then(|| self.offsets[qy as usize * width as usize + qx as usize])
                    .filter(|offset| offset[0] != NO_COPY)
                    .map_or([i32::from(NO_COPY); 2], |[dx, dy]| {
                        [
                            (f32::from(dx) / sx).round() as i32,
                            (f32::from(dy) / sy).round() as i32,
                        ]
                    });
                offsets.push(offset);
            }
        }
        offsets
    }
}

/// How a Remove spot's fill starts on a render.
pub(crate) enum Start {
    /// Nothing kept for this geometry: search.
    Search,
    /// This canvas's own fill, copied again.
    Copy(Arc<FillMap>),
    /// The canonical fill of another canvas, the search's start.
    Seed(Arc<FillMap>),
}

struct SpotFill {
    key: [u8; 32],
    canonical: Arc<FillMap>,
    derived: Vec<Arc<FillMap>>,
    used: u64,
}

#[derive(Default)]
struct State {
    /// The file was read into `spots`; false again after a canonical fill
    /// was evicted, so the next use reads back what memory let go.
    loaded: bool,
    spots: HashMap<String, SpotFill>,
    /// A canonical fill changed since the last write.
    dirty: bool,
    writing: bool,
    clock: u64,
}

struct Inner {
    path: PathBuf,
    state: Mutex<State>,
}

/// One photo's Remove fills, shared by its renders; a clone shares them.
#[derive(Clone)]
pub struct RetouchFills(Arc<Inner>);

impl std::fmt::Debug for RetouchFills {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("RetouchFills").field(&self.0.path).finish()
    }
}

impl RetouchFills {
    /// The fills kept in `path`, read when a render first needs one.
    pub fn at(path: PathBuf) -> Self {
        Self(Arc::new(Inner {
            path,
            state: Mutex::new(State::default()),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Bytes held in memory.
    pub fn bytes(&self) -> usize {
        self.state()
            .spots
            .values()
            .map(|spot| {
                spot.canonical.bytes() + spot.derived.iter().map(|map| map.bytes()).sum::<usize>()
            })
            .sum()
    }

    /// Drop the largest fill that can be had again: another canvas's first,
    /// then a canonical one already written. False when none can go.
    pub fn evict_largest(&self) -> bool {
        let mut state = self.state();
        let derived = state
            .spots
            .iter()
            .flat_map(|(id, spot)| {
                spot.derived
                    .iter()
                    .enumerate()
                    .map(move |(index, map)| (map.bytes(), id, index))
            })
            .max()
            .map(|(_, id, index)| (id.clone(), index));
        if let Some((id, index)) = derived {
            if let Some(spot) = state.spots.get_mut(&id) {
                spot.derived.remove(index);
            }
            return true;
        }
        if state.dirty {
            return false;
        }
        let largest = state
            .spots
            .iter()
            .max_by_key(|(_, spot)| spot.canonical.bytes())
            .map(|(id, _)| id.clone());
        let Some(id) = largest else {
            return false;
        };
        state.spots.remove(&id);
        state.loaded = false;
        true
    }

    /// How the fill of `spot_id`, at `key`, starts on `patch` of `canvas`.
    pub(crate) fn start(
        &self,
        spot_id: &str,
        key: &[u8; 32],
        canvas: (u32, u32),
        patch: [u32; 4],
    ) -> Start {
        let mut state = self.state();
        self.load(&mut state);
        state.clock += 1;
        let clock = state.clock;
        let Some(spot) = state
            .spots
            .get_mut(spot_id)
            .filter(|spot| &spot.key == key && same_aspect(spot.canonical.canvas, canvas))
        else {
            return Start::Search;
        };
        spot.used = clock;
        let own = std::iter::once(&spot.canonical)
            .chain(&spot.derived)
            .find(|map| map.canvas == canvas && map.patch == patch);
        match own {
            Some(map) => Start::Copy(map.clone()),
            None => Start::Seed(spot.canonical.clone()),
        }
    }

    /// Keep the fill a render just found for `spot_id` at `key`. The largest
    /// canvas becomes canonical and is written; another stays in memory.
    pub(crate) fn record(&self, spot_id: &str, key: [u8; 32], map: FillMap) {
        let map = Arc::new(map);
        let area = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
        let mut state = self.state();
        state.clock += 1;
        let used = state.clock;
        let same = state
            .spots
            .get_mut(spot_id)
            .filter(|spot| spot.key == key && same_aspect(spot.canonical.canvas, map.canvas));
        let canonical = if let Some(spot) = same {
            spot.used = used;
            spot.derived.retain(|kept| kept.canvas != map.canvas);
            if spot.canonical.canvas == map.canvas {
                spot.canonical = map;
                true
            } else if area(map.canvas) > area(spot.canonical.canvas) {
                let previous = std::mem::replace(&mut spot.canonical, map);
                spot.derived.insert(0, previous);
                spot.derived.truncate(DERIVED_PER_SPOT);
                true
            } else {
                spot.derived.insert(0, map);
                spot.derived.truncate(DERIVED_PER_SPOT);
                false
            }
        } else {
            state.spots.insert(
                spot_id.to_owned(),
                SpotFill {
                    key,
                    canonical: map,
                    derived: Vec::new(),
                    used,
                },
            );
            true
        };
        if !canonical {
            return;
        }
        while state.spots.len() > MAX_SPOTS {
            let oldest = state
                .spots
                .iter()
                .min_by_key(|(_, spot)| spot.used)
                .map(|(id, _)| id.clone());
            let Some(id) = oldest else {
                break;
            };
            state.spots.remove(&id);
        }
        state.dirty = true;
        if !state.writing {
            state.writing = true;
            drop(state);
            let fills = self.clone();
            let spawned = std::thread::Builder::new()
                .name("redlnx-retouch-fills".into())
                .spawn(move || fills.write_pending());
            if spawned.is_err() {
                self.state().writing = false;
            }
        }
    }

    fn load(&self, state: &mut State) {
        if state.loaded {
            return;
        }
        state.loaded = true;
        match read(&self.0.path) {
            Ok(spots) => {
                for (id, key, map) in spots {
                    state.spots.entry(id).or_insert(SpotFill {
                        key,
                        canonical: Arc::new(map),
                        derived: Vec::new(),
                        used: 0,
                    });
                }
            }
            Err(error) => tracing::warn!(
                target: "redlnx_render::retouch_fills",
                path = %self.0.path.display(),
                %error,
                "retouch fills unreadable: their spots search again"
            ),
        }
    }

    /// The writer thread: waits out a burst, writes every canonical fill,
    /// and stops once nothing changed while it wrote.
    fn write_pending(&self) {
        loop {
            std::thread::sleep(PERSIST_DELAY);
            let spots = {
                let mut state = self.state();
                if !state.dirty {
                    state.writing = false;
                    return;
                }
                // What memory let go is still on disk: keep it in the file.
                self.load(&mut state);
                state.dirty = false;
                state
                    .spots
                    .iter()
                    .map(|(id, spot)| (id.clone(), spot.key, spot.canonical.clone()))
                    .collect::<Vec<_>>()
            };
            if let Err(error) = write(&self.0.path, &spots) {
                tracing::warn!(
                    target: "redlnx_render::retouch_fills",
                    path = %self.0.path.display(),
                    %error,
                    "retouch fills not written"
                );
            }
        }
    }
}

/// What a fill answers to: everything that places the hole on the canvas, no
/// pixels. The tag changes when the search changes what it finds.
pub(crate) fn fill_key(
    spot: &RetouchSpot,
    transform: &TransformSettings,
    exif_orientation: Option<u16>,
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-retouch-fill-v1\0");
    hasher.update(
        format!(
            "{:?}|{:?}|{:?}|{:?}|{transform:?}|{exif_orientation:?}",
            spot.center, spot.radius, spot.feather, spot.stroke
        )
        .as_bytes(),
    );
    *hasher.finalize().as_bytes()
}

fn same_aspect(a: (u32, u32), b: (u32, u32)) -> bool {
    let (left, right) = (
        f64::from(a.0) * f64::from(b.1),
        f64::from(b.0) * f64::from(a.1),
    );
    (left - right).abs() <= 0.002 * left.max(right)
}

fn write(path: &Path, spots: &[(String, [u8; 32], Arc<FillMap>)]) -> Result<(), String> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    let kept = spots
        .iter()
        .filter(|(id, ..)| id.len() <= usize::from(u16::MAX))
        .collect::<Vec<_>>();
    bytes.extend_from_slice(&(kept.len() as u32).to_le_bytes());
    for (id, key, map) in kept {
        let raw = map
            .offsets
            .iter()
            .flat_map(|[dx, dy]| dx.to_le_bytes().into_iter().chain(dy.to_le_bytes()))
            .collect::<Vec<u8>>();
        let payload =
            zstd::bulk::compress(&raw, 3).map_err(|error| format!("compress: {error}"))?;
        bytes.extend_from_slice(&(id.len() as u16).to_le_bytes());
        bytes.extend_from_slice(id.as_bytes());
        bytes.extend_from_slice(key);
        let [x0, y0, width, height] = map.patch;
        for value in [map.canvas.0, map.canvas.1, x0, y0, width, height] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    redlnx_common::canonical_io::atomic_write_canonical(path, &bytes)
        .map_err(|error| format!("write {}: {error}", path.display()))
}

type StoredFill = (String, [u8; 32], FillMap);

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .ok_or("truncated retouch fill file")?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("two bytes"),
        ))
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }
}

/// The fills in `path`; none when it is missing or of another version.
fn read(path: &Path) -> Result<Vec<StoredFill>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let mut reader = Reader {
        bytes: &bytes,
        at: 0,
    };
    if reader.take(MAGIC.len())? != MAGIC.as_slice() {
        return Err("not a retouch fill file".into());
    }
    if reader.u16()? != VERSION {
        return Ok(Vec::new());
    }
    let count = reader.u32()? as usize;
    if count > MAX_SPOTS {
        return Err(format!("{count} spots in one retouch fill file"));
    }
    let mut pixels = 0_usize;
    let mut spots = Vec::with_capacity(count);
    for _ in 0..count {
        let id_len = reader.u16()?;
        let id = String::from_utf8(reader.take(usize::from(id_len))?.to_vec())
            .map_err(|_| "retouch fill spot id is not UTF-8")?;
        let key: [u8; 32] = reader.take(32)?.try_into().expect("32 bytes");
        let mut values = [0_u32; 7];
        for value in &mut values {
            *value = reader.u32()?;
        }
        let [cw, ch, x0, y0, width, height, payload_len] = values;
        let patch_pixels = width as usize * height as usize;
        pixels = pixels.saturating_add(patch_pixels);
        let fits = (1..=MAX_SIDE).contains(&cw)
            && (1..=MAX_SIDE).contains(&ch)
            && width > 0
            && height > 0
            && u64::from(x0) + u64::from(width) <= u64::from(cw)
            && u64::from(y0) + u64::from(height) <= u64::from(ch)
            && patch_pixels <= MAX_PATCH_PIXELS
            && pixels <= MAX_FILE_PIXELS;
        if !fits {
            return Err(format!("retouch fill of spot {id} out of bounds"));
        }
        let expected = patch_pixels * 4;
        let raw = zstd::bulk::decompress(reader.take(payload_len as usize)?, expected)
            .map_err(|error| format!("decompress: {error}"))?;
        if raw.len() != expected {
            return Err(format!("retouch fill of spot {id} truncated"));
        }
        let offsets = raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
            .collect();
        spots.push((
            id,
            key,
            FillMap {
                canvas: (cw, ch),
                patch: [x0, y0, width, height],
                offsets,
            },
        ));
    }
    Ok(spots)
}
