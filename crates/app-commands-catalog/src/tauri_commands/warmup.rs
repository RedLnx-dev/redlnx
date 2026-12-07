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

//! Startup warmup (launcher window backend): pays the lazy first-use costs up
//! front, sequentially, with per-step progress events
//! `app-warmup-progress { step, status, elapsedMs, expectedMs, copy }`.
//!
//! Every step goes through the existing lazy cells (`LIBRARY`/`CLIP`
//! `OnceCell`s, the ml `OnceLock`s), so the warmup and the first command share
//! one instance. A failed step is reported and logged and the run continues;
//! the lazy path stays the fallback.
//!
//! The `catalog` step is where the catalog's store first opens
//! (`command_support::library`), which on a new catalog includes `initdb`.
//! With no catalog yet it fails at once and the onboarding asks for one.
//! A catalog upgrade copies the database first, minutes on a large catalog
//! or a slow disk: `copy` carries its bytes while it runs.
//!
//! `expectedMs` values are medians measured on a 283k-asset catalog: launcher
//! text, not a time-based progress bar.
//!
//! The handover then waits for the hidden main window to report its first
//! Console paint, capped: the deadline lives here because the window that
//! reports is not the window that waits.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use redlnx_catalog::lifecycle::UpgradeCopyProgress;
use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio::sync::Notify;

/// Windows the handover juggles (labels from `tauri.conf.json`).
const MAIN_WINDOW: &str = "main";
const LAUNCHER_WINDOW: &str = "launcher";

/// Emitted when the runtime truth changes under a window that has already
/// read it.
const RUNTIME_STATUS_CHANGED: &str = "runtime-status-changed";

/// One warmup has started (idempotence guard: launcher invoke + any future
/// caller share one run).
static WARMUP_STARTED: AtomicBool = AtomicBool::new(false);
/// The run finished and the handover happened (watchdog looks at this).
static WARMUP_FINISHED: AtomicBool = AtomicBool::new(false);
/// The catalog's copy before its upgrade wrote bytes since the watchdog last
/// looked.
static CATALOG_COPY_MOVED: AtomicBool = AtomicBool::new(false);

/// How often the `catalog` step reports the copy before a catalog upgrade.
const COPY_REPORT: Duration = Duration::from_secs(1);

/// Sized for what is left after the steps above: an island mount plus a cached
/// preview decode. A hero needing a fresh RAW render overruns it by design and
/// enters on skeletons.
const CONSOLE_PAINT_CAP: Duration = Duration::from_millis(1200);

/// `notify_one` stores a permit, so a Console that paints before the steps
/// finish is not missed.
static CONSOLE_PAINTED: LazyLock<Notify> = LazyLock::new(Notify::new);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WarmupProgress {
    step: &'static str,
    status: &'static str,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    copy: Option<UpgradeCopyProgress>,
}

/// Step outcome: `done` (paid for real), `skipped` (precondition absent,
/// lazy path stays), or failed with the reason.
enum StepOutcome {
    Done,
    Skipped,
}

struct WarmupStep {
    id: &'static str,
    /// Cold-load median measured on a real catalog (ms).
    /// `None` = no measured median exists; the launcher shows no estimate.
    expected_ms: Option<u64>,
}

/// Measured cold medians: pool-open ~460 · status ~650 + buckets ~380 ·
/// folder_tree ~2900. Collection cards have no established cold median.
const STEPS: [WarmupStep; 6] = [
    WarmupStep {
        id: "catalog",
        expected_ms: Some(460),
    },
    WarmupStep {
        id: "library",
        expected_ms: Some(1030),
    },
    WarmupStep {
        id: "folders",
        expected_ms: Some(2900),
    },
    WarmupStep {
        id: "collections",
        expected_ms: None,
    },
    WarmupStep {
        id: "search",
        expected_ms: None,
    },
    WarmupStep {
        id: "runtime",
        expected_ms: None,
    },
];

fn emit_progress(
    app: &tauri::AppHandle,
    step: &'static str,
    status: &'static str,
    elapsed_ms: u64,
    expected_ms: Option<u64>,
    copy: Option<UpgradeCopyProgress>,
) {
    let _ = app.emit(
        "app-warmup-progress",
        WarmupProgress {
            step,
            status,
            elapsed_ms,
            expected_ms,
            copy,
        },
    );
}

