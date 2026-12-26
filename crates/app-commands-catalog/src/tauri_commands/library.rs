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

//! Library commands over `redlnx-catalog` and `redlnx-ml::clip`. The embedded
//! store in the catalog folder (`catalog_dir`) is opened lazily once and
//! shared; the CLIP text tower loads on first search.

use std::{collections::HashSet, path::PathBuf, sync::Arc};

use chrono::{FixedOffset, SecondsFormat};

use redlnx_catalog::{
    FacetFilter, FacetVocab, IngressReport, QueryIr, SortDir, SortKey, SortSpec, Store,
    parse_query, register_paths,
};
use redlnx_core::previews::{
    DEFAULT_WEBP_QUALITY, PreviewPixels, PreviewPurpose, PreviewSource, PreviewStoreSource, resolve,
};
use redlnx_ml::ModelLoadCache;
use redlnx_ml::clip::{ClipTextual, EMBEDDING_GEMMA_MODEL, ensure_text_model_cached, search_model};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

pub use redlnx_app::command_support::library::{
    library_database_url, library_open_failed, library_pool, library_pool_if_open,
    library_preview_large_bytes, library_preview_large_bytes_for, library_store_dir, previews_root,
    shutdown_library,
};

/// The text tower sits in a registered model cache, so memory pressure can
/// reclaim it while idle and the next search loads it again. One cache per
/// search model: switching the model in Settings never answers a query with
/// the other model's tower.
fn clip_text_slot(model: &str) -> &'static std::sync::OnceLock<ModelLoadCache<ClipTextual>> {
    static SIGLIP: std::sync::OnceLock<ModelLoadCache<ClipTextual>> = std::sync::OnceLock::new();
    static GEMMA: std::sync::OnceLock<ModelLoadCache<ClipTextual>> = std::sync::OnceLock::new();
    if model == EMBEDDING_GEMMA_MODEL {
        &GEMMA
    } else {
        &SIGLIP
    }
}

fn clip_text_cache(model: &str) -> &'static ModelLoadCache<ClipTextual> {
    clip_text_slot(model)
        .get_or_init(|| ModelLoadCache::in_family(redlnx_ml::SEARCH_MODEL_FAMILY, None))
}

/// Residency of a search text tower without loading or initializing its slot.
pub fn clip_text_status(model: &str) -> redlnx_ml::ModelLoadStatus {
    clip_text_slot(model).get().map_or(
        redlnx_ml::ModelLoadStatus::NotStarted,
        ModelLoadCache::status,
    )
}
/// One text-tower load at a time: concurrent first searches share one weight
/// check (or download) and one session build.
static CLIP_LOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static SIMILAR_QUERY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Facet vocabulary (DISTINCT make/model/lens + keywords), loaded lazily and
/// cached until [`invalidate_facet_vocab`]: an import or a keyword edit must
/// invalidate it or the parser reads stale names.
static VOCAB: std::sync::RwLock<Option<std::sync::Arc<FacetVocab>>> = std::sync::RwLock::new(None);
/// Collection cards are immutable between catalog mutation events. The warmup
/// fills this cache so entering collection mode does not repeat the subtree query.
struct CollectionCardCache {
    generation: u64,
    cards: Option<std::sync::Arc<Vec<redlnx_catalog::CollectionCard>>>,
}

static COLLECTION_CARDS: std::sync::RwLock<CollectionCardCache> =
    std::sync::RwLock::new(CollectionCardCache {
        generation: 0,
        cards: None,
    });
static COLLECTION_CARDS_LOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// The suggestions of the last search text: the grid pages a search by
/// re-running it, and every page would pay the folder and keyword scans again.
/// Valid for one card-cache generation and [`SUGGESTIONS_TTL`].
struct SearchSuggestions {
    text: String,
    generation: u64,
    at: std::time::Instant,
    collections: Vec<redlnx_catalog::CollectionCard>,
    folders: Vec<redlnx_catalog::FolderCount>,
    keywords: Vec<redlnx_catalog::KeywordCount>,
}

static SEARCH_SUGGESTIONS: std::sync::Mutex<Option<SearchSuggestions>> =
    std::sync::Mutex::new(None);
const SUGGESTIONS_TTL: std::time::Duration = std::time::Duration::from_secs(60);
/// Last executed IR — what "save as smart collection" persists by default.
static LAST_IR: std::sync::Mutex<Option<QueryIr>> = std::sync::Mutex::new(None);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibrarySearchStatusEvent {
    request_id: String,
    status: &'static str,
}

fn emit_search_status(app: &tauri::AppHandle, request_id: &str, status: &'static str) {
    let _ = app.emit(
        "library-search-status",
        LibrarySearchStatusEvent {
            request_id: request_id.to_string(),
            status,
        },
    );
}

pub(crate) async fn clip_engine(
    app: &tauri::AppHandle,
    model: &'static str,
    request_id: Option<&str>,
    allow_download: bool,
) -> Result<Arc<ClipTextual>, String> {
    if let Some(engine) = clip_text_cache(model).loaded() {
        return Ok(engine);
    }
    let _load = CLIP_LOAD.lock().await;
    if let Some(engine) = clip_text_cache(model).loaded() {
        return Ok(engine);
    }
    if let Some(request_id) = request_id {
        emit_search_status(app, request_id, "loading_model");
    }
    let handle = app.clone();
    let request_id = request_id.map(str::to_owned);
    // The weight check, and a download when allowed, run before the device
    // token: the token covers the session build only.
    let model_dir = tauri::async_runtime::spawn_blocking(move || {
        if !redlnx_ml::clip::text_model_present(model)
            && let Some(request_id) = request_id.as_deref()
        {
            emit_search_status(&handle, request_id, "downloading_model");
        }
        if allow_download {
            // The same event as the indexing pass's download, so the transfer
            // shows in the jobs panel.
            let downloading = std::cell::Cell::new(false);
            let fetched = ensure_text_model_cached(model, &|progress| {
                downloading.set(true);
                let _ = handle.emit(super::library_ingest::MODEL_DOWNLOAD_EVENT, Some(progress));
            });
            if downloading.get() {
                let _ = handle.emit(
                    super::library_ingest::MODEL_DOWNLOAD_EVENT,
                    None::<redlnx_ml::download::InstallProgress>,
                );
            }
            fetched
        } else {
            redlnx_ml::clip::ensure_text_model_cached_offline(model)
        }
        .map_err(|error| format!("CLIP weights unavailable: {error}"))
    })
    .await
    .map_err(|error| format!("CLIP weights task failed: {error}"))??;
    redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::InteractiveInference)
        .await
        .spawn_blocking("search-model-load", move |_| {
            clip_text_cache(model)
                .get_or_load(|| {
                    ClipTextual::load(&model_dir)
                        .map_err(|error| format!("CLIP text tower failed to load: {error}"))
                })
                .map(|loaded| loaded.model)
        })
        .await
        .map_err(|error| format!("CLIP load task failed: {error}"))?
}

