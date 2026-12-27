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

//! Embedded PostgreSQL startup and ownership. The server is the PostgreSQL 16
//! tree with pgvector that the app bundles (`crates/app/build.rs`), so opening a
//! catalog needs no network. A catalog's first open runs `initdb` in
//! `<catalog>/library/data` with a locale every platform has, so the folder
//! opens on Windows, macOS and Linux alike; later opens start that cluster.
//! A cluster requires durable writes and exclusive ownership before offline
//! recovery; the server the tests share (`test_cluster.rs`) does not.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

#[path = "cluster_recovery.rs"]
mod cluster_recovery;
#[path = "migration_repair.rs"]
mod migration_repair;
#[cfg(target_os = "linux")]
#[path = "server_guard.rs"]
mod server_guard;
#[path = "test_cluster.rs"]
mod test_cluster;

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use postgresql_embedded::{
    BOOTSTRAP_DATABASE, BOOTSTRAP_SUPERUSER, PostgreSQL, Settings, VersionReq,
};
use serde::Serialize;
use sqlx::{Connection, PgPool};

use crate::error::{CatalogError, Result};
use crate::fileops_plan::DestinationVolume;
#[cfg(target_os = "linux")]
pub use server_guard::{keep_server_through_restart, take_over_server};

const APP_DATABASE: &str = "redlnx";
/// The copy of the catalog database kept from before its last schema upgrade.
const PRE_UPGRADE_DATABASE: &str = "redlnx_before_upgrade";
/// The superuser password of a persistent cluster, beside its data directory.
const PASSWORD_FILE: &str = "pgpass";
/// The crate's 5 s per-command default is too short for a cold `initdb` or
/// `pg_ctl start` on Windows (AV scans the fresh binaries); 60 s still
/// catches a hang.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// The bundle resource holding PostgreSQL 16 with pgvector (`crates/app/build.rs`).
const BUNDLED_POSTGRESQL: &str = "postgresql";
/// SQLSTATE `disk_full`.
const DISK_FULL: &str = "53100";

/// The copy of the catalog database made before its upgrade, while it runs.
/// One persistent catalog opens per process, so one copy runs at a time.
static UPGRADE_COPY: Mutex<Option<RunningCopy>> = Mutex::new(None);

struct RunningCopy {
    /// The cluster's `base` folder: the copy is the database folder in it
    /// that is not in `existing`.
    base: PathBuf,
    existing: Vec<OsString>,
    total_bytes: u64,
}

/// How far the copy made before a catalog upgrade has got.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeCopyProgress {
    pub copied_bytes: u64,
    /// The size of the database being copied.
    pub total_bytes: u64,
}

/// The copy made before a catalog upgrade, while it runs, measured on disk:
/// PostgreSQL reports no progress for it.
pub fn upgrade_copy_progress() -> Option<UpgradeCopyProgress> {
    let running = UPGRADE_COPY.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = running.as_ref()?;
    let copied_bytes = std::fs::read_dir(&copy.base)
        .ok()?
        .flatten()
        .filter(|entry| !copy.existing.contains(&entry.file_name()))
        .filter_map(|entry| std::fs::read_dir(entry.path()).ok())
        .flatten()
        .flatten()
        // Through the path: a Windows directory listing gives the size a file
        // had when it was last closed, and one file can take minutes.
        .filter_map(|file| std::fs::metadata(file.path()).ok())
        .map(|metadata| metadata.len())
        .sum();
    Some(UpgradeCopyProgress {
        copied_bytes,
        total_bytes: copy.total_bytes,
    })
}

/// The catalog migrations embedded in the binary.
pub(crate) static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

