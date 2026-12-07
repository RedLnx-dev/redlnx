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

//! The one HTTP client and the one transfer behind every download RedLnx
//! makes while running: runtime flavours, feature models, camera looks,
//! plugins and the search model weights.
//!
//! The client uses the proxy set in Settings ([`set_proxy`]), or else the
//! operating system's (Windows Internet Options, macOS network settings) and
//! the `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` environment; a PAC
//! script or WPAD discovery is not evaluated.
//! Every redirect hop is HTTPS, and a transfer that starts on an allow-listed
//! host only follows redirects to allow-listed hosts and their CDNs.
//!
//! Bytes land in `<archive>.part` and are renamed only after the pin matches,
//! so no caller opens a half-written file. An interrupted or stopped transfer
//! resumes with `Range`; a `200` answer restarts from zero rather than
//! appending to a stale prefix. Timeouts are per read, never a total deadline:
//! a 1.4 GB bundle on a slow link is normal, a server that stops sending is not.

use crate::clip::{ALLOWED_DOWNLOAD_HOSTS, validate_download_url};
use reqwest::StatusCode;
use reqwest::blocking::{Client, Response};
use reqwest::header::{CONTENT_RANGE, RANGE};
use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REDIRECTS: usize = 10;
const CHUNK_BYTES: usize = 256 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

/// Where the allow-listed hosts send their files: GitHub's asset CDN and the
/// Hugging Face CDNs. The SHA-256 pin still judges every byte.
const REDIRECT_DOMAINS: [&str; 3] = [".githubusercontent.com", ".hf.co", ".huggingface.co"];

/// Stages of one artifact install, as the UI shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallPhase {
    Download,
    /// The server refused to resume: the partial file is dropped and the
    /// transfer starts again from zero.
    Restart,
    Verify,
    Extract,
    /// The verified set is staged and waits for the next start.
    Pending,
}

/// The one progress event of the install pipeline (`runtime-install-progress`).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub artifact: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flavour: Option<String>,
    pub phase: InstallPhase,
    pub bytes: u64,
    pub total: u64,
    /// Transfer rate over the last progress window; `0` outside a download.
    pub bytes_per_second: u64,
    pub package_index: usize,
    pub package_count: usize,
}

/// Where install progress goes. A caller with no UI passes [`no_progress`].
pub type ProgressSink<'a> = &'a dyn Fn(InstallProgress);

pub fn no_progress(_: InstallProgress) {}

/// One pinned artifact: where it comes from, what it must hash to, and where
/// it sits in a multi-package install.
pub struct ArchiveSpec<'a> {
    pub url: &'a str,
    /// The file under the cache directory; may name a subdirectory.
    pub archive_name: &'a str,
    pub label: &'a str,
    pub expected_sha256: Option<&'a str>,
    pub expected_size: Option<u64>,
    /// Whether the URL must come from the hosted allow-list. A user override
    /// has no known-good hash, so it is only HTTPS-gated.
    pub host_locked: bool,
    pub flavour: Option<&'a str>,
    pub package_index: usize,
    pub package_count: usize,
}

impl ArchiveSpec<'_> {
    fn progress(&self, phase: InstallPhase, bytes: u64, total: u64) -> InstallProgress {
        self.progress_at(phase, bytes, total, 0)
    }

    fn progress_at(
        &self,
        phase: InstallPhase,
        bytes: u64,
        total: u64,
        bytes_per_second: u64,
    ) -> InstallProgress {
        InstallProgress {
            artifact: self.archive_name.to_string(),
            flavour: self.flavour.map(str::to_string),
            phase,
            bytes,
            total,
            bytes_per_second,
            package_index: self.package_index,
            package_count: self.package_count,
        }
    }
}

#[derive(Debug)]
pub struct FetchedArchive {
    pub path: PathBuf,
    /// `false` when a verified copy was already in the cache.
    pub downloaded: bool,
}

/// A failed download in one line the user can act on. A local file error
/// keeps its path and the OS error as the source, so the caller can tell a
/// security product's refusal apart.
#[derive(Debug)]
pub struct DownloadError {
    message: String,
    file: Option<(PathBuf, std::io::Error)>,
}

impl DownloadError {
    fn new(message: String) -> Self {
        Self {
            message,
            file: None,
        }
    }

    fn file(message: String, path: &Path, error: std::io::Error) -> Self {
        Self {
            message,
            file: Some((path.to_path_buf(), error)),
        }
    }

