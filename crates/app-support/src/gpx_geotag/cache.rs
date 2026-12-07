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

//! Session reuse of immutable parsed tracks and metadata, bounded by bytes.
use redlnx_engine::gpx::{Track, TrackMatcher};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(super) enum Value {
    Track(Arc<Track>, Vec<String>),
    Matcher(Arc<TrackMatcher>),
    Exif(Option<[f64; 2]>, Option<f64>),
}

struct Entry {
    value: Value,
    bytes: usize,
    touched: Instant,
    order: u64,
}

struct Cache {
    entries: HashMap<String, Entry>,
    oldest: BTreeMap<u64, String>,
    bytes: usize,
    budget: usize,
    order: u64,
}

impl Cache {
    fn new(budget: usize) -> Self {
        Self {
            entries: HashMap::new(),
            oldest: BTreeMap::new(),
            bytes: 0,
            budget,
            order: 0,
        }
    }

    fn remove_oldest(&mut self) {
        if let Some((_, key)) = self.oldest.pop_first()
            && let Some(entry) = self.entries.remove(&key)
        {
            self.bytes -= entry.bytes;
        }
    }

    fn expire(&mut self) {
        while self
            .oldest
            .first_key_value()
            .and_then(|(_, key)| self.entries.get(key))
            .is_some_and(|entry| entry.touched.elapsed() >= Duration::from_secs(1800))
        {
            self.remove_oldest();
        }
    }

    fn get(&mut self, key: &str) -> Option<Value> {
        self.expire();
        let entry = self.entries.get_mut(key)?;
        self.oldest.remove(&entry.order);
        self.order += 1;
        entry.order = self.order;
        entry.touched = Instant::now();
        self.oldest.insert(entry.order, key.to_owned());
        Some(entry.value.clone())
    }

    fn put(&mut self, key: String, value: Value, bytes: usize) {
        self.expire();
        if let Some(previous) = self.entries.remove(&key) {
            self.bytes -= previous.bytes;
            self.oldest.remove(&previous.order);
        }
        // Both indexes own a key. Allow for their nodes/buckets as well as payload allocations.
        let bytes = bytes
            .saturating_add(key.capacity() * 2)
            .saturating_add(std::mem::size_of::<Entry>() + 256);
        if bytes > self.budget {
            return;
        }
        while self.bytes > self.budget - bytes || self.entries.len() >= 20_000 {
            self.remove_oldest();
        }
        self.order += 1;
        self.bytes += bytes;
        self.oldest.insert(self.order, key.clone());
        self.entries.insert(
            key,
            Entry {
                value,
                bytes,
                touched: Instant::now(),
                order: self.order,
            },
        );
    }
}

static TRACKS: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::new(96 * 1024 * 1024)));
static METADATA: LazyLock<Mutex<Cache>> =
    LazyLock::new(|| Mutex::new(Cache::new(16 * 1024 * 1024)));

pub(super) fn get(key: &str, track: bool) -> Option<Value> {
    let cache = if track { &TRACKS } else { &METADATA };
    cache.lock().ok()?.get(key)
}

pub(super) fn put(key: String, value: Value, bytes: usize) {
    let cache = if matches!(&value, Value::Track(..) | Value::Matcher(_)) {
        &TRACKS
    } else {
        &METADATA
    };
    if let Ok(mut cache) = cache.lock() {
        cache.put(key, value, bytes);
    }
}
