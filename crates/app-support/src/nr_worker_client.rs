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

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use redlnx_render::nr_worker::{WorkerProgress, WorkerRequest, read_frame, write_frame};
use redlnx_render::operators::ai_denoise::{ExternalDenoiseBackend, ExternalDenoiseError};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Notify, mpsc};

use crate::governor::{JobKind, Quota, governor};

thread_local! {
    /// Whether this thread's denoise requests take the device token for the
    /// worker's inference. Only an export photo's thread does: it holds none
    /// while it renders. The backend is process-wide, so the open photo's
    /// render, the denoise precompute or an export mask base reach it too,
    /// already holding the token: taking it again would wait on themselves.
    static TAKES_TOKEN: Cell<bool> = const { Cell::new(false) };
}

/// Sets whether this thread's denoise requests take the device token, until
/// dropped.
pub struct TokenScope(bool);

impl TokenScope {
    /// `true` on an export photo's thread; `false` while that thread holds the
    /// token itself.
    pub fn enter(takes_token: bool) -> Self {
        Self(TAKES_TOKEN.with(|slot| slot.replace(takes_token)))
    }
}

impl Drop for TokenScope {
    fn drop(&mut self) {
        TAKES_TOKEN.with(|slot| slot.set(self.0));
    }
}

enum BrokerCommand {
    Denoise {
        request: WorkerRequest,
        reply: std::sync::mpsc::Sender<WorkerReply>,
    },
    Shutdown,
}

enum WorkerReply {
    Done,
    Failed(String),
    Cancelled,
}

struct CancelControl {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancelControl {
    fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_one();
    }
}

struct Backend {
    commands: mpsc::UnboundedSender<BrokerCommand>,
    control: Arc<CancelControl>,
    cache_dir: PathBuf,
    sequence: AtomicU64,
}

impl ExternalDenoiseBackend for Backend {
    fn denoise(
        &self,
        image: &mut redlnx_render::LinearImage,
        cam_to_xyz: [[f32; 4]; 3],
    ) -> Result<(), ExternalDenoiseError> {
        if self.control.cancelled.load(Ordering::Acquire) {
            return Err(ExternalDenoiseError::Cancelled);
        }
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        let prefix = format!("{}-{sequence}", std::process::id());
        let input = self.cache_dir.join(format!("{prefix}.input.rlnxnr"));
        let output = self.cache_dir.join(format!("{prefix}.output.rlnxnr"));
        write_frame(&input, image, cam_to_xyz).map_err(ExternalDenoiseError::BackendFailed)?;
        let device = match self.device_turn() {
            Ok(device) => device,
            Err(error) => {
                let _ = std::fs::remove_file(&input);
                return Err(error);
            }
        };
        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        if self
            .commands
            .send(BrokerCommand::Denoise {
                request: WorkerRequest {
                    input: input.clone(),
                    output: output.clone(),
                },
                reply: reply_tx,
            })
            .is_err()
        {
            let _ = std::fs::remove_file(&input);
            return if self.control.cancelled.load(Ordering::Acquire) {
                Err(ExternalDenoiseError::Cancelled)
            } else {
                Err(ExternalDenoiseError::BackendFailed(
                    "nr-worker broker stopped".to_string(),
                ))
            };
        }
        let reply = reply_rx.recv().unwrap_or_else(|_| {
            if self.control.cancelled.load(Ordering::Acquire) {
                WorkerReply::Cancelled
            } else {
                WorkerReply::Failed("nr-worker reply channel closed".to_string())
            }
        });
        drop(device);
        let result = match reply {
            WorkerReply::Done => read_frame(&output)
                .map_err(ExternalDenoiseError::BackendFailed)
                .and_then(|(denoised, output_matrix)| {
                    if denoised.width != image.width || denoised.height != image.height {
                        return Err(ExternalDenoiseError::BackendFailed(format!(
                            "nr-worker dimensions changed: {}x{} -> {}x{}",
                            image.width, image.height, denoised.width, denoised.height
                        )));
                    }
                    if !matrices_match(cam_to_xyz, output_matrix) {
                        return Err(ExternalDenoiseError::BackendFailed(
                            "nr-worker camera matrix changed".to_string(),
                        ));
                    }
                    *image = denoised;
                    Ok(())
                }),
            WorkerReply::Failed(error) => Err(ExternalDenoiseError::BackendFailed(error)),
            WorkerReply::Cancelled => Err(ExternalDenoiseError::Cancelled),
        };
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(output);
        result
    }