    /// The local file an open, write, rename or removal failed on.
    pub fn path(&self) -> Option<&Path> {
        self.file.as_ref().map(|(path, _)| path.as_path())
    }
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for DownloadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.file
            .as_ref()
            .map(|(_, error)| error as &(dyn Error + 'static))
    }
}

impl From<DownloadError> for String {
    fn from(error: DownloadError) -> Self {
        error.message
    }
}

fn allowed_host(host: &str) -> bool {
    ALLOWED_DOWNLOAD_HOSTS.contains(&host)
}

fn redirect_allowed(host: &str) -> bool {
    allowed_host(host) || REDIRECT_DOMAINS.iter().any(|domain| host.ends_with(domain))
}

/// The supply-chain gate on every hop, not only the URL a caller passed.
fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        // `previous` starts with the URL the caller asked for.
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        let locked = attempt
            .previous()
            .first()
            .and_then(reqwest::Url::host_str)
            .is_some_and(allowed_host);
        let next = attempt.url();
        if next.scheme() != "https" {
            let message = format!("refusing a redirect to non-HTTPS {next} (supply-chain guard)");
            return attempt.error(message);
        }
        if locked && !next.host_str().is_some_and(redirect_allowed) {
            let message = format!(
                "refusing a redirect to host {:?} outside the allow-list (supply-chain guard)",
                next.host_str().unwrap_or("")
            );
            return attempt.error(message);
        }
        attempt.follow()
    })
}

/// A proxy set in Settings, used instead of the system's. The login, when
/// `username` is set, goes as HTTP Basic authentication.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ManualProxy {
    pub url: String,
    pub username: String,
    pub password: String,
}

struct Shared {
    proxy: Option<ManualProxy>,
    client: Option<Result<Client, String>>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared {
    proxy: None,
    client: None,
});

/// Routes the requests made from now on through `proxy`, or through the
/// system's with `None`. A transfer already running keeps its connection.
pub fn set_proxy(proxy: Option<ManualProxy>) {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if shared.proxy != proxy {
        *shared = Shared {
            proxy,
            client: None,
        };
    }
}

/// The shared client: the proxy of [`set_proxy`] or the system's, connect
/// and per-read timeouts, the redirect gate. A caller with a shorter budget
/// sets it per request.
pub fn client() -> Result<Client, String> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    let Shared { proxy, client } = &mut *shared;
    client
        .get_or_insert_with(|| build_client(proxy.as_ref()))
        .clone()
}

fn build_client(proxy: Option<&ManualProxy>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        // Blocking `timeout` applies per connect/read/write operation
        // (`Response::read` wraps every chunk), not to the transfer.
        .timeout(READ_TIMEOUT)
        .redirect(redirect_policy());
    if let Some(proxy) = proxy {
        // The address is not echoed back: it may carry a login.
        let mut manual = reqwest::Proxy::all(proxy.url.as_str())
            .map_err(|_| "The proxy set in Settings is not a valid address.".to_string())?;
        if !proxy.username.is_empty() {
            manual = manual.basic_auth(&proxy.username, &proxy.password);
        }
        // An explicit proxy turns the system's off.
        builder = builder.proxy(manual);
    }
    builder
        .build()
        .map_err(|error| format!("Failed to create the download client: {error}"))
}

/// Fetch `spec` into `cache_dir`, resuming and verifying. The supply-chain
/// gate runs before any network I/O. A set `stop` flag ends the transfer
/// between chunks and keeps the partial file for the next attempt.
pub fn fetch_pinned(
    spec: &ArchiveSpec<'_>,
    cache_dir: &Path,
    progress: ProgressSink<'_>,
    stop: Option<&AtomicBool>,
) -> Result<FetchedArchive, DownloadError> {
    validate_download_url(spec.url, spec.host_locked).map_err(DownloadError::new)?;
    fetch_verified(spec, cache_dir, progress, stop)
}