/// A live embedded catalog: the running PostgreSQL server plus a connection pool
/// to the migrated `redlnx` database.
pub struct Catalog {
    pool: PgPool,
    url: String,
    // Fields drop in declaration order: close connections, stop PostgreSQL, release ownership.
    _postgres: Option<PostgreSQL>,
    #[cfg(target_os = "linux")]
    _guard: Option<server_guard::ServerGuard>,
    _ownership: Option<std::fs::File>,
    _test_database: Option<test_cluster::TestDatabase>,
}

impl Catalog {
    /// Boot the embedded catalog.
    ///
    /// `data_dir = Some(root)` gives a persistent cluster (`root/data`, with
    /// the superuser password pinned in `root/pgpass` so a reopen can log in);
    /// `None` gives a database of the server the tests share, wiped on drop.
    ///
    /// For a persistent cluster the order matters:
    /// 1. `initdb` makes a new cluster with the PostgreSQL shipped with the app.
    /// 2. `start` brings the server up, unless a restart of the app kept it.
    /// 3. the `redlnx` database is created if missing (idempotent reopen).
    /// 4. a database made by an earlier build is prepared for its upgrade
    ///    ([`prepare_schema_upgrade`]).
    /// 5. migration `0001` runs — and it opens with `CREATE EXTENSION vector`,
    ///    served by the pgvector files shipped in the same tree.
    pub async fn open(data_dir: Option<PathBuf>) -> Result<Self> {
        let Some(root) = data_dir else {
            let (database, pool) = test_cluster::TestDatabase::take().await?;
            return Ok(Self {
                pool,
                url: database.url(),
                _postgres: None,
                #[cfg(target_os = "linux")]
                _guard: None,
                _ownership: None,
                _test_database: Some(database),
            });
        };
        #[cfg(target_os = "linux")]
        let (ownership, handed_over) = server_guard::claim(&root).await?;
        #[cfg(not(target_os = "linux"))]
        let ownership = cluster_recovery::claim(&root)?;
        refuse_foreign_cluster(&root)?;
        let installation_dir = postgres_path(&bundled_postgresql_dir()?)?;
        let settings = persistent_settings(&postgres_path(&root)?, installation_dir)?;
        #[cfg(target_os = "linux")]
        let running = if handed_over {
            server_guard::live_server(&settings).await?
        } else {
            None
        };
        #[cfg(target_os = "linux")]
        let (postgres, guard) = match running {
            // The guard started with this server still waits for the lock.
            Some((settings, _)) => {
                tracing::info!("catalog server kept through the restart");
                (PostgreSQL::new(settings), None)
            }
            None => {
                let postgres = start_cluster(settings).await?;
                let guard = server_guard::ServerGuard::start(&root, postgres.settings());
                (postgres, guard)
            }
        };
        #[cfg(not(target_os = "linux"))]
        let postgres = start_cluster(settings).await?;

        let existed = postgres.database_exists(APP_DATABASE).await?;
        if !existed {
            postgres.create_database(APP_DATABASE).await?;
        }

        let url = postgres.settings().url(APP_DATABASE);
        if existed {
            prepare_schema_upgrade(&postgres, &url).await?;
        }
        let pool = PgPool::connect(url.as_str()).await?;
        let fsync: String = sqlx::query_scalar("SHOW fsync").fetch_one(&pool).await?;
        if fsync != "on" {
            pool.close().await;
            return Err(std::io::Error::other("persistent catalog requires fsync=on").into());
        }
        MIGRATOR.run(&pool).await?;

        Ok(Self {
            pool,
            url,
            _postgres: Some(postgres),
            #[cfg(target_os = "linux")]
            _guard: guard,
            _ownership: Some(ownership),
            _test_database: None,
        })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Connection URL of the running server. sqlx 0.9 pins each connection's
    /// worker to the runtime that created it, so a thread with its own runtime
    /// (the ingest pass) opens its own pool from this URL.
    pub fn database_url(&self) -> &str {
        &self.url
    }

    /// The running server's `server_version` (e.g. `16.10`), for diagnostics.
    pub async fn server_version(&self) -> Result<String> {
        let (version,): (String,) = sqlx::query_as("SELECT current_setting('server_version')")
            .fetch_one(&self.pool)
            .await?;
        Ok(version)
    }
}

/// A pool of at most `max` connections to the server at `url`, for work that
/// must not queue behind the shared pool.
pub async fn connect_pool(url: &str, max: u32) -> Result<PgPool> {
    Ok(sqlx::postgres::PgPoolOptions::new()
        .max_connections(max)
        .connect(url)
        .await?)
}

/// The PostgreSQL tree shipped with the app, where the bundle puts its
/// resources: beside the executable (Windows, and the cargo output directory
/// the build copies them to), `Contents/Resources` on macOS, `lib/RedLnx`
/// (the product name) on Linux. Tests and tools built in this workspace run
/// the app build's stage.
///
/// Its programs are opened for reading first: an antivirus that quarantined
/// one, or a policy that refuses it, answers with its OS error code, which the
/// app classifies ([`CatalogError::Server`]); a failed `initdb` or `pg_ctl`
/// would only report text.
fn bundled_postgresql_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("the executable has no directory"))?;
    let mut candidates = vec![exe_dir.join(BUNDLED_POSTGRESQL)];
    #[cfg(target_os = "macos")]
    candidates.push(exe_dir.join("../Resources").join(BUNDLED_POSTGRESQL));
    #[cfg(target_os = "linux")]
    candidates.push(exe_dir.join("../lib/RedLnx").join(BUNDLED_POSTGRESQL));
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .with_file_name("app")
            .join("gen")
            .join(BUNDLED_POSTGRESQL),
    );
    let dir = candidates
        .into_iter()
        .find(|dir| dir.join("bin").is_dir())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "the PostgreSQL shipped with RedLnx is missing beside {}",
                    exe.display()
                ),
            )
        })?;
    for program in [PG_CTL_BIN, POSTGRES_BIN, INITDB_BIN] {
        let path = dir.join("bin").join(program);
        std::fs::File::open(&path).map_err(|source| CatalogError::Server { path, source })?;
    }
    Ok(dir)
}