    fn tiling(&self) -> (usize, usize) {
        (WORKER_TILE, WORKER_OVERLAP)
    }
}

impl Backend {
    /// The device token for one inference, taken only on a thread that holds
    /// none (see [`TAKES_TOKEN`]); the frame files stay outside it.
    fn device_turn(&self) -> Result<Option<Quota>, ExternalDenoiseError> {
        if !TAKES_TOKEN.with(Cell::get) {
            return Ok(None);
        }
        governor()
            .acquire_blocking_cancellable(JobKind::Denoise, || {
                self.control.cancelled.load(Ordering::Acquire)
            })
            .map_err(ExternalDenoiseError::BackendFailed)?
            .map(Some)
            .ok_or(ExternalDenoiseError::Cancelled)
    }
}

/// The geometry the worker is spawned with, below. It shapes the feather blend,
/// so the plane collateral's identity has to carry these exact numbers.
const WORKER_TILE: usize = 1024;
const WORKER_OVERLAP: usize = 96;

fn matrices_match(left: [[f32; 4]; 3], right: [[f32; 4]; 3]) -> bool {
    left.iter()
        .flatten()
        .zip(right.iter().flatten())
        .all(|(left, right)| left.to_bits() == right.to_bits())
}

pub struct NrWorkerSession {
    backend: Arc<Backend>,
    control: Arc<CancelControl>,
    broker: Option<tokio::task::JoinHandle<Result<(), String>>>,
}

impl NrWorkerSession {
    pub async fn start(
        total: usize,
        cache_dir: PathBuf,
        plan: Arc<redlnx_render::nr_execution::NrExecutionPlan>,
    ) -> Result<Self, String> {
        let mut quota = governor().acquire(JobKind::Denoise).await;
        if plan.models.linear.is_none() {
            return Err("AI denoise model is not installed".to_string());
        }
        let plan_json = serde_json::to_string(plan.as_ref())
            .map_err(|error| format!("serialize NR execution plan: {error}"))?;
        std::fs::create_dir_all(&cache_dir)
            .map_err(|error| format!("create nr-worker cache: {error}"))?;
        cleanup_stale_frames(&cache_dir);
        let mut command = Command::new(
            std::env::current_exe().map_err(|error| format!("current executable: {error}"))?,
        );
        command
            .arg("--nr-worker")
            .arg("--serve")
            .arg("--plan-json")
            .arg(plan_json)
            .arg("--total")
            .arg(total.to_string())
            .arg("--cpu-threads")
            .arg(quota.onnx_cpu_threads().to_string());
        for name in crate::runtime_setup::LEGACY_NR_ENV_KEYS {
            command.env_remove(name);
        }
        let child = spawn_child(&mut command)?;
        // The session keeps its cores; each request takes the device for its
        // own inference, so a run never parks every other device waiter.
        quota.release_gpu();
        let control = Arc::new(CancelControl::new());
        let (commands, receiver) = mpsc::unbounded_channel();
        let broker_control = Arc::clone(&control);
        let broker = spawn_broker(child, receiver, broker_control, quota);
        let backend = Arc::new(Backend {
            commands,
            control: Arc::clone(&control),
            cache_dir,
            sequence: AtomicU64::new(0),
        });
        set_active(&control)?;
        Ok(Self {
            backend,
            control,
            broker: Some(broker),
        })
    }

