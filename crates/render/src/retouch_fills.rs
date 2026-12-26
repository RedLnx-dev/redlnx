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
//! What is kept is where each cell of the hole copies from, not its colour: the
//! offsets are the whole fill, and a copy reads the current frame, so edits
//! before the fill reach it without a new search and the texture stays put. A
//! fill is keyed on its spot's geometry alone ([`fill_key`]): moving or redrawing
//! the spot searches again.
//!
//! A spot has one fill for every canvas: preview, 1:1 and export scale the same
//! map. The one found on a canvas smaller than [`SETTLED_SIDE`] (a frame of a
//! drag) gives way once to a finer search. The fills of a spot's last few
//! geometries stay, so undoing a change brings its fill back. Fills are written
//! beside the photo by a background thread, never inside a frame, and every
//! holder of a photo's file shares them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::Duration;

use redlnx_common::{RetouchSpot, TransformSettings};

const MAGIC: &[u8; 8] = b"RLXFILL\0";
const VERSION: u16 = 2;
/// The offset of a cell that copies nothing.
pub(crate) const NO_COPY: i16 = i16::MIN;
/// Fills one photo keeps; past them the least recently used go.
const MAX_FILLS: usize = 512;
/// Settled fills one spot keeps, one for each geometry the photo rested at, and
/// provisional ones: a drag makes one a frame, and never costs a settled one.
const SETTLED_PER_SPOT: usize = 16;
const PROVISIONAL_PER_SPOT: usize = 2;
/// The long side of the preview at rest: a search on it or on a larger canvas is
/// final. One on a smaller canvas serves until then, or until a canvas twice its
/// size for a photo that has no larger one.
const SETTLED_SIDE: u32 = 2048;
/// Bounds a file is held to before anything is allocated for it: a canvas
/// side, one patch and the whole file, in pixels.
const MAX_SIDE: u32 = 1 << 16;
const MAX_PATCH_PIXELS: usize = 16 << 20;
const MAX_FILE_PIXELS: usize = 64 << 20;
/// How long a write waits for the fills a stroke is still changing.
const PERSIST_DELAY: Duration = Duration::from_millis(500);

/// Where one spot's hole copies from: `offsets[y * w + x]` for the cell
/// `(x0 + x, y0 + y)` of `canvas` cut in squares of `step` pixels, in cells.
#[derive(Debug, PartialEq)]
pub(crate) struct FillMap {
    pub(crate) canvas: (u32, u32),
    pub(crate) step: u32,
    pub(crate) patch: [u32; 4],
    pub(crate) offsets: Vec<[i16; 2]>,
    /// The hash of all the above: what a later spot reading this fill depends on.
    pub(crate) mark: [u8; 32],
}

impl FillMap {
    pub(crate) fn new(
        canvas: (u32, u32),
        step: u32,
        patch: [u32; 4],
        offsets: Vec<[i16; 2]>,
    ) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(bytemuck::cast_slice(&[canvas.0, canvas.1, step]));
        hasher.update(bytemuck::cast_slice(&patch));
        hasher.update(bytemuck::cast_slice(&offsets));
        Self {
            canvas,
            step,
            patch,
            offsets,
            mark: *hasher.finalize().as_bytes(),
        }
    }

    fn bytes(&self) -> usize {
        std::mem::size_of_val(self.offsets.as_slice())
    }

    fn settled(&self) -> bool {
        self.canvas.0.max(self.canvas.1) >= SETTLED_SIDE
    }

    /// Whether a render of `canvas` follows this map rather than search again.
    fn serves(&self, canvas: (u32, u32)) -> bool {
        let (own, asked) = (self.canvas.0.max(self.canvas.1), canvas.0.max(canvas.1));
        self.settled() || asked < SETTLED_SIDE.min(own * 2)
    }
}

struct SpotFill {
    key: [u8; 32],
    map: Arc<FillMap>,
    used: u64,
}

