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

//! Bounded map leases keep semantic candidates stable while the viewport moves.

use std::{
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use redlnx_catalog::QueryIr;
use redlnx_catalog::map::MapMarkers;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

const SCOPE_CAP: usize = 8;
const IDLE_EXPIRY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone)]
pub(super) struct MapScope {
    pub query: QueryIr,
    pub semantic_ids: Option<Arc<Vec<Uuid>>>,
}

struct Lease {
    id: String,
    touched: Instant,
    scope: MapScope,
    viewports: Vec<CachedViewport>,
}

struct CachedViewport {
    key: ([u64; 4], u64),
    stored: Instant,
    markers: MapMarkers,
}

static REVISION: AtomicU64 = AtomicU64::new(0);

static SCOPES: LazyLock<Mutex<Vec<Lease>>> = LazyLock::new(|| Mutex::new(Vec::new()));

pub(super) fn insert(query: QueryIr, semantic_ids: Option<Vec<Uuid>>) -> Result<String, String> {
    let mut leases = SCOPES.lock().map_err(|_| "map scope lock poisoned")?;
    let now = Instant::now();
    leases.retain(|lease| now.duration_since(lease.touched) < IDLE_EXPIRY);
    if leases.len() >= SCOPE_CAP
        && let Some((index, _)) = leases
            .iter()
            .enumerate()
            .min_by_key(|(_, lease)| lease.touched)
    {
        leases.remove(index);
    }
    let id = Uuid::new_v4().to_string();
    leases.push(Lease {
        id: id.clone(),
        touched: now,
        scope: MapScope {
            query,
            semantic_ids: semantic_ids.map(Arc::new),
        },
        viewports: Vec::new(),
    });
    Ok(id)
}

pub(super) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

pub(super) fn invalidate() {
    REVISION.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut leases) = SCOPES.lock() {
        for lease in leases.iter_mut() {
            lease.viewports.clear();
        }
    }
}

pub(super) fn cached_markers(id: &str, bounds: [f64; 4], zoom: f64) -> Option<MapMarkers> {
    let mut leases = SCOPES.lock().ok()?;
    let lease = leases.iter_mut().find(|lease| lease.id == id)?;
    lease
        .viewports
        .retain(|entry| entry.stored.elapsed() < Duration::from_secs(2));
    let key = (bounds.map(f64::to_bits), zoom.to_bits());
    lease
        .viewports
        .iter()
        .find(|entry| entry.key == key)
        .map(|entry| entry.markers.clone())
}

pub(super) fn remember_markers(
    id: &str,
    bounds: [f64; 4],
    zoom: f64,
    revision: u64,
    markers: MapMarkers,
) {
    let Ok(mut leases) = SCOPES.lock() else {
        return;
    };
    if REVISION.load(Ordering::Acquire) != revision {
        return;
    }
    let Some(lease) = leases.iter_mut().find(|lease| lease.id == id) else {
        return;
    };
    let key = (bounds.map(f64::to_bits), zoom.to_bits());
    lease
        .viewports
        .retain(|entry| entry.key != key && entry.stored.elapsed() < Duration::from_secs(2));
    // Two responses per bounded scope: at most 32,768 fixed-size markers total.
    if lease.viewports.len() >= 2 {
        lease.viewports.remove(0);
    }
    lease.viewports.push(CachedViewport {
        key,
        stored: Instant::now(),
        markers,
    });
}

pub(super) fn get(id: &str) -> Result<MapScope, String> {
    let mut leases = SCOPES.lock().map_err(|_| "map scope lock poisoned")?;
    let now = Instant::now();
    leases.retain(|lease| now.duration_since(lease.touched) < IDLE_EXPIRY);
    let lease = leases
        .iter_mut()
        .find(|lease| lease.id == id)
        .ok_or("map scope expired; refresh the map")?;
    lease.touched = now;
    Ok(lease.scope.clone())
}

pub(super) fn close(id: &str) -> Result<(), String> {
    SCOPES
        .lock()
        .map_err(|_| "map scope lock poisoned")?
        .retain(|lease| lease.id != id);
    Ok(())
}