/// PostgreSQL starts only on a data directory its user owns: a catalog that
/// another account of this computer made is refused here by name, before the
/// server's start fails with text alone.
#[cfg(unix)]
fn refuse_foreign_cluster(root: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let owner = match std::fs::metadata(root.join("data")) {
        Ok(metadata) => metadata.uid(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    // A file made now belongs to this process's user.
    let user = tempfile::tempfile_in(root)?.metadata()?.uid();
    if owner != user {
        return Err(CatalogError::ForeignOwner(root.display().to_string()));
    }
    Ok(())
}

#[cfg(not(unix))]
fn refuse_foreign_cluster(_root: &Path) -> Result<()> {
    Ok(())
}

/// A free port on loopback for the server. Only loopback is probed: a probe on
/// every interface makes the macOS firewall ask about incoming connections.
fn reserve_loopback_port() -> Result<u16> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// Starts the server of the persistent cluster in `settings`, for its owner.
async fn start_cluster(mut settings: Settings) -> Result<PostgreSQL> {
    settings.port = reserve_loopback_port()?;
    if !settings.data_dir.join("postgresql.conf").exists() {
        initialize_cluster(&settings).await?;
    }
    #[cfg(target_os = "linux")]
    if server_guard::in_flatpak() {
        server_guard::reclaim_across_sandboxes(&settings).await?;
    }
    let mut postgres = PostgreSQL::new(settings);
    let started = async {
        reclaim_orphaned_cluster(&postgres)?;
        cluster_recovery::prepare(&postgres)?;
        start_postgres(&mut postgres).await
    }
    .await;
    if let Err(error) = started {
        // `Drop` takes any pid file for its own server and stops the one it
        // names: a value that started nothing must not be dropped then.
        if holds_copied_pid_file(&postgres.settings().data_dir) {
            std::mem::forget(postgres);
        }
        return Err(error);
    }
    Ok(postgres)
}

/// The text of `postmaster.pid`, when there is one and it is of `data_dir`. One
/// copied with the data dir names another cluster's server; it is left alone:
/// the start overwrites a dead pid and refuses a live one.
fn own_pid_file(data_dir: &Path) -> Result<Option<String>> {
    match std::fs::read(data_dir.join("postmaster.pid")) {
        Ok(bytes) => {
            Ok(Some(pid_file_text(&bytes)).filter(|text| pid_file_names_data_dir(text, data_dir)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Stop a postmaster still holding our data dir: `pg_ctl start` detaches it, so
/// a killed app leaves it running where no guard (`server_guard.rs`) stops it.
/// The app is single-instance (`main.rs`), so such a server is orphaned. Keyed
/// on our data dir, never on process name. Offline preparation requires a
/// successful stop.
fn reclaim_orphaned_cluster(postgres: &PostgreSQL) -> Result<()> {
    let settings = postgres.settings();
    let data_dir = &settings.data_dir;
    if own_pid_file(data_dir)?.is_none() {
        return Ok(());
    }
    let pg_ctl = settings.binary_dir().join(PG_CTL_BIN);
    if !pg_ctl.exists() {
        return Err(std::io::Error::other("cannot check catalog: pg_ctl is missing").into());
    }
    let data_arg = data_dir.to_string_lossy().into_owned();

    // pg_ctl status: 0 = running; 3 = stale pid file, which pg_ctl start clears.
    let status = pg_ctl_command(&pg_ctl)
        .args(["status", "-D", &data_arg])
        .status()?;
    if status.code() == Some(3) {
        return Ok(());
    }
    if !status.success() {
        return Err(std::io::Error::other(format!("cannot check catalog server: {status}")).into());
    }

    let status = pg_ctl_command(&pg_ctl)
        .args(["stop", "-D", &data_arg, "-m", "fast", "-w"])
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!("cannot stop catalog server: {status}")).into());
    }
    Ok(())
}

/// Whether `postmaster.pid` belongs to `data_dir`: its line 2 is the data
/// directory its server runs on, as PostgreSQL made it absolute. Separators,
/// a trailing separator, a verbatim prefix and, on Windows, case do not count.
fn pid_file_names_data_dir(pid_file: &str, data_dir: &Path) -> bool {
    let normalize = |path: &str| {
        let path = path.trim().replace('\\', "/");
        let path = path
            .strip_prefix("//?/")
            .unwrap_or(&path)
            .trim_end_matches('/');
        if cfg!(windows) {
            path.to_lowercase()
        } else {
            path.to_string()
        }
    };
    let data_dir = std::path::absolute(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    pid_file.lines().nth(1).is_some_and(|line| {
        normalize(line) == normalize(&data_dir.to_string_lossy())
            // The same folder by another path: `/home` links to `/var/home` on some
            // systems.
            || cfg!(target_os = "linux")
                && std::fs::canonicalize(line)
                    .is_ok_and(|named| std::fs::canonicalize(&data_dir).is_ok_and(|own| own == named))
    })
}

/// A `postmaster.pid` copied with the data directory from another cluster.
fn holds_copied_pid_file(data_dir: &Path) -> bool {
    std::fs::read(data_dir.join("postmaster.pid"))
        .is_ok_and(|bytes| !pid_file_names_data_dir(&pid_file_text(&bytes), data_dir))
}

/// `postmaster.pid` as text. PostgreSQL writes the data directory in it as it
/// got it: on Windows in the ANSI code page, so an accented folder name is not
/// UTF-8 there.
fn pid_file_text(bytes: &[u8]) -> String {
    #[cfg(windows)]
    return ansi::decode(bytes);
    #[cfg(not(windows))]
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
const PG_CTL_BIN: &str = "pg_ctl.exe";
#[cfg(not(windows))]
const PG_CTL_BIN: &str = "pg_ctl";
#[cfg(windows)]
const POSTGRES_BIN: &str = "postgres.exe";
#[cfg(not(windows))]
const POSTGRES_BIN: &str = "postgres";
#[cfg(windows)]
const INITDB_BIN: &str = "initdb.exe";
#[cfg(not(windows))]
const INITDB_BIN: &str = "initdb";

fn pg_ctl_command(pg_ctl: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(pg_ctl);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command
        .env("PGDATABASE", "")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

async fn start_postgres(postgres: &mut PostgreSQL) -> Result<()> {
    #[cfg(not(windows))]
    postgres.start().await?;

    #[cfg(windows)]
    {
        let settings = postgres.settings();
        // Outside the data dir: after a crash PostgreSQL fsyncs every file in
        // it, and the log pg_ctl holds open fails that open with a sharing
        // violation retried for 30 s (src/port/open.c).
        let inside = settings.data_dir.join("start.log");
        let log = settings.data_dir.with_file_name("start.log");
        if !log.exists() {
            // The history logged inside by earlier versions follows the log.
            let _ = std::fs::rename(&inside, &log);
        }
        let mut options = vec![format!("-F -p {}", settings.port)];
        options.extend(
            settings
                .configuration
                .iter()
                .map(|(key, value)| format!("-c {key}={value}")),
        );
        let status = std::process::Command::new(settings.binary_dir().join("pg_ctl.exe"))
            .creation_flags(0x0800_0000)
            .env("PGDATABASE", "")
            .args([
                "start",
                "-D",
                settings.data_dir.to_string_lossy().as_ref(),
                "-l",
                log.to_string_lossy().as_ref(),
                "-o",
                &options.join(" "),
                "-w",
            ])
            // PostgreSQL inherits pg_ctl's handles; pipes keep command runners open on Windows.
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other(format!("pg_ctl start failed with {status}")).into());
        }
    }

    Ok(())
}

/// The settings of the persistent cluster in `root`, built field by field:
/// the crate's defaults make two temporary folders, one of them for a copy of
/// the superuser password, and nothing here uses them.
fn persistent_settings(root: &Path, installation_dir: PathBuf) -> Result<Settings> {
    let configuration = [
        ("fsync", "on"),
        ("full_page_writes", "on"),
        ("synchronous_commit", "off"),
        ("lc_messages", "C"),
    ];
    Ok(Settings {
        releases_url: String::new(),
        version: VersionReq::STAR,
        installation_dir,
        password_file: root.join(PASSWORD_FILE),
        data_dir: root.join("data"),
        host: "localhost".to_string(),
        port: 0,
        username: BOOTSTRAP_SUPERUSER.to_string(),
        password: persistent_password(root)?,
        temporary: false,
        timeout: Some(COMMAND_TIMEOUT),
        configuration: HashMap::from(configuration.map(|(key, value)| (key.into(), value.into()))),
        trust_installation_dir: true,
        socket_dir: None,
    })
}

/// `initdb` for a new cluster, with a locale every platform has: UTF-8, the
/// libc `C` locale and ICU's root collation, which still sorts and folds case
/// by language rules. A cluster made with the OS locale does not start where
/// that locale is missing (another OS, a language pack removed).
async fn initialize_cluster(settings: &Settings) -> Result<()> {
    let mut command = pg_ctl_command(&settings.binary_dir().join(INITDB_BIN));
    command
        .arg("-D")
        .arg(&settings.data_dir)
        .args(["-U", BOOTSTRAP_SUPERUSER, "--auth=password", "--pwfile"])
        .arg(&settings.password_file)
        .args([
            "--encoding=UTF8",
            "--locale=C",
            "--locale-provider=icu",
            "--icu-locale=und",
        ])
        .stderr(std::process::Stdio::piped());
    let output = tokio::time::timeout(
        COMMAND_TIMEOUT,
        tokio::process::Command::from(command)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "initdb did not finish"))??;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "initdb failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
        .into());
    }
    Ok(())
}

/// Before the migrations run on a database made by an earlier build: the
/// checksums of migrations edited only in their comments are brought up to
/// date, and when migrations are pending the database is copied to
/// [`PRE_UPGRADE_DATABASE`] in the same cluster, replacing the copy of the
/// previous upgrade, so a faulty upgrade can be undone. A copy the catalog's
/// disk cannot hold fails the open with the space it needs; its progress is
/// [`upgrade_copy_progress`].
async fn prepare_schema_upgrade(postgres: &PostgreSQL, url: &str) -> Result<()> {
    let mut connection = sqlx::PgConnection::connect(url).await?;
    let applied = migration_repair::adopt_comment_only_edits(&mut connection).await;
    // The copy needs the database without sessions.
    connection.close().await?;
    let applied = applied?;
    let latest = MIGRATOR
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or_default();
    if applied == 0 || applied >= latest {
        return Ok(());
    }
    let mut bootstrap =
        sqlx::PgConnection::connect(&postgres.settings().url(BOOTSTRAP_DATABASE)).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE IF EXISTS {PRE_UPGRADE_DATABASE}"
    )))
    .execute(&mut bootstrap)
    .await?;
    // Measured after the drop, which frees the previous copy's space.
    let (size,): (i64,) = sqlx::query_as("SELECT pg_database_size($1::name)")
        .bind(APP_DATABASE)
        .fetch_one(&mut bootstrap)
        .await?;
    let total_bytes = size as u64;
    let data_dir = &postgres.settings().data_dir;
    let available = DestinationVolume::probe(data_dir).available_bytes;
    if available.is_some_and(|available| available < total_bytes) {
        return Err(copy_needs_space(total_bytes, available));
    }
    let base = data_dir.join("base");
    if let Ok(entries) = std::fs::read_dir(&base) {
        let existing = entries.flatten().map(|entry| entry.file_name()).collect();
        *UPGRADE_COPY.lock().unwrap_or_else(PoisonError::into_inner) = Some(RunningCopy {
            base,
            existing,
            total_bytes,
        });
    }
    let copied = sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {PRE_UPGRADE_DATABASE} TEMPLATE {APP_DATABASE} STRATEGY FILE_COPY"
    )))
    .execute(&mut bootstrap)
    .await;
    *UPGRADE_COPY.lock().unwrap_or_else(PoisonError::into_inner) = None;
    copied.map_err(|error| {
        if error
            .as_database_error()
            .and_then(|error| error.code())
            .as_deref()
            == Some(DISK_FULL)
        {
            copy_needs_space(
                total_bytes,
                DestinationVolume::probe(data_dir).available_bytes,
            )
        } else {
            error.into()
        }
    })?;
    bootstrap.close().await?;
    tracing::info!(
        from = applied,
        to = latest,
        bytes = total_bytes,
        "catalog database copied to {PRE_UPGRADE_DATABASE} before its upgrade"
    );
    Ok(())
}

