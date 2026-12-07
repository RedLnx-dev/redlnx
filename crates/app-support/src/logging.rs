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

use chrono::Local;
use std::backtrace::Backtrace;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_SIZE_BYTES: u64 = 10 * 1024 * 1024;

static LOG_FILE: OnceLock<Mutex<File>> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static PANIC_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();
static TRACING_INSTALLED: OnceLock<()> = OnceLock::new();

pub fn init_file_logging(log_path: PathBuf) -> Result<PathBuf, String> {
    if let Some(existing) = LOG_PATH.get() {
        return Ok(existing.clone());
    }

    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating log directory {}: {}", parent.display(), e))?;
    }

    rotate_log_if_needed(&log_path)
        .map_err(|e| format!("Failed rotating log file {}: {}", log_path.display(), e))?;

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| format!("Failed opening log file {}: {}", log_path.display(), e))?;

    let _ = LOG_FILE.set(Mutex::new(file));
    let _ = LOG_PATH.set(log_path.clone());
    log_info("session started");
    #[cfg(feature = "diag-trace")]
    if let Err(error) = redlnx_common::trace::init(&log_path.with_file_name("trace.log")) {
        log_warn(format!("trace log not opened: {error}"));
    }
    install_tracing_subscriber();

    Ok(log_path)
}

fn install_tracing_subscriber() {
    if TRACING_INSTALLED.set(()).is_err() {
        return;
    }

    let filter = EnvFilter::try_from_env("REDLNX_LOG")
        .or_else(|_| {
            // ORT emits thousands of graph/allocator INFO records while
            // constructing BiRefNet. This sink writes each event immediately, so keep
            // actionable provider warnings while avoiding cold-load I/O noise.
            // wgpu is the same shape at INFO: every buffer readback logs a
            // "waiting for submission" record, so a batch export would bury its
            // own diagnostics under a line per transfer per photo.
            EnvFilter::try_new(
                "info,ort=warn,wgpu_core=warn,wgpu_hal=warn,redlnx_engine=debug,redlnx_ml=debug,redlnx_app=debug",
            )
        })
        .unwrap_or_else(|_| EnvFilter::new("info"));

    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_level(true)
        .with_ansi(false)
        .with_writer(LogFileMakeWriter)
        .finish();
    #[cfg(feature = "diag-trace")]
    let subscriber = tracing_subscriber::layer::SubscriberExt::with(subscriber, TraceTee);

    if tracing::subscriber::set_global_default(subscriber).is_err() {
        log_warn("tracing global subscriber already installed; tracing events may not be captured");
    } else {
        log_info("tracing subscriber installed (filter: REDLNX_LOG or default info+debug)");
    }
}

/// The targets whose events `diag-trace` copies into `trace.log`, each as
/// `ev=<last path segment>`: the warnings and errors those targets still write
/// to `client.log`.
#[cfg(feature = "diag-trace")]
const TRACE_TARGETS: [&str; 9] = [
    "redlnx_app::edit_cost",
    "redlnx_app::preview",
    "redlnx_app::presenter",
    "redlnx_app::raster_export",
    "redlnx_render::gpu",
    "redlnx_render::ops",
    "redlnx_render::render",
    "redlnx_render::export_chain",
    "redlnx_render::preview",
];

/// Copies the events of [`TRACE_TARGETS`] that pass the `client.log` filter
/// into `trace.log`.
#[cfg(feature = "diag-trace")]
struct TraceTee;

#[cfg(feature = "diag-trace")]
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for TraceTee {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let metadata = event.metadata();
        let target = metadata.target();
        if !TRACE_TARGETS
            .iter()
            .any(|prefix| target.starts_with(prefix))
        {
            return;
        }
        let mut fields = TraceFields::default();
        event.record(&mut fields);
        let ev = target.rsplit("::").next().unwrap_or(target);
        redlnx_common::trace::write(
            ev,
            format_args!(
                "level={}{} {}",
                metadata.level(),
                fields.fields,
                trace_message_fields(&fields.message)
            ),
        );
    }
}