/// The textual tower off the async executor: `embed_text` is synchronous ONNX
/// work, so it needs both a blocking context and the stack that
/// [`redlnx_ml::spawn_onnx_inference_thread`] gives it.
async fn embed_query_text(engine: Arc<ClipTextual>, text: &str) -> Result<Vec<f32>, String> {
    let text = text.to_string();
    redlnx_app::governor::governor()
        .acquire(redlnx_app::governor::JobKind::InteractiveInference)
        .await
        .spawn_blocking("search-text-inference", move |_| {
            redlnx_ml::spawn_onnx_inference_thread("library-clip-text", move || {
                engine.embed_text(&text)
            })
            .map_err(|error| format!("query embedding thread: {error}"))?
            .join()
            .map_err(|_| "query embedding thread panicked".to_string())?
            .map_err(|error| format!("query embedding failed: {error}"))
        })
        .await
        .map_err(|error| format!("query embedding task failed: {error}"))?
}

/// Bounded cache of the query text embedding, keyed by model identity and
/// normalized text, independent of the index/catalog generation: a rebuilt
/// index or a repeated query does not re-run the text tower. Candidate
/// retrieval is cached separately.
fn text_embedding_cache() -> &'static TextEmbeddingCache {
    static CACHE: std::sync::OnceLock<TextEmbeddingCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

type TextEmbeddingCache = std::sync::Mutex<Vec<(String, Vec<f32>)>>;

/// Keep the cache bounded by entry count (a 768-f32 entry is ~3 KiB, so a
/// handful of entries is a few tens of KiB).
const TEXT_EMBEDDING_CACHE_CAP: usize = 8;

async fn query_text_embedding(
    app: &tauri::AppHandle,
    model: &'static str,
    request_id: Option<&str>,
    text: &str,
) -> Result<Vec<f32>, String> {
    let key = format!("{}|{}", model, text.trim());
    if let Ok(cache) = text_embedding_cache().lock()
        && let Some((_, embedding)) = cache.iter().find(|(cached, _)| cached == &key)
    {
        // A cache hit skips even loading the model, so a repeated scroll never
        // touches the textual tower.
        return Ok(embedding.clone());
    }
    let engine = clip_engine(app, model, request_id, true).await?;
    let embedding = embed_query_text(engine, text).await?;
    if let Ok(mut cache) = text_embedding_cache().lock() {
        if cache.len() >= TEXT_EMBEDDING_CACHE_CAP {
            cache.remove(0);
        }
        cache.push((key, embedding.clone()));
    }
    Ok(embedding)
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryStatus {
    pub store_exists: bool,
    pub asset_count: i64,
    pub embedded_count: i64,
}

#[tauri::command]
pub async fn library_status() -> Result<LibraryStatus, String> {
    let _timing = super::library_timing::PhaseTimer::start("status");
    // A missing cluster must not be created by a status probe.
    if !library_store_dir().join("data").exists() {
        return Ok(LibraryStatus {
            store_exists: false,
            asset_count: 0,
            embedded_count: 0,
        });
    }
    let pool = library_pool().await?;
    let store = Store::new(pool.clone());
    // Display total: O(1) planner estimate; fall back to an exact count only when
    // stats are missing (fresh import, pre-ANALYZE) so the empty-state check
    // never mistakes an unanalyzed store for zero assets.
    let estimate = store
        .estimate_asset_count()
        .await
        .map_err(|error| error.to_string())?;
    let asset_count = if estimate > 0 {
        estimate
    } else {
        store
            .count_assets()
            .await
            .map_err(|error| error.to_string())?
    };
    Ok(LibraryStatus {
        store_exists: true,
        asset_count,
        embedded_count: store
            .count_embeddings(search_model())
            .await
            .map_err(|error| error.to_string())?,
    })
}

#[tauri::command]
pub async fn library_buckets(
    facets: Option<FacetFilter>,
    granularity: Option<redlnx_catalog::BucketGranularity>,
    direction: Option<SortDir>,
) -> Result<Vec<redlnx_catalog::MonthBucket>, String> {
    let _timing = super::library_timing::PhaseTimer::start("buckets");
    let whole_catalog = facets
        .as_ref()
        .is_none_or(|facets| *facets == FacetFilter::default())
        && matches!(
            granularity.unwrap_or_default(),
            redlnx_catalog::BucketGranularity::Month
        )
        && direction.unwrap_or_default() == SortDir::default();
    if whole_catalog && let Some(buckets) = take_warm(&WARM_BUCKETS) {
        return Ok(buckets);
    }
    let store = Store::new(library_pool().await?);
    store
        .list_time_buckets(
            &relational_scope(&store, facets).await?,
            granularity.unwrap_or_default(),
            direction.unwrap_or_default(),
        )
        .await
        .map_err(|error| error.to_string())
}

/// The warmup's first-paint answers (whole-catalog buckets, folder tree),
/// handed once to the window's identical first request instead of computing
/// them twice (~1 s each on 285k photos). A catalog mutation drops them; they
/// expire after [`WARM_HANDOFF`].
type WarmSlot<T> = std::sync::Mutex<Option<(std::time::Instant, T)>>;
static WARM_BUCKETS: WarmSlot<Vec<redlnx_catalog::MonthBucket>> = std::sync::Mutex::new(None);
static WARM_FOLDER_TREE: WarmSlot<Vec<redlnx_catalog::FolderCount>> = std::sync::Mutex::new(None);
const WARM_HANDOFF: std::time::Duration = std::time::Duration::from_secs(60);

fn take_warm<T>(slot: &WarmSlot<T>) -> Option<T> {
    let (at, value) = slot.lock().ok()?.take()?;
    (at.elapsed() < WARM_HANDOFF).then_some(value)
}

fn keep_warm<T>(slot: &WarmSlot<T>, value: T) {
    if let Ok(mut guard) = slot.lock() {
        *guard = Some((std::time::Instant::now(), value));
    }
}

pub(crate) fn drop_warm_results() {
    drop(take_warm(&WARM_BUCKETS));
    drop(take_warm(&WARM_FOLDER_TREE));
}

/// Warmup steps: compute the first-paint answer and keep it for the window.
pub(crate) async fn warm_buckets() -> Result<(), String> {
    keep_warm(&WARM_BUCKETS, library_buckets(None, None, None).await?);
    Ok(())
}

pub(crate) async fn warm_folder_tree() -> Result<(), String> {
    keep_warm(&WARM_FOLDER_TREE, library_folder_tree().await?);
    Ok(())
}

#[tauri::command]
pub async fn library_bucket_assets(
    year_month: String,
    cursor: Option<redlnx_catalog::AssetCursor>,
    limit: Option<i64>,
    facets: Option<FacetFilter>,
    direction: Option<SortDir>,
) -> Result<redlnx_catalog::BucketPage, String> {
    let _timing = cursor
        .is_none()
        .then(|| super::library_timing::PhaseTimer::start("bucket_assets_first_page"));
    let store = Store::new(library_pool().await?);
    store
        .assets_for_time_bucket(
            &year_month,
            cursor,
            limit.unwrap_or(DEFAULT_BUCKET_PAGE),
            &relational_scope(&store, facets).await?,
            direction.unwrap_or_default(),
        )
        .await
        .map_err(|error| error.to_string())
}

/// The facets a timeline or a paged scope runs on: a scope to a smart
/// collection becomes the relational part of its saved query.
async fn relational_scope(
    store: &Store,
    facets: Option<FacetFilter>,
) -> Result<FacetFilter, String> {
    let scope = QueryIr {
        facets: facets.unwrap_or_default(),
        ..QueryIr::default()
    };
    Ok(store
        .resolve_smart_scope(&scope)
        .await
        .map_err(|error| error.to_string())?
        .facets)
}

/// First-view page size for a month bucket. Bounded so a huge month never
/// loads as one unbounded query; the grid pages the rest on scroll by cursor.
const DEFAULT_BUCKET_PAGE: i64 = 500;

pub(crate) use super::ingest_probe::probe_photo as exif_probe;

/// Register photos/folders in place, without copying. The walk and EXIF run on
/// a blocking thread with its own pool and runtime: sqlx 0.9 pins connection
/// workers to their creating runtime.
#[tauri::command]
pub async fn library_import_paths(
    app: tauri::AppHandle,
    paths: Vec<String>,
) -> Result<IngressReport, String> {
    let database_url = library_database_url().await?;
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| format!("ingress runtime: {error}"))?;
        let pool = runtime
            .block_on(redlnx_catalog::PgPool::connect(&database_url))
            .map_err(|error| format!("ingress pool: {error}"))?;
        let inputs: Vec<std::path::PathBuf> =
            paths.into_iter().map(std::path::PathBuf::from).collect();
        let report = runtime
            .block_on(register_paths(&pool, &inputs, exif_probe, |done, total| {
                if done % 25 == 0 || done == total {
                    let _ = app.emit(
                        "library-ingress-progress",
                        serde_json::json!({ "done": done, "total": total }),
                    );
                }
            }))
            .map_err(|error| format!("ingress failed: {error}"))?;
        drop_warm_results();
        if report.added > 0 || report.refreshed > 0 {
            invalidate_facet_vocab();
        }
        if report.added > 0
            && let Err(error) = runtime.block_on(Store::new(pool.clone()).refresh_asset_estimate())
        {
            tracing::warn!(%error, "in-place registration left the library total on a stale estimate");
        }
        runtime.block_on(pool.close());
        // New or drifted rows sit in the fingerprint queue: kick the backfill,
        // whose relink sweep folds moved-file duplicates back onto their
        // assets. Best-effort: a running backfill drains the same queue.
        if report.added > 0 || report.refreshed > 0 {
            let _ = super::library_fingerprint::start_backfill(app.clone(), database_url.clone());
        }
        Ok(report)
    })
    .await
    .map_err(|error| format!("ingress task failed: {error}"))?
}