/// The copy made before an upgrade does not fit on the catalog's disk.
fn copy_needs_space(needed_bytes: u64, available_bytes: Option<u64>) -> CatalogError {
    let free = available_bytes.map_or_else(
        || "unknown".to_string(),
        |bytes| format!("{} MB", bytes >> 20),
    );
    std::io::Error::new(
        std::io::ErrorKind::StorageFull,
        format!(
            "not enough free disk space next to the catalog to save a copy before its upgrade: {} MB needed, {free} free",
            needed_bytes.div_ceil(1 << 20)
        ),
    )
    .into()
}

/// The path to hand PostgreSQL. On Windows it reads its arguments and the
/// paths it is given in the ANSI code page, so a name outside that code page
/// reaches it as `?`: such a path goes by its 8.3 short name, and with none
/// (8.3 names off on that volume) the open fails saying so.
#[cfg(windows)]
fn postgres_path(path: &Path) -> Result<PathBuf> {
    if ansi::represents(path) {
        return Ok(path.to_path_buf());
    }
    let short = ansi::short_path(path)?;
    if ansi::represents(&short) {
        return Ok(short);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!(
            "{} has characters outside the Windows code page and no short name: \
             PostgreSQL cannot use it",
            path.display()
        ),
    )
    .into())
}

#[cfg(not(windows))]
fn postgres_path(path: &Path) -> Result<PathBuf> {
    Ok(path.to_path_buf())
}