#[cfg(feature = "diag-trace")]
#[derive(Default)]
struct TraceFields {
    fields: String,
    message: String,
}

#[cfg(feature = "diag-trace")]
impl TraceFields {
    fn push(&mut self, name: &str, value: &str) {
        use std::fmt::Write as _;
        if name == "message" {
            self.message = value.to_owned();
        } else {
            let _ = write!(
                self.fields,
                " {name}={}",
                redlnx_common::trace::quoted(value)
            );
        }
    }
}

#[cfg(feature = "diag-trace")]
impl tracing::field::Visit for TraceFields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.push(field.name(), value);
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.push(field.name(), &format!("{value:?}"));
    }
}

/// A message that already is `key=value` pairs (`edit-cost generation=…`)
/// stays pairs, its leading word as `what=`; prose is one quoted `msg=`.
#[cfg(feature = "diag-trace")]
fn trace_message_fields(message: &str) -> String {
    let message = message.trim();
    let pairs = |text: &str| text.split_whitespace().all(|word| word.contains('='));
    match message.split_once(char::is_whitespace) {
        _ if !message.is_empty() && pairs(message) => message.to_owned(),
        Some((head, rest)) if pairs(rest) => format!("what={head} {}", rest.trim_start()),
        _ => format!("msg={}", redlnx_common::trace::quoted(message)),
    }
}

struct LogFileMakeWriter;

impl<'a> MakeWriter<'a> for LogFileMakeWriter {
    type Writer = LogFileWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogFileWriter
    }
}

struct LogFileWriter;

impl Write for LogFileWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(file) = LOG_FILE.get()
            && let Ok(mut handle) = file.lock()
        {
            handle.write_all(buf)?;
            handle.flush()?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = LOG_FILE.get()
            && let Ok(mut handle) = file.lock()
        {
            handle.flush()?;
        }
        Ok(())
    }
}

pub fn log_info(message: impl AsRef<str>) {
    write_log_line("INFO", message.as_ref());
}

pub fn log_warn(message: impl AsRef<str>) {
    write_log_line("WARN", message.as_ref());
}

pub fn log_error(message: impl AsRef<str>) {
    write_log_line("ERROR", message.as_ref());
}

pub fn current_log_path() -> Option<&'static Path> {
    LOG_PATH.get().map(PathBuf::as_path)
}

pub fn install_panic_logging_hook() {
    if PANIC_HOOK_INSTALLED.set(()).is_err() {
        return;
    }

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let location = panic_info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "unknown".to_string());
        let payload = panic_info
            .payload()
            .downcast_ref::<&str>()
            .map(|value| (*value).to_string())
            .or_else(|| panic_info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "non-string panic payload".to_string());
        let thread_name = std::thread::current()
            .name()
            .map(|name| name.to_string())
            .unwrap_or_else(|| "unnamed".to_string());
        let backtrace = Backtrace::force_capture();

        log_error(format!(
            "panic captured thread='{}' location='{}' message='{}' backtrace='{}'",
            thread_name, location, payload, backtrace
        ));

        previous_hook(panic_info);
    }));
}

fn write_log_line(level: &str, message: &str) {
    let Some(file) = LOG_FILE.get() else {
        return;
    };

    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut handle) = file.lock() {
        let _ = writeln!(handle, "{} [{}] {}", timestamp, level, message);
        let _ = handle.flush();
    }
}

fn rotate_log_if_needed(log_path: &Path) -> std::io::Result<()> {
    let Ok(metadata) = fs::metadata(log_path) else {
        return Ok(());
    };

    if metadata.len() < MAX_LOG_SIZE_BYTES {
        return Ok(());
    }

    let rotated_path = log_path.with_extension("previous.log");
    let _ = fs::remove_file(&rotated_path);
    fs::rename(log_path, rotated_path)
}