/// Keep a bounded sample as well as file times. A replacement on a share
/// can have the same size and timestamp as the file it replaced.
fn editor_stamp(path: &std::path::Path) -> std::io::Result<String> {
    let metadata = std::fs::metadata(path)?;
    let signature = redlnx_core::content_identity::ends_signature(path)?;
    let digest = redlnx_common::fingerprint::tag_fingerprint(&signature);
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (metadata.ino(), metadata.ctime(), metadata.ctime_nsec())
    };
    #[cfg(windows)]
    let identity = metadata.created().ok();
    Ok(format!(
        "{digest}:{identity:?}:{:?}",
        metadata.modified().ok()
    ))
}

/// A saved copy stays attached to its catalog asset across renames. Only
/// acknowledge a new stamp once the catalog and its previews are invalidated.
#[tauri::command]
pub async fn library_refresh_files(
    app: tauri::AppHandle,
    asset_ids: Vec<uuid::Uuid>,
    stamps: std::collections::HashMap<String, String>,
) -> Result<std::collections::HashMap<String, String>, String> {
    let store = Store::new(library_pool().await?);
    let targets = store
        .catalog_file_targets(&asset_ids)
        .await
        .map_err(|e| e.to_string())?;
    let (mut stamps, changed) = tauri::async_runtime::spawn_blocking(move || {
        let mut changed = Vec::new();
        for target in targets {
            let path = std::path::Path::new(&target.path);
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tiff"))
            {
                continue;
            }
            let stamp = match editor_stamp(path) {
                Ok(stamp) => stamp,
                Err(error) => {
                    tracing::debug!(path = %path.display(), %error, "editor copy unavailable");
                    continue;
                }
            };
            let id = target.asset_id.to_string();
            if stamps.get(&id) != Some(&stamp) {
                changed.push((
                    id,
                    stamp,
                    target.file_id,
                    redlnx_catalog::file_stat(path),
                    target.path,
                ));
            }
        }
        (stamps, changed)
    })
    .await
    .map_err(|error| format!("file check failed: {error}"))?;
    if changed.is_empty() {
        return Ok(stamps);
    }
    for (id, stamp, file, stat, path) in changed {
        store
            .requeue_drifted_file(file, stat)
            .await
            .map_err(|error| error.to_string())?;
        redlnx_core::preview_store::remove(&previews_root(), &id);
        app.emit(
            "library-preview-updated",
            serde_json::json!({ "assetId": id, "photoPath": path }),
        )
        .map_err(|error| error.to_string())?;
        stamps.insert(id, stamp);
    }
    drop_warm_results();
    if !super::library_fingerprint::is_running() {
        super::library_fingerprint::start_backfill(app, library_database_url().await?)?;
    }
    Ok(stamps)
}

