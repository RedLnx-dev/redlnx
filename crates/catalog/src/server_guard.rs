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

//! Ties the catalog server to the life of the app on Linux. `pg_ctl` detaches
//! the server it starts, so a killed app leaves it running; in a Flatpak it is
//! then out of reach, each launch being a sandbox with its own PID namespace.
//!
//! The lock on `catalog.lock` says who owns the server, in every namespace. A
//! `flock` process started with the server waits for that lock: it gets it when
//! the app is gone, however it ended, and stops the server before it lets go. A
//! restart of the app hands the open lock to the process it starts: the lock is
//! never free, so the server runs on.

use std::fs::File;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use postgresql_embedded::{BOOTSTRAP_DATABASE, Settings};
use sqlx::{Connection, PgConnection};

use super::cluster_recovery::{self, LOCK_FILE};
use super::{COMMAND_TIMEOUT, PG_CTL_BIN, own_pid_file};
use crate::error::{CatalogError, Result};

/// How long an open waits for the guard of an app that died: the checkpoint of a
/// stop after many writes takes 5 s on an SSD, the margin covers a slow disk.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long that guard has to begin the stop.
const STOP_BEGINS: Duration = Duration::from_secs(2);
/// How long whatever listens on the pid file's port has to answer.
const ANSWER_WAIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(100);

/// The catalog lock a restart handed to this process, until a catalog opens.
static HANDED_OVER: Mutex<Option<(PathBuf, File)>> = Mutex::new(None);

/// The process that stops the server once the app is gone. Dropped by an owner
/// that stopped the server itself.
pub(super) struct ServerGuard(Child);

impl ServerGuard {
    /// `None` where it cannot start: the catalog opens all the same, and a
    /// server left behind is reclaimed at the next open.
    pub(super) fn start(root: &Path, settings: &Settings) -> Option<Self> {
        Command::new("flock")
            .arg(root.join(LOCK_FILE))
            .arg(settings.binary_dir().join(PG_CTL_BIN))
            .arg("stop")
            .arg("-D")
            .arg(&settings.data_dir)
            .args(["-m", "fast", "-w"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // A Ctrl+C in the app's terminal must not end the guard too.
            .process_group(0)
            .spawn()
            .inspect_err(|error| {
                tracing::warn!(%error, "no guard for the catalog server: it outlives a killed app");
            })
            .ok()
            .map(Self)
    }
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Leaves the catalog server running through the restart that follows: the lock
/// stays open in the process this one starts.
pub fn keep_server_through_restart() {
    for (lock, _) in open_locks() {
        set_descriptor_flags(lock, 0);
    }
}

/// Takes the catalog lock a restart left open. For the start of `main`, before
/// a catalog opens or another process starts. The lock of a catalog that is not
/// the one opened next is let go there, and its guard stops its server.
pub fn take_over_server() {
    for (lock, path) in open_locks() {
        set_descriptor_flags(lock, libc::FD_CLOEXEC);
        // SAFETY: inherited, so nothing in this process owns the descriptor.
        let file = unsafe { File::from_raw_fd(lock) };
        *HANDED_OVER.lock().unwrap_or_else(PoisonError::into_inner) = Some((path, file));
    }
}

/// The catalog locks this process has open.
fn open_locks() -> Vec<(RawFd, PathBuf)> {
    let Ok(descriptors) = std::fs::read_dir("/proc/self/fd") else {
        return Vec::new();
    };
    descriptors
        .flatten()
        .filter_map(|entry| {
            let path = std::fs::read_link(entry.path()).ok()?;
            let descriptor = entry.file_name().to_str()?.parse().ok()?;
            (path.file_name()? == LOCK_FILE).then_some((descriptor, path))
        })
        .collect()
}

fn set_descriptor_flags(descriptor: RawFd, flags: libc::c_int) {
    // SAFETY: sets the flags of a descriptor; no memory is passed.
    if unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags) } == -1 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(%error, "catalog lock not handed over");
    }
}