fn fetch_verified(
    spec: &ArchiveSpec<'_>,
    cache_dir: &Path,
    progress: ProgressSink<'_>,
    stop: Option<&AtomicBool>,
) -> Result<FetchedArchive, DownloadError> {
    let final_path = cache_dir.join(spec.archive_name);
    let part_path = cache_dir.join(format!("{}.part", spec.archive_name));
    let folder = final_path.parent().unwrap_or(cache_dir);
    fs::create_dir_all(folder).map_err(|error| {
        DownloadError::file(
            format!(
                "Failed to create the download folder {}: {error}",
                folder.display()
            ),
            folder,
            error,
        )
    })?;

    if final_path.is_file() {
        progress(spec.progress(InstallPhase::Verify, 0, 0));
        match verify_pin(&final_path, spec) {
            Ok(()) => {
                return Ok(FetchedArchive {
                    path: final_path,
                    downloaded: false,
                });
            }
            Err(error) => {
                tracing::warn!(
                    archive = spec.archive_name,
                    %error,
                    "cached archive failed its pin; re-downloading"
                );
                fs::remove_file(&final_path).map_err(|error| {
                    DownloadError::file(
                        format!(
                            "Failed to remove the invalid cached {}: {error}",
                            spec.label
                        ),
                        &final_path,
                        error,
                    )
                })?;
            }
        }
    }

    let client = client().map_err(DownloadError::new)?;
    let mut restarted = false;
    loop {
        let resume_from = part_len(&part_path);
        let mut request = client.get(spec.url);
        if resume_from > 0 {
            request = request.header(RANGE, format!("bytes={resume_from}-"));
        }
        let response = request
            .send()
            .map_err(|error| request_failure(spec, &error))?;
        let status = response.status();

        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            drop(response);
            // Nothing past what we have: the part is complete or garbage, and
            // the pin decides.
            if resume_from > 0 && verify_pin(&part_path, spec).is_ok() {
                break;
            }
            discard_part(&part_path)?;
            if restarted {
                return Err(DownloadError::new(format!(
                    "Failed to download {}: the server rejected the resume request twice",
                    spec.label
                )));
            }
            restarted = true;
            progress(spec.progress(InstallPhase::Restart, 0, 0));
            continue;
        }

        let response = response
            .error_for_status()
            .map_err(|error| request_failure(spec, &error))?;
        let append = status == StatusCode::PARTIAL_CONTENT && resumes_at(&response, resume_from);
        if resume_from > 0 && !append {
            discard_part(&part_path)?;
            progress(spec.progress(InstallPhase::Restart, 0, 0));
        }

        let already = if append { resume_from } else { 0 };
        let remaining = response.content_length();
        if let Some(remaining) = remaining {
            ensure_space(spec, folder, remaining)?;
        }
        let total = remaining.unwrap_or(0) + already;
        stream_to_part(response, &part_path, already, total, spec, progress, stop)?;
        break;
    }

    progress(spec.progress(InstallPhase::Verify, 0, 0));
    if let Err(error) = verify_pin(&part_path, spec) {
        let _ = fs::remove_file(&part_path);
        return Err(DownloadError::new(error));
    }
    fs::rename(&part_path, &final_path).map_err(|error| {
        DownloadError::file(
            format!(
                "Failed to install {} as {}: {error}",
                spec.label,
                final_path.display()
            ),
            &final_path,
            error,
        )
    })?;
    Ok(FetchedArchive {
        path: final_path,
        downloaded: true,
    })
}