#[tauri::command]
pub async fn library_folder_tree() -> Result<Vec<redlnx_catalog::FolderCount>, String> {
    let _timing = super::library_timing::PhaseTimer::start("folder_tree");
    if let Some(folders) = take_warm(&WARM_FOLDER_TREE) {
        return Ok(folders);
    }
    let pool = library_pool().await?;
    Store::new(pool)
        .folder_summary()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_collection_tree() -> Result<Vec<redlnx_catalog::CollectionNode>, String> {
    let _timing = super::library_timing::PhaseTimer::start("collection_tree");
    let pool = library_pool().await?;
    Store::new(pool)
        .collection_tree()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_collection_cards() -> Result<Vec<redlnx_catalog::CollectionCard>, String> {
    let _timing = super::library_timing::PhaseTimer::start("collection_cards");
    if let Ok(guard) = COLLECTION_CARDS.read()
        && let Some(cards) = guard.cards.as_ref()
    {
        return Ok(cards.as_ref().clone());
    }
    let _load = COLLECTION_CARDS_LOAD.lock().await;
    let generation = if let Ok(guard) = COLLECTION_CARDS.read() {
        if let Some(cards) = guard.cards.as_ref() {
            return Ok(cards.as_ref().clone());
        }
        Some(guard.generation)
    } else {
        None
    };
    let pool = library_pool().await?;
    let cards = Store::new(pool)
        .collection_cards()
        .await
        .map_err(|error| error.to_string())?;
    if let (Some(generation), Ok(mut guard)) = (generation, COLLECTION_CARDS.write())
        && guard.generation == generation
    {
        guard.cards = Some(std::sync::Arc::new(cards.clone()));
    }
    Ok(cards)
}

type Suggestions = (
    Vec<redlnx_catalog::CollectionCard>,
    Vec<redlnx_catalog::FolderCount>,
    Vec<redlnx_catalog::KeywordCount>,
);

/// Collections, folders and keywords whose name holds `text`. Collections come
/// from the cached cards; folders and keywords are queried once per text.
async fn search_suggestions(store: &Store, text: &str) -> Result<Suggestions, String> {
    let generation = COLLECTION_CARDS.read().map(|guard| guard.generation).ok();
    if let Ok(guard) = SEARCH_SUGGESTIONS.lock()
        && let Some(hit) = guard.as_ref().filter(|hit| {
            hit.text == text
                && Some(hit.generation) == generation
                && hit.at.elapsed() < SUGGESTIONS_TTL
        })
    {
        return Ok((
            hit.collections.clone(),
            hit.folders.clone(),
            hit.keywords.clone(),
        ));
    }
    let (cards, folders, keywords) = tokio::try_join!(
        library_collection_cards(),
        async {
            store
                .search_folder_counts(text, SUGGESTION_LIMIT)
                .await
                .map_err(|error| error.to_string())
        },
        async {
            store
                .search_keyword_counts(text, SUGGESTION_LIMIT)
                .await
                .map_err(|error| error.to_string())
        },
    )?;
    let collections =
        redlnx_catalog::store::collection_card_suggestions(&cards, text, SUGGESTION_LIMIT as usize);
    if let (Some(generation), Ok(mut guard)) = (generation, SEARCH_SUGGESTIONS.lock()) {
        *guard = Some(SearchSuggestions {
            text: text.to_string(),
            generation,
            at: std::time::Instant::now(),
            collections: collections.clone(),
            folders: folders.clone(),
            keywords: keywords.clone(),
        });
    }
    Ok((collections, folders, keywords))
}

pub(crate) fn invalidate_collection_cards() {
    if let Ok(mut guard) = COLLECTION_CARDS.write() {
        guard.generation = guard.generation.wrapping_add(1);
        guard.cards = None;
    }
}

/// Store-first grid thumbnail resolved through the core preview contract.
/// When `variant_id` names a virtual copy that already has a published preview,
/// serves it directly; otherwise falls back to the master asset's thumbnail.
#[tauri::command]
pub async fn library_thumbnail(
    asset_id: String,
    variant_id: Option<String>,
) -> Result<Vec<u8>, String> {
    let timing = super::library_timing::ThumbnailTimer::start();
    let result = async {
        let root = previews_root();
        if let Some(variant_id) = variant_id.filter(|id| !id.is_empty()) {
            let variant_uuid: uuid::Uuid = variant_id
                .parse()
                .map_err(|error| format!("bad variant id: {error}"))?;
            let vid = variant_uuid.to_string();
            let copy_root = root.clone();
            if let Some(bytes) = tauri::async_runtime::spawn_blocking(move || {
                redlnx_core::preview_store::read_bytes(
                    &copy_root,
                    &vid,
                    redlnx_core::preview_store::Tier::Thumb,
                    false,
                )
            })
            .await
            .map_err(|error| format!("thumbnail task failed: {error}"))?
            {
                return Ok(bytes);
            }
        }
        let pool = library_pool().await?;
        let asset_id: uuid::Uuid = asset_id
            .parse()
            .map_err(|error| format!("bad asset id: {error}"))?;
        let path = Store::new(pool.clone())
            .primary_path(asset_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "asset has no file".to_string())?;
        let id = asset_id.to_string();
        tauri::async_runtime::spawn_blocking(move || {
            let source =
                PreviewSource::new(std::path::Path::new(&path)).with_store(PreviewStoreSource {
                    root: &root,
                    asset_id: &id,
                    quality: DEFAULT_WEBP_QUALITY,
                    large_cap_bytes: 0,
                });
            let PreviewPixels::Encoded { bytes, .. } =
                resolve(source, PreviewPurpose::Grid).map_err(|error| error.to_string())?
            else {
                return Err("stored grid preview resolved to unencoded pixels".to_string());
            };
            Ok(bytes)
        })
        .await
        .map_err(|error| format!("thumbnail task failed: {error}"))?
    }
    .await;
    timing.finish(result.is_ok());
    if let Err(error) = &result {
        tracing::warn!(%asset_id, %error, "library thumbnail failed");
    }
    result
}

/// [`library_asset_details`] for a photo known only by path (the develop
/// screen opens on a path).
#[tauri::command]
pub async fn library_asset_details_for_path(
    path: String,
) -> Result<Option<redlnx_catalog::AssetDetails>, String> {
    let pool = library_pool().await?;
    let store = Store::new(pool);
    let ids = store
        .asset_ids_for_paths(std::slice::from_ref(&path))
        .await
        .map_err(|error| error.to_string())?;
    let Some(asset_id) = ids.get(&path).copied() else {
        return Ok(None);
    };
    store
        .asset_details(asset_id)
        .await
        .map_err(|error| error.to_string())
}

/// Aggregated single-asset details for the viewer info panel: one catalog
/// query (file, metadata, ratings, keyword and collection names).
#[tauri::command]
pub async fn library_asset_details(
    asset_id: String,
) -> Result<redlnx_catalog::AssetDetails, String> {
    let pool = library_pool().await?;
    let asset_id: uuid::Uuid = asset_id
        .parse()
        .map_err(|error| format!("bad asset id: {error}"))?;
    Store::new(pool)
        .asset_details(asset_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "asset not found".to_string())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarPhotosResult {
    pub indexed: bool,
    pub photos: Vec<redlnx_catalog::AssetCard>,
}

type SimilarRetrieval<'a> = std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = std::result::Result<
                    Option<Vec<(uuid::Uuid, f64)>>,
                    redlnx_catalog::CatalogError,
                >,
            > + Send
            + 'a,
    >,
>;

/// Viewer "Similar" strip: cosine-nearest neighbours of an asset's CLIP
/// embedding (HNSW), excluding itself, in distance order. `k` defaults to 12
/// (clamped 1..=64). `mode = "elsewhere"` also excludes the source's
/// collections and their subtrees. A missing source embedding is reported.
#[tauri::command]
pub async fn similar_photos(
    asset_id: String,
    k: Option<i64>,
    mode: Option<String>,
) -> Result<SimilarPhotosResult, String> {
    let pool = library_pool().await?;
    let asset_id: uuid::Uuid = asset_id
        .parse()
        .map_err(|error| format!("bad asset id: {error}"))?;
    let k = k.unwrap_or(12).clamp(1, 64);
    let elsewhere = matches!(mode.as_deref(), Some("elsewhere"));
    let store = Store::new(pool);
    if !store
        .similar_index_ready(search_model())
        .await
        .map_err(|error| error.to_string())?
    {
        return Ok(SimilarPhotosResult {
            indexed: false,
            photos: Vec::new(),
        });
    }
    let _permit = SIMILAR_QUERY
        .try_acquire()
        .map_err(|_| "a similar-photo query is already running".to_string())?;
    let retrieval: SimilarRetrieval<'_> = if elsewhere {
        Box::pin(store.similar_by_asset_outside_collections(search_model(), asset_id, k))
    } else {
        Box::pin(store.similar_by_asset(search_model(), asset_id, k))
    };
    let Some(ranked) = tokio::time::timeout(std::time::Duration::from_secs(2), retrieval)
        .await
        .map_err(|_| {
            "similar-photo query timed out while the embedding index was unavailable".to_string()
        })?
        .map_err(|error| error.to_string())?
    else {
        return Ok(SimilarPhotosResult {
            indexed: false,
            photos: Vec::new(),
        });
    };
    let ids: Vec<uuid::Uuid> = ranked.iter().map(|(id, _)| *id).collect();
    let cards = store
        .asset_cards_by_ids(&ids)
        .await
        .map_err(|error| error.to_string())?;
    // asset_cards_by_ids returns arbitrary order — re-key into distance rank.
    let mut by_asset: std::collections::HashMap<uuid::Uuid, Vec<redlnx_catalog::AssetCard>> =
        std::collections::HashMap::with_capacity(ids.len());
    for card in cards {
        by_asset.entry(card.asset_id).or_default().push(card);
    }
    Ok(SimilarPhotosResult {
        indexed: true,
        photos: ranked
            .into_iter()
            .flat_map(|(id, _)| by_asset.remove(&id).unwrap_or_default())
            .collect(),
    })
}

/// On-demand large viewer preview resolved through the core preview contract.
#[tauri::command]
pub async fn library_preview_large(
    asset_id: String,
    variant_id: Option<String>,
) -> Result<Vec<u8>, String> {
    library_preview_large_bytes_for(asset_id, variant_id).await
}

/// The encoded viewer preview of `asset_id`, as the library viewer shows it.

#[derive(Debug, Clone, Serialize)]
pub struct LibrarySearchHit {
    #[serde(flatten)]
    pub card: redlnx_catalog::AssetCard,
    pub distance: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LibrarySearchResponse {
    pub hits: Vec<LibrarySearchHit>,
    pub total: Option<i64>,
    pub collections: Vec<redlnx_catalog::CollectionCard>,
    pub folders: Vec<redlnx_catalog::FolderCount>,
    pub keywords: Vec<redlnx_catalog::KeywordCount>,
    /// The color label a word of the text names ("rosso", "red"): offered as
    /// a suggestion, because the word itself searches as text.
    pub color_label: Option<i32>,
    /// What the parser understood — the UI renders it as chips so the parsing
    /// is always visible and eye-checkable.
    pub parsed: QueryIr,
}

/// Execute one IR: non-empty residual → CLIP + hybrid (distance order);
/// empty residual → relational-only (capture order, no embedding join — a
/// partial ingest must not restrict relational results).
///
/// `sort` orders the file block. Relational branch: in SQL, so a growing limit
/// pages the sorted set. Semantic branch: the match set stays the top-`limit`
/// nearest and is sorted after the cards are joined; a growing limit
/// interleaves new photos deterministically (same limit and seed, same view).
async fn execute_ir(
    app: &tauri::AppHandle,
    request_id: Option<&str>,
    ir: &QueryIr,
    sort: Option<&SortSpec>,
    offset: i64,
    include_total: bool,
) -> Result<(Vec<LibrarySearchHit>, Option<i64>), String> {
    let pool = library_pool().await?;
    let store = Store::new(pool.clone());
    let ir = &store
        .resolve_smart_scope(ir)
        .await
        .map_err(|error| error.to_string())?;
    let restricted_ids =
        (ir.facets.missing == Some(true)).then(super::library_file_ops::known_missing_asset_ids);

    let ranked: Vec<(uuid::Uuid, f64)> = if ir.is_relational_only() {
        let ids = if let Some(asset_ids) = restricted_ids.as_deref() {
            store
                .relational_query_page_for_assets(&ir.facets, ir.limit, offset, sort, asset_ids)
                .await
        } else {
            store
                .relational_query_page(&ir.facets, ir.limit, offset, sort)
                .await
        }
        .map_err(|error| error.to_string())?;
        ids.into_iter().map(|id| (id, 0.0)).collect()
    } else {
        if offset > 0 {
            return Err("offset paging is available only for relational scopes".to_string());
        }
        semantic_query_ids(app, request_id, &store, ir, restricted_ids.as_deref()).await?
    };

    let ids: Vec<uuid::Uuid> = ranked.iter().map(|(id, _)| *id).collect();
    let cards = store
        .asset_cards_by_ids(&ids)
        .await
        .map_err(|error| error.to_string())?;
    // Grouped once instead of scanned per rank: the list is the whole page and
    // a linear search inside the loop is quadratic on a large result set.
    let mut by_asset: std::collections::HashMap<uuid::Uuid, Vec<redlnx_catalog::AssetCard>> =
        std::collections::HashMap::with_capacity(ids.len());
    for card in cards {
        by_asset.entry(card.asset_id).or_default().push(card);
    }
    let mut hits: Vec<LibrarySearchHit> = ranked
        .into_iter()
        .flat_map(|(id, distance)| {
            by_asset
                .remove(&id)
                .unwrap_or_default()
                .into_iter()
                .map(move |card| LibrarySearchHit { card, distance })
        })
        .collect();
    if !ir.is_relational_only()
        && let Some(sort) = sort
    {
        sort_hits(&mut hits, sort);
    }
    let total = if include_total && ir.is_relational_only() {
        let count = if let Some(asset_ids) = restricted_ids.as_deref() {
            store
                .relational_count_for_assets(&ir.facets, asset_ids)
                .await
        } else {
            store.relational_count(&ir.facets).await
        }
        .map_err(|error| error.to_string())?;
        Some(count)
    } else {
        None
    };
    Ok((hits, total))
}

/// Shared semantic candidate policy for grid cards and geographic summaries.
pub(super) async fn semantic_query_ids(
    app: &tauri::AppHandle,
    request_id: Option<&str>,
    store: &Store,
    ir: &QueryIr,
    restricted_ids: Option<&[uuid::Uuid]>,
) -> Result<Vec<(uuid::Uuid, f64)>, String> {
    let model = search_model();
    let embedding = query_text_embedding(app, model, request_id, &ir.residual_text).await;
    rank_candidates(store, ir, restricted_ids, model, embedding).await
}

/// The candidates of a text search, given the embedding of its text or why
/// there is none. A text that is only a keyword name needs none: its tagged
/// photos answer it.
async fn rank_candidates(
    store: &Store,
    ir: &QueryIr,
    restricted_ids: Option<&[uuid::Uuid]>,
    model: &'static str,
    embedding: Result<Vec<f32>, String>,
) -> Result<Vec<(uuid::Uuid, f64)>, String> {
    let semantic = match embedding {
        Ok(query) => if let Some(asset_ids) = restricted_ids {
            store
                .hybrid_nearest_for_assets(&ir.facets, model, &query, ir.limit, asset_ids)
                .await
        } else {
            store
                .hybrid_nearest(&ir.facets, model, &query, ir.limit)
                .await
        }
        .map_err(|error| error.to_string())?,
        Err(error) if is_keyword_name(ir) || !ir.facets.iptc_matches.is_empty() => {
            tracing::warn!(%error, "search without the semantic model: tagged and IPTC photos only");
            store
                .iptc_page(&ir.facets, ir.limit, restricted_ids)
                .await
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|id| (id, 0.0))
                .collect()
        }
        Err(error) => return Err(error),
    };
    let Some(keyword) = ir.keyword_boost.as_deref() else {
        return Ok(semantic);
    };

    // Keyword-tagged photos lead (relational, so photos without an embedding
    // still appear); the semantic hits follow without repeats. The union is
    // cut at the same limit, so growing it pages exactly like a plain search.
    let tagged_facets = FacetFilter {
        keyword: Some(keyword.to_string()),
        ..ir.facets.clone()
    };
    let tagged = if let Some(asset_ids) = restricted_ids {
        store
            .relational_query_page_for_assets(&tagged_facets, ir.limit, 0, None, asset_ids)
            .await
    } else {
        store
            .relational_query_page(&tagged_facets, ir.limit, 0, None)
            .await
    }
    .map_err(|error| error.to_string())?;
    let tagged_set: std::collections::HashSet<uuid::Uuid> = tagged.iter().copied().collect();
    let limit = ir
        .limit
        .clamp(1, redlnx_catalog::store::STABLE_SEMANTIC_PAGE_CAP) as usize;
    Ok(tagged
        .into_iter()
        .map(|id| (id, 0.0))
        .chain(
            semantic
                .into_iter()
                .filter(|(id, _)| !tagged_set.contains(id)),
        )
        .take(limit)
        .collect())
}

/// The whole text left for the semantic model is the name of a keyword.
fn is_keyword_name(ir: &QueryIr) -> bool {
    ir.keyword_boost
        .as_deref()
        .is_some_and(|name| name.to_lowercase() == ir.residual_text.trim().to_lowercase())
}

fn basename_lower(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_lowercase()
}

/// Deterministic per-seed rank for the Random key (semantic branch — the
/// relational branch shuffles in SQL): same seed → same permutation, so
/// pagination inside one shuffle stays stable.
fn shuffle_rank(seed: i64, id: &uuid::Uuid) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut hasher);
    id.hash(&mut hasher);
    hasher.finish()
}