    pub fn backend(&self) -> Arc<dyn ExternalDenoiseBackend> {
        self.backend.clone()
    }

    pub fn cancelled(&self) -> bool {
        self.control.cancelled.load(Ordering::Acquire)
    }

    pub async fn finish(mut self) -> Result<(), String> {
        let _ = self.backend.commands.send(BrokerCommand::Shutdown);
        let result = self
            .broker
            .take()
            .expect("nr-worker broker present until finish")
            .await
            .map_err(|error| format!("nr-worker broker task: {error}"))?;
        clear_active(&self.control);
        result
    }
}

/// Run a blocking export job with the off-process AI-denoise worker scoped
/// around it when `denoise` is on: session start → backend guard install →
/// `spawn_blocking(job)` → guard drop → cancel check → worker finish. One
/// helper so the single and multi-target exports keep the same teardown order
/// (guard dropped before the worker is reaped, cancel wins over Ok).
pub async fn run_with_denoise_worker<T, F>(
    denoise: bool,
    total: usize,
    cache_dir: PathBuf,
    plan: Arc<redlnx_render::nr_execution::NrExecutionPlan>,
    task_label: &str,
    job: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let worker = if denoise {
        Some(NrWorkerSession::start(total, cache_dir, plan).await?)
    } else {
        None
    };
    let backend_guard = worker
        .as_ref()
        .map(|worker| {
            redlnx_render::operators::ai_denoise::install_external_backend(worker.backend())
        })
        .transpose()?;
    let result = tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|error| format!("{task_label} task panicked: {error}"));
    drop(backend_guard);
    let cancelled = worker.as_ref().is_some_and(NrWorkerSession::cancelled);
    if let Some(worker) = worker {
        worker.finish().await?;
    }
    if cancelled {
        return Err("export cancelled".to_string());
    }
    result?
}

fn cleanup_stale_frames(cache_dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        if path.extension().and_then(|value| value.to_str()) == Some("rlnxnr") {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for NrWorkerSession {
    fn drop(&mut self) {
        self.control.cancel();
        clear_active(&self.control);
    }
}

fn active_control() -> &'static Mutex<Option<Weak<CancelControl>>> {
    static ACTIVE: OnceLock<Mutex<Option<Weak<CancelControl>>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(None))
}

fn set_active(control: &Arc<CancelControl>) -> Result<(), String> {
    let mut active = active_control()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if active.as_ref().and_then(Weak::upgrade).is_some() {
        return Err("a raster export worker is already active".to_string());
    }
    *active = Some(Arc::downgrade(control));
    Ok(())
}

fn clear_active(control: &Arc<CancelControl>) {
    let mut active = active_control()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if active
        .as_ref()
        .and_then(Weak::upgrade)
        .is_some_and(|current| Arc::ptr_eq(&current, control))
    {
        *active = None;
    }
}

pub fn cancel_active() -> bool {
    let active = active_control()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(Weak::upgrade);
    if let Some(control) = active {
        control.cancel();
        true
    } else {
        false
    }
}

pub fn active_cancelled() -> bool {
    active_control()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(Weak::upgrade)
        .is_some_and(|control| control.cancelled.load(Ordering::Acquire))
}

fn spawn_child(command: &mut Command) -> Result<Child, String> {
    use crate::command_support::security_block::{self, Feature};
    let spawned = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    match spawned {
        Ok(child) => {
            security_block::take(Feature::Worker, None);
            Ok(child)
        }
        Err(error) => {
            let program = std::path::Path::new(command.as_std().get_program());
            security_block::record(Feature::Worker, None, program, &error);
            Err(format!("spawn nr-worker: {error}"))
        }
    }
}

fn spawn_broker(
    child: Child,
    commands: mpsc::UnboundedReceiver<BrokerCommand>,
    control: Arc<CancelControl>,
    quota: crate::governor::Quota,
) -> tokio::task::JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        let _quota = quota;
        run_broker(child, commands, control).await
    })
}