/// What a failed request means for the user, in one line; the raw error
/// goes to the log.
fn request_failure(spec: &ArchiveSpec<'_>, error: &reqwest::Error) -> DownloadError {
    tracing::warn!(url = spec.url, %error, "download request failed");
    let requested = reqwest::Url::parse(spec.url).ok();
    let requested = requested.as_ref();
    let host = error
        .url()
        .or(requested)
        .and_then(reqwest::Url::host_str)
        .unwrap_or("the download server")
        .to_string();
    // The causes only: the top error's text carries the URL.
    let chain: String = std::iter::successors(error.source(), |&error| error.source())
        .map(|error| error.to_string().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(": ");
    let reason = if let Some(status) = error.status() {
        let code = status.as_u16();
        match code {
            404 | 410 => format!("{host} no longer has this file (HTTP {code})."),
            407 => format!(
                "the proxy asks for a login (HTTP 407). Enter it under Proxy in Settings, or ask for {host} to be allowed."
            ),
            401 | 403 | 451 => format!(
                "{host} refused the download (HTTP {code}). A firewall or web filter may block it."
            ),
            429 => format!("{host} is limiting requests (HTTP 429). Retry later."),
            500..=599 => format!("{host} is failing (HTTP {code}). Retry later."),
            _ => format!("{host} answered HTTP {code}."),
        }
    } else if error.is_redirect() {
        format!("{host} redirected the download elsewhere: {chain}.")
    } else if error.is_timeout() {
        format!("{host} stopped responding. Check the connection and retry; the download resumes.")
    } else if chain.contains("dns error") {
        format!(
            "cannot resolve {host}. The computer is offline or DNS is blocked; check the network or proxy."
        )
    } else if chain.contains("certificate") || chain.contains("handshake") {
        format!(
            "the secure connection to {host} was refused. A proxy or antivirus inspecting HTTPS must have its certificate trusted by the system."
        )
    } else if chain.contains("tunnel") || chain.contains("proxy") {
        format!("the proxy refused the connection to {host}. Check the proxy settings.")
    } else if error.is_connect() {
        format!("cannot reach {host}. Check the connection, proxy or firewall, then retry.")
    } else {
        format!("the connection to {host} dropped. Retry; the download resumes.")
    };
    DownloadError::new(format!("Failed to download {}: {reason}", spec.label))
}

/// The bytes still to come must fit on the volume before any is written.
fn ensure_space(spec: &ArchiveSpec<'_>, folder: &Path, needed: u64) -> Result<(), DownloadError> {
    let free = match fs4::available_space(folder) {
        Ok(free) => free,
        Err(error) => {
            tracing::warn!(folder = %folder.display(), %error, "free space unknown; downloading");
            return Ok(());
        }
    };
    if free >= needed {
        return Ok(());
    }
    Err(DownloadError::new(format!(
        "Not enough disk space for {}: {} needed, {} free in {}. Free some space and retry.",
        spec.label,
        gigabytes(needed),
        gigabytes(free),
        folder.display()
    )))
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}

fn part_len(part_path: &Path) -> u64 {
    fs::metadata(part_path)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .unwrap_or(0)
}

fn discard_part(part_path: &Path) -> Result<(), DownloadError> {
    if part_path.exists() {
        fs::remove_file(part_path).map_err(|error| {
            DownloadError::file(
                format!(
                    "Failed to drop the partial download {}: {error}",
                    part_path.display()
                ),
                part_path,
                error,
            )
        })?;
    }
    Ok(())
}

/// Whether a `206` really continues our part: `Content-Range: bytes <start>-…`
/// must start exactly where the file ends. A server answering a different
/// range would otherwise splice a hole into the archive.
fn resumes_at(response: &Response, resume_from: u64) -> bool {
    let Some(header) = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some(range) = header.trim().strip_prefix("bytes ") else {
        return false;
    };
    range
        .split('-')
        .next()
        .and_then(|start| start.trim().parse::<u64>().ok())
        .is_some_and(|start| start == resume_from)
}

/// Appends after `already` bytes of an earlier attempt, or starts the part
/// over when `already` is zero.
fn stream_to_part(
    mut response: Response,
    part_path: &Path,
    already: u64,
    total: u64,
    spec: &ArchiveSpec<'_>,
    progress: ProgressSink<'_>,
    stop: Option<&AtomicBool>,
) -> Result<(), DownloadError> {
    let append = already > 0;
    let mut output = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(part_path)
        .map_err(|error| {
            DownloadError::file(
                format!(
                    "Failed to open the partial download {}: {error}",
                    part_path.display()
                ),
                part_path,
                error,
            )
        })?;

    let mut written = already;
    let mut buffer = vec![0_u8; CHUNK_BYTES];
    let mut last_emit = Instant::now();
    let mut last_written = written;
    let outcome = (|| -> Result<(), DownloadError> {
        loop {
            if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                return Err(DownloadError::new(format!(
                    "Download of {} stopped; it resumes on the next attempt",
                    spec.label
                )));
            }
            let read = response.read(&mut buffer).map_err(|error| {
                tracing::warn!(url = spec.url, %error, "download read failed");
                DownloadError::new(format!(
                    "Failed to download {}: the connection dropped ({error}). Retry; the download resumes.",
                    spec.label
                ))
            })?;
            if read == 0 {
                return Ok(());
            }
            output.write_all(&buffer[..read]).map_err(|error| {
                let message = if error.kind() == std::io::ErrorKind::StorageFull {
                    format!(
                        "Not enough disk space for {} in {}. Free some space and retry.",
                        spec.label,
                        part_path.parent().unwrap_or(part_path).display()
                    )
                } else {
                    format!("Failed writing {}: {error}", spec.label)
                };
                DownloadError::file(message, part_path, error)
            })?;
            written += read as u64;
            let window = last_emit.elapsed();
            if window >= PROGRESS_INTERVAL {
                // Rate over the window just closed, not since the start, so
                // resumed bytes and stalls are not averaged away.
                let rate = ((written - last_written) as f64 / window.as_secs_f64()) as u64;
                progress(spec.progress_at(InstallPhase::Download, written, total, rate));
                last_emit = Instant::now();
                last_written = written;
            }
        }
    })();
    // Windows will not delete an open file: release the handle before the
    // caller can decide to drop the part.
    drop(output);
    outcome?;
    progress(spec.progress(InstallPhase::Download, written, total.max(written)));
    Ok(())
}

/// Size then hash, so a truncated transfer is diagnosed without reading
/// gigabytes. No pin (a custom URL) passes.
fn verify_pin(path: &Path, spec: &ArchiveSpec<'_>) -> Result<(), String> {
    if let Some(expected) = spec.expected_size {
        let actual = part_len(path);
        if actual != expected {
            return Err(format!(
                "{} size mismatch: expected {expected}, got {actual}",
                spec.label
            ));
        }
    }
    if let Some(expected) = spec.expected_sha256 {
        let actual = crate::runtime::file_sha256(path, None)
            .map_err(|error| format!("Failed to read {} for checksum: {error}", path.display()))?;
        if actual != expected {
            return Err(format!(
                "{} checksum mismatch: expected {expected}, got {actual}. The download is \
                 corrupt or the upstream asset changed; the bad file was removed, so retry.",
                spec.label
            ));
        }
    }
    Ok(())
}