/// Order the semantic hit set by the requested key (asset-id tie-break keeps
/// equal keys stable across limit growth).
fn sort_hits(hits: &mut [LibrarySearchHit], sort: &SortSpec) {
    let ascending = sort.dir == SortDir::Asc;
    match sort.key {
        SortKey::Date => hits.sort_by(|a, b| {
            let ord = a
                .card
                .capture_ts
                .cmp(&b.card.capture_ts)
                .then(a.card.asset_id.cmp(&b.card.asset_id));
            if ascending { ord } else { ord.reverse() }
        }),
        SortKey::Name => hits.sort_by(|a, b| {
            let ord = basename_lower(&a.card.path)
                .cmp(&basename_lower(&b.card.path))
                .then(a.card.asset_id.cmp(&b.card.asset_id));
            if ascending { ord } else { ord.reverse() }
        }),
        SortKey::Rating => hits.sort_by(|a, b| {
            let ord = a
                .card
                .rating
                .unwrap_or(0)
                .cmp(&b.card.rating.unwrap_or(0))
                .then(a.card.asset_id.cmp(&b.card.asset_id));
            if ascending { ord } else { ord.reverse() }
        }),
        SortKey::Random => hits.sort_by_key(|hit| shuffle_rank(sort.seed, &hit.card.asset_id)),
    }
}