/// Opens the catalog; while its upgrade copies the database first, the copy's
/// bytes reach the launcher, and while they grow the watchdog keeps waiting.
async fn open_catalog(app: &tauri::AppHandle) -> Result<(), String> {
    let started = Instant::now();
    let open = super::library::library_pool();
    tokio::pin!(open);
    let mut report = tokio::time::interval(COPY_REPORT);
    let mut copied = 0;
    loop {
        tokio::select! {
            opened = &mut open => {
                opened?;
                return Ok(());
            }
            _ = report.tick() => {
                if let Some(copy) = redlnx_catalog::lifecycle::upgrade_copy_progress() {
                    if copy.copied_bytes > copied {
                        copied = copy.copied_bytes;
                        CATALOG_COPY_MOVED.store(true, Ordering::SeqCst);
                    }
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    emit_progress(app, "catalog", "running", elapsed_ms, None, Some(copy));
                }
            }
        }
    }
}

async fn run_step(app: &tauri::AppHandle, id: &'static str) -> Result<StepOutcome, String> {
    match id {
        // The single biggest first-click cost: the embedded postgres.
        // The same `library_pool()` OnceCell: one instance.
        "catalog" => {
            open_catalog(app).await?;
            super::import_apply::resume_pending_batches();
            Ok(StepOutcome::Done)
        }
        // First-paint queries of the Library entry (status + buckets).
        "library" => {
            super::library::library_status().await?;
            super::library::warm_buckets().await?;
            Ok(StepOutcome::Done)
        }
        // The UI-blocking cost of the first Library entry (a-bis).
        "folders" => {
            super::library::warm_folder_tree().await?;
            Ok(StepOutcome::Done)
        }
        "collections" => {
            super::library::library_collection_tree().await?;
            super::library::library_collection_cards().await?;
            Ok(StepOutcome::Done)
        }
        // CLIP text tower only when its pinned cache files are present: the
        // launcher never downloads. Otherwise it loads at first search.
        "search" => {
            let model = redlnx_ml::clip::search_model();
            if !redlnx_ml::clip::text_model_present(model) {
                return Ok(StepOutcome::Skipped);
            }
            let cache = redlnx_ml::clip::clip_cache_dir(model);
            let needed = match redlnx_ml::clip::estimated_text_load_bytes(&cache) {
                Ok(bytes) => bytes,
                Err(error) => {
                    tracing::info!(target: "redlnx_app::warmup", %error, "clip warmup skipped: text load size unknown");
                    return Ok(StepOutcome::Skipped);
                }
            };
            // A warmup never waits: it runs only while the ONNX part has room now.
            let part =
                redlnx_common::resource_budget::ram(redlnx_common::resource_budget::Part::Onnx);
            if part.try_acquire(needed).is_none() {
                tracing::info!(
                    target: "redlnx_app::warmup",
                    required_mb = needed / (1 << 20),
                    "clip warmup skipped: the text tower is loaded by the first search instead"
                );
                return Ok(StepOutcome::Skipped);
            }
            super::library::clip_engine(app, model, None, false).await?;
            Ok(StepOutcome::Done)
        }
        // ORT init is idempotent (done at boot by
        // `configure_onnxruntime_runtime`); this asks the loaded core which
        // execution providers it can register. The probe costs seconds per
        // provider, so it runs here behind the launcher's progress bar, not at
        // boot. Large subject sessions are scheduled after handover through
        // the Governor.
        "runtime" => {
            redlnx_ml::initialize_onnxruntime(
                std::env::var_os("ORT_DYLIB_PATH")
                    .map(std::path::PathBuf::from)
                    .as_deref(),
            )
            .map_err(|error| error.to_string())?;
            redlnx_ml::probe_execution_providers();
            tracing::info!(
                target: "redlnx_app::warmup",
                cuda = redlnx_ml::cuda_runtime_ready(),
                vulkan = redlnx_ml::vulkan_runtime_ready(),
                directml = redlnx_ml::directml_runtime_ready(),
                preferred = %redlnx_ml::preferred_provider_hint(),
                "runtime probe"
            );
            // Settings may have fetched its status before the probe finished;
            // tell it to refetch.
            let _ = app.emit(RUNTIME_STATUS_CHANGED, ());
            Ok(StepOutcome::Done)
        }
        other => Err(format!("unknown warmup step {other}")),
    }
}