async fn run_broker(
    mut child: Child,
    mut commands: mpsc::UnboundedReceiver<BrokerCommand>,
    control: Arc<CancelControl>,
) -> Result<(), String> {
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "nr-worker stdin unavailable".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "nr-worker stdout unavailable".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "nr-worker stderr unavailable".to_string())?;
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            tracing::info!(target: "redlnx_app::nr_worker", "{line}");
        }
    });
    let mut lines = BufReader::new(stdout).lines();
    loop {
        if control.cancelled.load(Ordering::Acquire) {
            kill_and_wait(&mut child).await;
            drain_cancelled(&mut commands);
            return Ok(());
        }
        let command = tokio::select! {
            command = commands.recv() => command,
            _ = control.notify.notified() => {
                kill_and_wait(&mut child).await;
                drain_cancelled(&mut commands);
                return Ok(());
            }
        };
        match command {
            Some(BrokerCommand::Denoise { request, reply }) => {
                let request_line = serde_json::to_string(&request)
                    .map_err(|error| format!("serialize nr-worker request: {error}"))?;
                if let Err(error) = stdin
                    .write_all(format!("{request_line}\n").as_bytes())
                    .await
                {
                    let _ = reply.send(WorkerReply::Failed(format!(
                        "write nr-worker request: {error}"
                    )));
                    kill_and_wait(&mut child).await;
                    return Ok(());
                }
                if let Err(error) = stdin.flush().await {
                    let _ = reply.send(WorkerReply::Failed(format!(
                        "flush nr-worker request: {error}"
                    )));
                    kill_and_wait(&mut child).await;
                    return Ok(());
                }
                let line = tokio::select! {
                    line = lines.next_line() => line,
                    _ = control.notify.notified() => {
                        kill_and_wait(&mut child).await;
                        let _ = reply.send(WorkerReply::Cancelled);
                        drain_cancelled(&mut commands);
                        return Ok(());
                    }
                };
                match line {
                    Ok(Some(line)) => match serde_json::from_str::<WorkerProgress>(&line) {
                        Ok(progress) => {
                            redlnx_common::trace_event!(
                                "nr_progress",
                                "done={} total={}",
                                progress.done,
                                progress.total
                            );
                            let _ = reply.send(WorkerReply::Done);
                        }
                        Err(error) => {
                            let _ = reply.send(WorkerReply::Failed(format!(
                                "invalid nr-worker progress: {error}: {line}"
                            )));
                            kill_and_wait(&mut child).await;
                            return Ok(());
                        }
                    },
                    Ok(None) => {
                        let status = child
                            .wait()
                            .await
                            .map_err(|error| format!("wait nr-worker: {error}"))?;
                        let detail = if status.code() == Some(2) {
                            "GPU inference failed"
                        } else {
                            "worker terminated"
                        };
                        let _ = reply.send(WorkerReply::Failed(format!(
                            "nr-worker {detail} ({status})"
                        )));
                        return Ok(());
                    }
                    Err(error) => {
                        let _ = reply.send(WorkerReply::Failed(format!(
                            "read nr-worker progress: {error}"
                        )));
                        kill_and_wait(&mut child).await;
                        return Ok(());
                    }
                }
            }
            Some(BrokerCommand::Shutdown) | None => {
                drop(stdin);
                let status = child
                    .wait()
                    .await
                    .map_err(|error| format!("wait nr-worker shutdown: {error}"))?;
                return if status.success() || control.cancelled.load(Ordering::Acquire) {
                    Ok(())
                } else {
                    Err(format!("nr-worker exited during shutdown: {status}"))
                };
            }
        }
    }
}

async fn kill_and_wait(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

fn drain_cancelled(commands: &mut mpsc::UnboundedReceiver<BrokerCommand>) {
    while let Ok(command) = commands.try_recv() {
        if let BrokerCommand::Denoise { reply, .. } = command {
            let _ = reply.send(WorkerReply::Cancelled);
        }
    }
}