pub(super) async fn facet_vocab() -> Result<std::sync::Arc<FacetVocab>, String> {
    if let Ok(guard) = VOCAB.read()
        && let Some(vocab) = guard.as_ref()
    {
        return Ok(vocab.clone());
    }
    let pool = library_pool().await?;
    let vocab = std::sync::Arc::new(
        FacetVocab::load(&Store::new(pool))
            .await
            .map_err(|error| format!("facet vocabulary load failed: {error}"))?,
    );
    if let Ok(mut guard) = VOCAB.write() {
        *guard = Some(vocab.clone());
    }
    Ok(vocab)
}

/// Drop the cached vocabulary so the next search reloads it.
pub(crate) fn invalidate_facet_vocab() {
    if let Ok(mut guard) = VOCAB.write() {
        *guard = None;
    }
    invalidate_collection_cards();
}

#[derive(Debug, Clone, Serialize)]
pub struct FacetVocabInfo {
    pub makes: Vec<String>,
    pub models: Vec<String>,
    pub lenses: Vec<String>,
    pub keywords: Vec<String>,
}

/// Facet vocabulary for the smart-filter composition UI — the SAME lists the
/// parser matches against, read from the catalog: one name per maker, camera
/// and lens, whatever the spellings its photos carry.
#[tauri::command]
pub async fn library_facet_vocab() -> Result<FacetVocabInfo, String> {
    let vocab = facet_vocab().await?;
    Ok(FacetVocabInfo {
        makes: vocab.makes(),
        models: vocab.models(),
        lenses: vocab.lenses(),
        keywords: vocab.keywords_sorted(),
    })
}

fn remember_last_ir(ir: &QueryIr) {
    if let Ok(mut last) = LAST_IR.lock() {
        *last = Some(ir.clone());
    }
}

const SUGGESTION_LIMIT: i64 = 12;