async fn run_steps(app: &tauri::AppHandle) {
    for step in &STEPS {
        emit_progress(app, step.id, "running", 0, step.expected_ms, None);
        let started = Instant::now();
        let (status, error) = match run_step(app, step.id).await {
            Ok(StepOutcome::Done) => ("done", None),
            Ok(StepOutcome::Skipped) => ("skipped", None),
            Err(error) => ("failed", Some(error)),
        };
        let elapsed_ms = started.elapsed().as_millis() as u64;
        emit_progress(app, step.id, status, elapsed_ms, step.expected_ms, None);
        match error {
            None => redlnx_common::trace_event!(
                "warmup_step",
                "step={} status={} elapsed_ms={}",
                step.id,
                status,
                elapsed_ms
            ),
            Some(error) => tracing::warn!(
                target: "redlnx_app::warmup",
                step = step.id,
                elapsed_ms,
                %error,
                "warmup step failed — lazy path stays the fallback"
            ),
        }
    }
}

/// The main window reports that the Console has its data and its hero pixels.
/// Fire-and-forget: a build without a launcher has nobody waiting.
#[tauri::command]
pub fn console_first_paint() {
    CONSOLE_PAINTED.notify_one();
}

async fn await_console_paint() {
    if tokio::time::timeout(CONSOLE_PAINT_CAP, CONSOLE_PAINTED.notified())
        .await
        .is_err()
    {
        tracing::info!(
            target: "redlnx_app::warmup",
            cap_ms = CONSOLE_PAINT_CAP.as_millis() as u64,
            "console did not report its first paint within the cap — entering on skeletons"
        );
    }
}

/// Show the main window and close the launcher. Infallible (a missing window
/// is a no-op), because every exit path of the warmup must run it.
pub(crate) fn handover_to_main(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        let _ = main.show();
        let _ = main.set_focus();
    }
    if let Some(launcher) = app.get_webview_window(LAUNCHER_WINDOW) {
        let _ = launcher.close();
    }
}

/// Watchdog armed at setup: if the warmup has not completed within the
/// deadline (launcher page broken, invoke lost, a step hung), the main window
/// shows anyway. The warmup keeps running in the background. A deadline in
/// which the catalog's copy before its upgrade grew is followed by another:
/// that step is slow, not stuck.
pub fn arm_warmup_watchdog(app: tauri::AppHandle) {
    const WATCHDOG_SECS: u64 = 30;
    // No launcher window configured = classic direct start: the main window
    // is already visible and there is nothing to guard.
    if app.get_webview_window(LAUNCHER_WINDOW).is_none() {
        return;
    }
    let watchdog_app = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("warmup-watchdog".to_string())
        .spawn(move || {
            let armed = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(WATCHDOG_SECS));
                if WARMUP_FINISHED.load(Ordering::SeqCst) {
                    return;
                }
                if !CATALOG_COPY_MOVED.swap(false, Ordering::SeqCst) {
                    break;
                }
            }
            tracing::warn!(
                target: "redlnx_app::warmup",
                elapsed_s = armed.elapsed().as_secs(),
                "warmup did not move for {WATCHDOG_SECS}s — showing the main window anyway"
            );
            handover_to_main(&watchdog_app);
        })
    {
        tracing::error!(
            target: "redlnx_app::warmup",
            %error,
            "failed to spawn warmup watchdog — handing over immediately"
        );
        handover_to_main(&app);
    }
}

/// The launcher drives this once on load. Idempotent: a second invoke (or a
/// reloaded launcher page) never starts a second run.
#[tauri::command]
pub async fn app_warmup(app: tauri::AppHandle) -> Result<(), String> {
    if WARMUP_STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    // The lens database parses on first use; a photo's first open does not
    // wait for it.
    let _ = std::thread::Builder::new()
        .name("lens-db-warm".into())
        .spawn(|| {
            let _ = redlnx_engine::lens_profile::db::full();
        });
    let started = Instant::now();
    run_steps(&app).await;
    await_console_paint().await;
    WARMUP_FINISHED.store(true, Ordering::SeqCst);
    redlnx_common::trace_event!(
        "warmup_done",
        "total_ms={}",
        started.elapsed().as_millis() as u64
    );
    handover_to_main(&app);
    // After the handover: the fit takes no core from the steps the launcher
    // waits for.
    super::profiling::pack::refit_stale_styles(app);
    Ok(())
}