/// The lock of the cluster in `root`, and whether a restart handed it over with
/// the server running. A lock still held by the guard of an app that died is
/// waited for; one held by a running app is not.
pub(super) async fn claim(root: &Path) -> Result<(File, bool)> {
    let handed_over = HANDED_OVER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some((path, lock)) = handed_over
        && std::fs::canonicalize(root.join(LOCK_FILE)).is_ok_and(|own| own == path)
    {
        return Ok((lock, true));
    }
    let started = Instant::now();
    loop {
        let waited = started.elapsed();
        match cluster_recovery::claim(root) {
            Err(CatalogError::Busy(_))
                if waited < STOP_BEGINS || (waited < STOP_WAIT && !server_stays_up(root)?) =>
            {
                tokio::time::sleep(POLL).await;
            }
            claimed => return claimed.map(|lock| (lock, false)),
        }
    }
}

/// Whether the server of `root` runs and nobody is stopping it: the eighth line
/// of its pid file is its state.
fn server_stays_up(root: &Path) -> Result<bool> {
    Ok(own_pid_file(&root.join("data"))?
        .is_some_and(|pid_file| pid_file.lines().nth(7).map(str::trim) != Some("stopping")))
}

/// The server that answers for this data directory, in whichever PID namespace:
/// its settings, with the port its pid file names, and a session of the
/// superuser. `None` too for one that is not ready, or for a program that took
/// the port since.
pub(super) async fn live_server(settings: &Settings) -> Result<Option<(Settings, PgConnection)>> {
    let Some(port) = own_pid_file(&settings.data_dir)?
        .and_then(|pid_file| pid_file.lines().nth(3)?.trim().parse().ok())
    else {
        return Ok(None);
    };
    let server = Settings {
        port,
        ..settings.clone()
    };
    let url = server.url(BOOTSTRAP_DATABASE);
    let Ok(Ok(mut connection)) =
        tokio::time::timeout(ANSWER_WAIT, PgConnection::connect(&url)).await
    else {
        return Ok(None);
    };
    let own = std::fs::canonicalize(&settings.data_dir)?;
    let named = sqlx::query_scalar::<_, String>("SHOW data_directory")
        .fetch_one(&mut connection)
        .await;
    let is_own =
        named.is_ok_and(|named| std::fs::canonicalize(named).is_ok_and(|named| named == own));
    Ok(is_own.then_some((server, connection)))
}

pub(super) fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// Stops the server another sandbox left on this data directory, or removes the
/// pid file of one that is gone. The pid in that file belongs to the namespace
/// that wrote it: here `pg_ctl` misses a live server, or takes any process with
/// that number for it. The shared memory the file names says whether the server
/// lives, since the sandboxes share it (`--share=ipc`); its port, which they
/// share too, reaches it, and it stops itself from inside its own namespace.
pub(super) async fn reclaim_across_sandboxes(settings: &Settings) -> Result<()> {
    let deadline = Instant::now() + COMMAND_TIMEOUT;
    let mut asked = false;
    // The server removes its pid file last.
    while let Some(pid_file) = own_pid_file(&settings.data_dir)? {
        if !shared_memory_in_use(&pid_file) {
            std::fs::remove_file(settings.data_dir.join("postmaster.pid"))?;
            return Ok(());
        }
        if !asked && let Some((_, mut connection)) = live_server(settings).await? {
            // The stop ends this session as well: the pid file tells the outcome.
            let _ = sqlx::query(
                "COPY (SELECT 1) TO PROGRAM 'read -r pid < postmaster.pid && kill -INT \"$pid\"'",
            )
            .execute(&mut connection)
            .await;
            asked = true;
        }
        if Instant::now() > deadline {
            return Err(std::io::Error::other(
                "cannot stop the catalog server left running in another sandbox",
            )
            .into());
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
}

/// Whether processes are attached to the shared memory in the seventh line of the
/// pid file, a key and an id. PostgreSQL makes the key from the data directory's
/// inode and writes it widened, a negative one past 63 bits; the id alone may
/// name another program's segment after a reboot.
fn shared_memory_in_use(pid_file: &str) -> bool {
    let mut numbers = pid_file
        .lines()
        .nth(6)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::parse::<u64>);
    let (Some(Ok(key)), Some(Ok(id))) = (numbers.next(), numbers.next()) else {
        return false;
    };
    // SAFETY: plain data the call below fills.
    let mut segment: libc::shmid_ds = unsafe { std::mem::zeroed() };
    // SAFETY: reads the state of a segment into a live out-parameter.
    let read = unsafe { libc::shmctl(id as libc::c_int, libc::IPC_STAT, &mut segment) };
    read == 0 && segment.shm_perm.__key == key as libc::key_t && segment.shm_nattch > 0
}