/// The photo offset a relational scope reaches `path` at, so a strip opened on
/// a photo without a seed pages from it instead of from the scope's head.
#[tauri::command]
pub async fn library_scope_position(
    facets: FacetFilter,
    sort: Option<SortSpec>,
    path: String,
) -> Result<Option<i64>, String> {
    let store = Store::new(library_pool().await?);
    store
        .relational_position(
            &relational_scope(&store, Some(facets)).await?,
            sort.as_ref(),
            std::path::Path::new(&path),
        )
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn library_search(
    app: tauri::AppHandle,
    text: String,
    facets: Option<FacetFilter>,
    limit: Option<i64>,
    sort: Option<SortSpec>,
    offset: Option<i64>,
    include_total: Option<bool>,
) -> Result<LibrarySearchResponse, String> {
    let _timing = super::library_timing::PhaseTimer::start("search");
    let request_id = uuid::Uuid::new_v4().to_string();
    emit_search_status(&app, &request_id, "searching");
    let result = async {
        let vocab = facet_vocab().await?;
        let pool = library_pool().await?;
        let store = Store::new(pool);
        let (mut collections, mut folders, mut keywords) =
            search_suggestions(&store, &text).await?;
        let mut ir = match typed_folder(&text) {
            Some(dir) => {
                let spelling = store
                    .folder_spelling(&dir)
                    .await
                    .map_err(|error| error.to_string())?;
                QueryIr {
                    facets: FacetFilter {
                        folder: Some(spelling.unwrap_or(dir)),
                        ..FacetFilter::default()
                    },
                    ..QueryIr::default()
                }
            }
            None => parse_query(&text, &vocab),
        };
        if let Some(explicit) = facets {
            ir.merge_explicit(&explicit);
        }
        let color_label = text
            .split_whitespace()
            .map(|word| redlnx_catalog::import::flags::color_label_code(Some(word)))
            .find(|code| (1..=5).contains(code))
            .filter(|code| ir.facets.color_label != Some(*code));

        // The grid grows `limit` on scroll and re-runs. The override drives
        // execution only: `ir` (saved by smart-save, returned as `parsed`) keeps
        // its natural limit. The store clamps to [1, QUERY_LIMIT_CAP].
        let exec_ir = with_limit(&ir, limit);
        let (hits, total) = execute_ir(
            &app,
            Some(&request_id),
            &exec_ir,
            sort.as_ref(),
            offset.unwrap_or(0).max(0),
            include_total.unwrap_or(false),
        )
        .await?;
        collections.retain(|card| ir.facets.collection_id != Some(card.id));
        folders.retain(|folder| ir.facets.folder.as_deref() != Some(folder.dir.as_str()));
        keywords.retain(|keyword| {
            !ir.facets
                .keyword
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case(&keyword.name))
        });
        remember_last_ir(&ir);
        Ok(LibrarySearchResponse {
            hits,
            total,
            collections,
            folders,
            keywords,
            color_label,
            parsed: ir,
        })
    }
    .await;
    emit_search_status(
        &app,
        &request_id,
        if result.is_ok() { "ready" } else { "error" },
    );
    result
}

/// A query that is an absolute path (`M:/Foto/2021`, `m:\foto\2021\`,
/// `/home/x/Foto/2021/`) names that folder, without its trailing separator.
fn typed_folder(text: &str) -> Option<String> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let absolute = text.starts_with(['/', '\\'])
        || (bytes.len() > 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'));
    let dir = text.trim_end_matches(['/', '\\']);
    (absolute && !dir.is_empty()).then(|| dir.to_string())
}

