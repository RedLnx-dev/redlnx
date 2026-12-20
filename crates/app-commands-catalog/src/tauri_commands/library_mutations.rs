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

//! Catalog-mutation events for incremental Library reconciliation.
//!
//! Commands emit only after their durable backend write succeeds. The payload
//! names affected domains and identities; it does not carry replacement state
//! or create a general-purpose event bus.

use std::sync::atomic::{AtomicU64, Ordering};

use tauri::Emitter;

pub const LIBRARY_CATALOG_MUTATED: &str = "library-catalog-mutated";

static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMutationPayload {
    pub sequence: u64,
    pub kind: String,
    pub asset_ids: Vec<String>,
    pub paths: Vec<String>,
    pub folder_paths: Vec<String>,
    pub collection_ids: Vec<String>,
    pub timeline: bool,
    pub browse: bool,
    pub covers: bool,
}

impl LibraryMutationPayload {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            ..Self::default()
        }
    }
}

pub fn emit_library_mutation(app: &tauri::AppHandle, mut payload: LibraryMutationPayload) {
    payload.sequence = NEXT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    super::library_map_scope::invalidate();
    super::library::drop_warm_results();
    if payload.timeline && payload.browse {
        super::library::invalidate_facet_vocab();
    } else if payload.browse {
        super::library::invalidate_collection_cards();
    }
    if let Err(error) = app.emit(LIBRARY_CATALOG_MUTATED, payload) {
        tracing::warn!(%error, "library mutation event delivery failed");
    }
}

pub fn emit_library_mutation_after<T, E>(
    app: &tauri::AppHandle,
    result: Result<T, E>,
    payload: impl FnOnce(&T) -> LibraryMutationPayload,
) -> Result<T, E> {
    after_success(result, |value| emit_library_mutation(app, payload(value)))
}

fn after_success<T, E>(result: Result<T, E>, emit: impl FnOnce(&T)) -> Result<T, E> {
    if let Ok(value) = &result {
        emit(value);
    }
    result
}