#[derive(Default)]
struct State {
    /// The file was read into `spots`; false again after a fill was evicted, so
    /// the next use reads back what memory let go.
    loaded: bool,
    /// Each spot's fills, one per key.
    spots: HashMap<String, Vec<SpotFill>>,
    /// A fill changed since the last write.
    dirty: bool,
    writing: bool,
    clock: u64,
}

impl State {
    /// Let the least recently used fills past the bounds go.
    fn trim(&mut self) {
        for fills in self.spots.values_mut() {
            fills.sort_by_key(|fill| std::cmp::Reverse(fill.used));
            let (mut settled, mut provisional) = (0, 0);
            fills.retain(|fill| {
                let (kept, most) = if fill.map.settled() {
                    (&mut settled, SETTLED_PER_SPOT)
                } else {
                    (&mut provisional, PROVISIONAL_PER_SPOT)
                };
                *kept += 1;
                *kept <= most
            });
        }
        while self.spots.values().map(Vec::len).sum::<usize>() > MAX_FILLS {
            let oldest = self
                .spots
                .iter()
                .filter_map(|(id, fills)| Some((fills.last()?.used, id)))
                .min()
                .map(|(_, id)| id.clone());
            let Some(id) = oldest else {
                break;
            };
            self.drop_fill(&id, None);
        }
    }

    /// Drop the fill of `id` at `key`, its least recently used one without a key.
    fn drop_fill(&mut self, id: &str, key: Option<[u8; 32]>) {
        if let Some(fills) = self.spots.get_mut(id) {
            match key {
                Some(key) => fills.retain(|fill| fill.key != key),
                None => {
                    fills.pop();
                }
            }
            if fills.is_empty() {
                self.spots.remove(id);
            }
        }
    }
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
    /// The fills kept in `path`, read when a render first needs one. An export
    /// that opens them while the editor holds them, or while they are being
    /// written, gets the same ones.
    pub fn at(path: PathBuf) -> Self {
        static OPEN: LazyLock<Mutex<HashMap<PathBuf, Weak<Inner>>>> = LazyLock::new(Mutex::default);
        let mut open = OPEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(inner) = open.get(&path).and_then(Weak::upgrade) {
            return Self(inner);
        }
        open.retain(|_, inner| inner.strong_count() > 0);
        let inner = Arc::new(Inner {
            path: path.clone(),
            state: Mutex::new(State::default()),
        });
        open.insert(path, Arc::downgrade(&inner));
        Self(inner)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Bytes held in memory.
    pub fn bytes(&self) -> usize {
        let state = self.state();
        let fills = state.spots.values().flatten();
        fills.map(|fill| fill.map.bytes()).sum()
    }

    /// Drop the largest fill already written. False when none can go.
    pub fn evict_largest(&self) -> bool {
        let mut state = self.state();
        if state.dirty {
            return false;
        }
        let largest = state
            .spots
            .iter()
            .flat_map(|(id, fills)| {
                fills
                    .iter()
                    .map(move |fill| (fill.map.bytes(), id, fill.key))
            })
            .max()
            .map(|(_, id, key)| (id.clone(), key));
        let Some((id, key)) = largest else {
            return false;
        };
        state.drop_fill(&id, Some(key));
        state.loaded = false;
        true
    }

    /// The map of `spot_id` at `key` for a render of `canvas`; `None` = search.
    pub(crate) fn kept(
        &self,
        spot_id: &str,
        key: &[u8; 32],
        canvas: (u32, u32),
    ) -> Option<Arc<FillMap>> {
        let mut state = self.state();
        self.load(&mut state);
        state.clock += 1;
        let clock = state.clock;
        let fill = state.spots.get_mut(spot_id)?.iter_mut().find(|fill| {
            &fill.key == key && same_aspect(fill.map.canvas, canvas) && fill.map.serves(canvas)
        })?;
        fill.used = clock;
        Some(fill.map.clone())
    }

    /// Keep the fill a render just found for `spot_id` at `key`, and write it. The
    /// one another render left meanwhile, if it serves this canvas, stays instead.
    pub(crate) fn record(&self, spot_id: &str, key: [u8; 32], map: FillMap) {
        let mut state = self.state();
        state.clock += 1;
        let used = state.clock;
        let fills = state.spots.entry(spot_id.to_owned()).or_default();
        if fills
            .iter()
            .any(|fill| fill.key == key && fill.map.serves(map.canvas))
        {
            return;
        }
        fills.retain(|fill| fill.key != key);
        fills.push(SpotFill {
            key,
            map: Arc::new(map),
            used,
        });
        state.trim();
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
                    let fills = state.spots.entry(id).or_default();
                    if fills.iter().all(|fill| fill.key != key) {
                        fills.push(SpotFill {
                            key,
                            map: Arc::new(map),
                            used: 0,
                        });
                    }
                }
                state.trim();
            }
            Err(error) => tracing::warn!(
                target: "redlnx_render::retouch_fills",
                path = %self.0.path.display(),
                %error,
                "retouch fills unreadable: their spots search again"
            ),
        }
    }

    /// The writer thread: waits out a burst, writes every fill,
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
                let mut fills = state
                    .spots
                    .iter()
                    .flat_map(|(id, fills)| fills.iter().map(move |fill| (id, fill)))
                    .collect::<Vec<_>>();
                // As many as a file may hold, the last used first.
                fills.sort_by_key(|(_, fill)| std::cmp::Reverse(fill.used));
                let mut cells = 0;
                fills
                    .into_iter()
                    .take_while(|(_, fill)| {
                        cells += fill.map.offsets.len();
                        cells <= MAX_FILE_PIXELS
                    })
                    .map(|(id, fill)| (id.clone(), fill.key, fill.map.clone()))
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