/// Return a copy of `ir` with `limit` overridden when the caller supplies one.
fn with_limit(ir: &QueryIr, limit: Option<i64>) -> QueryIr {
    match limit {
        Some(limit) => QueryIr {
            limit,
            ..ir.clone()
        },
        None => ir.clone(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartCollectionInfo {
    pub id: String,
    pub name: String,
    pub ir: QueryIr,
}

#[tauri::command]
pub async fn library_smart_collection_save(
    name: String,
    ir: Option<QueryIr>,
) -> Result<SmartCollectionInfo, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("smart collection needs a name".to_string());
    }
    let ir = match ir.or_else(|| LAST_IR.lock().ok().and_then(|last| last.clone())) {
        Some(ir) => ir,
        None => return Err("no query to save yet — run a search first".to_string()),
    };
    let pool = library_pool().await?;
    let ir_json = serde_json::to_value(&ir).map_err(|error| error.to_string())?;
    let id = Store::new(pool)
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .save_smart_collection(&name, &ir_json)
        .await
        .map_err(|error| error.to_string())?;
    invalidate_facet_vocab();
    Ok(SmartCollectionInfo {
        id: id.to_string(),
        name,
        ir,
    })
}

/// Replace the rules of a saved smart collection: the filter panel reopens on
/// the saved query and saves it back here.
#[tauri::command]
pub async fn library_smart_collection_update(id: String, ir: QueryIr) -> Result<(), String> {
    let id: uuid::Uuid = id.parse().map_err(|error| format!("bad id: {error}"))?;
    let ir_json = serde_json::to_value(&ir).map_err(|error| error.to_string())?;
    Store::new(library_pool().await?)
        .with_collections_dir(Some(super::library_collections::collections_dir()))
        .update_smart_collection_query(id, &ir_json)
        .await
        .map_err(|error| error.to_string())?;
    invalidate_facet_vocab();
    Ok(())
}

#[tauri::command]
pub async fn library_smart_collection_run(
    app: tauri::AppHandle,
    id: String,
    limit: Option<i64>,
    sort: Option<SortSpec>,
    offset: Option<i64>,
    include_total: Option<bool>,
) -> Result<LibrarySearchResponse, String> {
    let request_id = uuid::Uuid::new_v4().to_string();
    emit_search_status(&app, &request_id, "searching");
    let result = async {
        let id: uuid::Uuid = id.parse().map_err(|error| format!("bad id: {error}"))?;
        let pool = library_pool().await?;
        let row = Store::new(pool)
            .get_smart_collection(id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "smart collection not found".to_string())?;
        let ir: QueryIr = serde_json::from_value(row.ir).map_err(|error| error.to_string())?;

        let exec_ir = with_limit(&ir, limit);
        let (hits, total) = execute_ir(
            &app,
            Some(&request_id),
            &exec_ir,
            sort.as_ref(),
            offset.unwrap_or(0).max(0),
            include_total.unwrap_or(false),
        )
        .await?;
        remember_last_ir(&ir);
        Ok(LibrarySearchResponse {
            hits,
            total,
            // A smart collection is a saved query: there is no text to match
            // names against, so the suggestion strip stays empty.
            collections: Vec::new(),
            folders: Vec::new(),
            keywords: Vec::new(),
            color_label: None,
            parsed: ir,
        })
    }
    .await;
    emit_search_status(
        &app,
        &request_id,
        if result.is_ok() { "ready" } else { "error" },
    );
    result
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureTimeApplyRequest {
    asset_ids: Vec<String>,
    shift_seconds: i64,
    timezone_offset_minutes: i32,
}

#[derive(Debug, Serialize)]
pub struct CaptureTimeApplyResult {
    updated: usize,
}

fn parse_asset_ids(values: &[String]) -> Result<Vec<uuid::Uuid>, String> {
    let mut unique = HashSet::new();
    values
        .iter()
        .map(|value| {
            let id = value
                .parse::<uuid::Uuid>()
                .map_err(|error| format!("bad asset id: {error}"))?;
            if !unique.insert(id) {
                return Err(format!("duplicate asset id: {id}"));
            }
            Ok(id)
        })
        .collect()
}

#[tauri::command]
pub async fn library_capture_time_targets(
    asset_ids: Vec<String>,
) -> Result<Vec<redlnx_catalog::CaptureTimeTarget>, String> {
    let ids = parse_asset_ids(&asset_ids)?;
    let pool = library_pool().await?;
    let rows = Store::new(pool)
        .capture_time_targets(&ids)
        .await
        .map_err(|error| error.to_string())?;
    if rows.len() != ids.len() {
        return Err("one or more selected assets no longer exist".into());
    }
    Ok(rows)
}

fn restore_sidecars(backups: &[(PathBuf, Option<Vec<u8>>)]) {
    for (path, prior) in backups.iter().rev() {
        if let Some(bytes) = prior {
            let _ = redlnx_common::canonical_io::atomic_write_canonical(path, bytes);
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[tauri::command]
pub async fn library_capture_time_apply(
    request: CaptureTimeApplyRequest,
) -> Result<CaptureTimeApplyResult, String> {
    let (ids, offset) = checked_capture_time(&request)?;
    let pool = library_pool().await?;
    apply_capture_time(&Store::new(pool), &ids, offset, &request).await
}

/// The photos and the time zone of a shift, refused before the catalog is
/// asked for.
fn checked_capture_time(
    request: &CaptureTimeApplyRequest,
) -> Result<(Vec<uuid::Uuid>, FixedOffset), String> {
    if request.asset_ids.is_empty() {
        return Err("select at least one photo".into());
    }
    let ids = parse_asset_ids(&request.asset_ids)?;
    let offset = FixedOffset::east_opt(request.timezone_offset_minutes.saturating_mul(60))
        .filter(|_| (-840..=840).contains(&request.timezone_offset_minutes))
        .ok_or_else(|| "timezone offset must be within ±14 hours".to_string())?;
    Ok((ids, offset))
}

/// What a shift does to one photo, settled before any file is written.
struct PlannedShift {
    asset_id: uuid::Uuid,
    before: chrono::DateTime<chrono::Utc>,
    after: chrono::DateTime<chrono::Utc>,
    cumulative: i64,
    photo: PathBuf,
    xmp_path: PathBuf,
    /// That sidecar as it is now, to put back if the shift does not land.
    prior: Option<Vec<u8>>,
}

fn planned_shift(
    target: &redlnx_catalog::CaptureTimeTarget,
    shift_seconds: i64,
) -> Result<PlannedShift, String> {
    let before = target
        .capture_ts
        .ok_or_else(|| format!("{} has no capture time", target.path))?;
    let after =
        redlnx_catalog::shifted_time(before, shift_seconds).map_err(|error| error.to_string())?;
    let cumulative = target
        .total_shift_seconds
        .checked_add(shift_seconds)
        .ok_or_else(|| "cumulative capture-time shift overflow".to_string())?;
    let photo = PathBuf::from(&target.path);
    let xmp_path = redlnx_core::files::writable_sidecar_path(&photo);
    let prior = if xmp_path.exists() {
        Some(std::fs::read(&xmp_path).map_err(|error| error.to_string())?)
    } else {
        None
    };
    Ok(PlannedShift {
        asset_id: target.asset_id,
        before,
        after,
        cumulative,
        photo,
        xmp_path,
        prior,
    })
}

/// [`library_capture_time_apply`] without the Tauri shell: each photo's sidecar
/// takes the new time, then the catalog does. Every photo is checked before the
/// first sidecar is written, so a refused selection is left as it was.
async fn apply_capture_time(
    store: &Store,
    ids: &[uuid::Uuid],
    offset: FixedOffset,
    request: &CaptureTimeApplyRequest,
) -> Result<CaptureTimeApplyResult, String> {
    let targets = store
        .capture_time_targets(ids)
        .await
        .map_err(|error| error.to_string())?;
    if targets.len() != ids.len() {
        return Err("one or more selected assets no longer exist".into());
    }

    let planned = targets
        .iter()
        .map(|target| planned_shift(target, request.shift_seconds))
        .collect::<Result<Vec<_>, _>>()?;

    let mut corrections = Vec::with_capacity(planned.len());
    let mut backups = Vec::with_capacity(planned.len());
    for PlannedShift {
        asset_id,
        before,
        after,
        cumulative,
        photo,
        xmp_path,
        prior,
    } in planned
    {
        backups.push((xmp_path.clone(), prior));
        let local = after.with_timezone(&offset);
        let written = redlnx_core::files::claim_sidecar(&photo)
            .map_err(redlnx_common::PhotoStyleError::from)
            .and_then(|_| {
                redlnx_xmp::XmpWriter::new().write_capture_time(
                    &xmp_path,
                    &local.to_rfc3339_opts(SecondsFormat::Secs, false),
                    cumulative,
                )
            });
        if let Err(error) = written {
            if matches!(&error, redlnx_common::PhotoStyleError::Io(io) if redlnx_common::canonical_io::was_published(io))
            {
                return Err(format!(
                    "{error}; sidecars retained, capture-time index requires reconciliation"
                ));
            }
            redlnx_app::command_support::security_block::record(
                redlnx_app::command_support::security_block::Feature::Metadata,
                None,
                &xmp_path,
                &error,
            );
            restore_sidecars(&backups);
            return Err(error.to_string());
        }
        redlnx_app::command_support::security_block::resolve(
            redlnx_app::command_support::security_block::Feature::Metadata,
            &xmp_path,
        );
        corrections.push(redlnx_catalog::CaptureTimeCorrection {
            asset_id,
            before,
            after,
            applied_shift_seconds: request.shift_seconds,
            timezone_offset_minutes: request.timezone_offset_minutes,
        });
    }

    if let Err(error) = store.apply_capture_time_corrections(&corrections).await {
        restore_sidecars(&backups);
        return Err(error.to_string());
    }
    drop_warm_results();
    invalidate_collection_cards();
    Ok(CaptureTimeApplyResult {
        updated: corrections.len(),
    })
}