/// The ANSI code page PostgreSQL uses on Windows for paths and arguments.
#[cfg(windows)]
mod ansi {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Globalization::{
        CP_ACP, CP_UTF8, GetACP, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
    };
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// Every character of `path` has a form in the ANSI code page.
    pub(super) fn represents(path: &Path) -> bool {
        // SAFETY: no arguments; reads the process code page.
        if unsafe { GetACP() } == CP_UTF8 {
            return true;
        }
        let wide = wide(path);
        let mut lossy = 0;
        // SAFETY: `wide` is NUL-terminated and outlives the call; a null output
        // buffer of size 0 only measures, and `lossy` is a live out-parameter.
        let length = unsafe {
            WideCharToMultiByte(
                CP_ACP,
                WC_NO_BEST_FIT_CHARS,
                wide.as_ptr(),
                -1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                &mut lossy,
            )
        };
        length > 0 && lossy == 0
    }

    /// The 8.3 short form of an existing `path`, or the path itself where the
    /// volume keeps no short names.
    pub(super) fn short_path(path: &Path) -> std::io::Result<PathBuf> {
        let wide = wide(path);
        // SAFETY: `wide` is NUL-terminated; a null buffer of size 0 asks only
        // for the size the short form needs, terminator included.
        let size = unsafe { GetShortPathNameW(wide.as_ptr(), std::ptr::null_mut(), 0) };
        if size == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut short = vec![0u16; size as usize];
        // SAFETY: `short` holds `size` units, as the call is told.
        let written = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), size) };
        if written == 0 || written >= size {
            return Err(std::io::Error::last_os_error());
        }
        short.truncate(written as usize);
        Ok(PathBuf::from(OsString::from_wide(&short)))
    }

    /// `bytes` read in the ANSI code page.
    pub(super) fn decode(bytes: &[u8]) -> String {
        let Ok(length) = i32::try_from(bytes.len()) else {
            return String::from_utf8_lossy(bytes).into_owned();
        };
        if length == 0 {
            return String::new();
        }
        // SAFETY: `bytes` holds `length` bytes; a null output of size 0 only
        // measures.
        let size = unsafe {
            MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), length, std::ptr::null_mut(), 0)
        };
        let mut text = vec![0u16; size.max(0) as usize];
        // SAFETY: `text` holds `size` units, as the call is told.
        let written = unsafe {
            MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), length, text.as_mut_ptr(), size)
        };
        text.truncate(written.max(0) as usize);
        String::from_utf16_lossy(&text)
    }
}

/// Read the pinned superuser password for a persistent cluster root, creating
/// it on first boot (uuid v7 — local single-user store, not a secret vault).
fn persistent_password(root: &Path) -> Result<String> {
    let path = root.join(PASSWORD_FILE);
    match std::fs::read_to_string(&path) {
        Ok(existing) => {
            let trimmed = existing.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    if root.join("data/PG_VERSION").try_exists()? {
        return Err(std::io::Error::other("existing catalog password is missing or empty").into());
    }
    std::fs::create_dir_all(root)?;
    let password = uuid::Uuid::now_v7().simple().to_string();
    redlnx_common::canonical_io::atomic_write_canonical(&path, password.as_bytes())?;
    Ok(password)
}
