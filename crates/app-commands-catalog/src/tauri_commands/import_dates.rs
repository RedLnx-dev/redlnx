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

//! The day each import candidate was taken, read after the stat-only scan with
//! the EXIF parser the catalog registers it with, so the grid's days are the
//! library's. The dates land together, once all are read: a page asked for
//! meanwhile keeps the order the pages before it were cut from.

use std::path::PathBuf;

use rayon::prelude::*;
use redlnx_app::governor::{JobKind, governor};
use tauri::Emitter;
use uuid::Uuid;

use super::library_import::PREFLIGHTS;

const DATES_EVENT: &str = "library-import-dates";
/// Candidates read between two checks that the scan is still open.
const BATCH_SIZE: usize = 256;

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportDates {
    preflight_id: String,
}

#[tauri::command]
pub async fn library_import_dates(
    app: tauri::AppHandle,
    preflight_id: String,
) -> Result<(), String> {
    let id: Uuid = preflight_id
        .parse()
        .map_err(|error| format!("bad preflight id: {error}"))?;
    // An online-only cloud file is not read: reading it downloads it.
    let candidates: Vec<(usize, PathBuf)> = {
        let preflights = PREFLIGHTS
            .lock()
            .map_err(|_| "preflight cache unavailable".to_string())?;
        let Some(cache) = preflights.get(&id) else {
            return Ok(());
        };
        cache
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.wire.available && !item.wire.cloud_only)
            .map(|(index, item)| (index, PathBuf::from(&item.wire.path)))
            .collect()
    };
    let quota = governor().acquire(JobKind::Import).await;
    let dates = tauri::async_runtime::spawn_blocking(move || {
        let pool = redlnx_app::job_runner::build_worker_pool("import-dates", quota.decode_workers)?;
        let _quota = quota;
        let mut dates = Vec::with_capacity(candidates.len());
        for batch in candidates.chunks(BATCH_SIZE) {
            // A closed or replaced scan stops the reading.
            let open = PREFLIGHTS
                .lock()
                .map_err(|_| "preflight cache unavailable".to_string())?
                .contains_key(&id);
            if !open {
                return Ok(None);
            }
            dates.extend(pool.install(|| {
                batch
                    .par_iter()
                    .filter_map(|(index, path)| {
                        let taken = super::ingest_probe::probe_capture_ts(path)?;
                        Some((*index, taken.timestamp_millis()))
                    })
                    .collect::<Vec<_>>()
            }));
        }
        Ok::<_, String>(Some(dates))
    })
    .await
    .map_err(|error| format!("import date task failed: {error}"))??;
    let Some(dates) = dates else {
        return Ok(());
    };
    {
        let mut preflights = PREFLIGHTS
            .lock()
            .map_err(|_| "preflight cache unavailable".to_string())?;
        let Some(cache) = preflights.get_mut(&id) else {
            return Ok(());
        };
        for (index, taken_at) in dates {
            cache.items[index].wire.taken_at = Some(taken_at);
        }
        cache.order = None;
    }
    let _ = app.emit(DATES_EVENT, ImportDates { preflight_id });
    Ok(())
}