/// What a fill answers to: everything that places the hole on the canvas and the
/// `upstream` marks of the corrections its window reads, no pixels. A spot is stored on the uncropped canvas, so a crop, a straightening
/// or a flip leaves its fill alone. The tag changes when the search changes what
/// it finds.
pub(crate) fn fill_key(
    spot: &RetouchSpot,
    transform: &TransformSettings,
    exif_orientation: Option<u16>,
    upstream: &[[u8; 32]],
) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"redlnx-retouch-fill-v3\0");
    hasher.update(
        format!(
            "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{exif_orientation:?}",
            spot.center,
            spot.radius,
            spot.feather,
            spot.stroke,
            transform.perspective,
            transform.upright_mode,
            transform.orientation,
        )
        .as_bytes(),
    );
    hasher.update(bytemuck::cast_slice(upstream));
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
        for value in [map.canvas.0, map.canvas.1, map.step, x0, y0, width, height] {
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
    if count > MAX_FILLS {
        return Err(format!("{count} spots in one retouch fill file"));
    }
    let mut pixels = 0_usize;
    let mut spots = Vec::with_capacity(count);
    for _ in 0..count {
        let id_len = reader.u16()?;
        let id = String::from_utf8(reader.take(usize::from(id_len))?.to_vec())
            .map_err(|_| "retouch fill spot id is not UTF-8")?;
        let key: [u8; 32] = reader.take(32)?.try_into().expect("32 bytes");
        let mut values = [0_u32; 8];
        for value in &mut values {
            *value = reader.u32()?;
        }
        let [cw, ch, step, x0, y0, width, height, payload_len] = values;
        let patch_pixels = width as usize * height as usize;
        pixels = pixels.saturating_add(patch_pixels);
        let fits = (1..=MAX_SIDE).contains(&cw)
            && (1..=MAX_SIDE).contains(&ch)
            && (1..=MAX_SIDE).contains(&step)
            && width > 0
            && height > 0
            && u64::from(x0) + u64::from(width) <= u64::from(cw.div_ceil(step))
            && u64::from(y0) + u64::from(height) <= u64::from(ch.div_ceil(step))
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
            FillMap::new((cw, ch), step, [x0, y0, width, height], offsets),
        ));
    }
    Ok(spots)
}
