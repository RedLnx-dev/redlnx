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

//! The PostgreSQL server the tests share. A cluster of its own costs a test
//! seconds of `initdb`, migrations, start and stop; here a test takes a
//! migrated database another one left, and empties it. The server lives in
//! `target/test-postgres`: the first test to come starts it, the last one to
//! leave stops it, and the next run finds the databases made. It runs without
//! fsync, so a cluster that was not stopped cleanly is made again and never
//! repaired.
//!
//! PostgreSQL on Windows starts a process per connection, one at a time: a test
//! gets by with the connections of its own pool.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use postgresql_embedded::{BOOTSTRAP_DATABASE, PostgreSQL, Settings};
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};

use super::{
    MIGRATOR, bundled_postgresql_dir, initialize_cluster, persistent_settings, pid_file_text,
    postgres_path, reclaim_orphaned_cluster, reserve_loopback_port, start_postgres,
};
use crate::error::Result;

const TEMPLATE_DATABASE: &str = "redlnx_template";
/// The [`Template`], written once its database is whole.
const TEMPLATE_FILE: &str = "template.json";
/// A file for each database free to take, named after it.
const SPARE_DIR: &str = "spare";
/// Every test process keeps its pool on this one server.
const MAX_CONNECTIONS: &str = "400";

const TABLES_WITH_ROWS: &str = "SELECT relname::text FROM pg_class \
     WHERE relkind = 'r' AND relnamespace = 'public'::regnamespace AND pg_relation_size(oid) > 0";
/// Every object the migrations made, by oid: a test that alters the schema
/// leaves another list. 16384 is the first oid that is not PostgreSQL's own.
const SCHEMA: &str = "SELECT md5(concat_ws('|', \
     (SELECT string_agg(concat_ws(' ', oid, relname, relkind), ',' ORDER BY oid) \
        FROM pg_class WHERE oid >= 16384), \
     (SELECT string_agg(concat_ws(' ', attrelid, attname, atttypid, attnotnull, atthasdef, attisdropped), \
        ',' ORDER BY attrelid, attnum) FROM pg_attribute WHERE attrelid >= 16384), \
     (SELECT string_agg(concat_ws(' ', oid, md5(prosrc)), ',' ORDER BY oid) \
        FROM pg_proc WHERE oid >= 16384), \
     (SELECT string_agg(concat_ws(' ', oid, tgenabled), ',' ORDER BY oid) FROM pg_trigger), \
     (SELECT string_agg(concat_ws(' ', indexrelid, indisvalid), ',' ORDER BY indexrelid) \
        FROM pg_index WHERE indexrelid >= 16384), \
     (SELECT string_agg(oid::text, ',' ORDER BY oid) FROM pg_constraint WHERE oid >= 16384)))";

/// What a database is like before a test.
#[derive(Serialize, Deserialize)]
struct Template {
    /// The PostgreSQL package, the migrations and this code.
    made_from: String,
    /// The tables the migrations put rows in.
    seeded: Vec<String>,
    fingerprint: String,
}

/// A place on the shared server and the database taken there, left to another
/// test when this value drops.
pub(super) struct TestDatabase {
    name: String,
    root: PathBuf,
    settings: Settings,
    /// Locked shared by every test on the server: whoever gets it exclusively is
    /// alone with it.
    users: File,
}

impl TestDatabase {
    /// An empty migrated database, with the pool connected to it.
    pub(super) async fn take() -> Result<(Self, PgPool)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or_else(|| std::io::Error::other("the crate is outside its workspace"))?
            .join("target/test-postgres");
        std::fs::create_dir_all(root.join(SPARE_DIR))?;
        let installation_dir = postgres_path(&bundled_postgresql_dir()?)?;
        let mut settings = persistent_settings(&postgres_path(&root)?, installation_dir)?;
        for (key, value) in [
            ("fsync", "off"),
            ("full_page_writes", "off"),
            ("autovacuum", "off"),
            ("max_connections", MAX_CONNECTIONS),
        ] {
            settings.configuration.insert(key.into(), value.into());
        }

        let turn = take_turn(&root)?;
        let users = lock_file(&root, "users.lock")?;
        if alone(&users)? {
            settings.port = reserve_loopback_port()?;
            start_shared_server(&root, &settings).await?;
            users.unlock()?;
        }
        users.lock_shared()?;
        settings.port = running_port(&settings.data_dir)?;
        drop(turn);

        let template: Template = serde_json::from_slice(&std::fs::read(root.join(TEMPLATE_FILE))?)?;
        let mut database = Self {
            name: String::new(),
            root,
            settings,
            users,
        };
        while let Some(name) = database.take_spare()? {
            database.name = name;
            let pool = PgPool::connect(&database.url()).await?;
            if empty(&pool, &template).await? {
                return Ok((database, pool));
            }
            // A test changed more than rows: the next start drops it.
            pool.close().await;
        }
        database.name = format!("test_{}", uuid::Uuid::now_v7().simple());
        let mut server = connect(&database.settings).await?;
        execute(
            &mut server,
            format!(
                "CREATE DATABASE {} TEMPLATE {TEMPLATE_DATABASE} STRATEGY FILE_COPY",
                database.name
            ),
        )
        .await?;
        server.close().await?;
        let pool = PgPool::connect(&database.url()).await?;
        Ok((database, pool))
    }

    pub(super) fn url(&self) -> String {
        self.settings.url(&self.name)
    }

    fn take_spare(&self) -> Result<Option<String>> {
        let _turn = take_turn(&self.root)?;
        let Some(spare) = std::fs::read_dir(self.root.join(SPARE_DIR))?.next() else {
            return Ok(None);
        };
        let spare = spare?;
        std::fs::remove_file(spare.path())?;
        Ok(Some(spare.file_name().to_string_lossy().into_owned()))
    }

    fn leave(&self) -> Result<()> {
        let _turn = take_turn(&self.root)?;
        if !self.name.is_empty() {
            std::fs::write(self.root.join(SPARE_DIR).join(&self.name), b"")?;
        }
        self.users.unlock()?;
        if alone(&self.users)? {
            reclaim_orphaned_cluster(&PostgreSQL::new(self.settings.clone()))?;
        }
        Ok(())
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        if let Err(error) = self.leave() {
            tracing::warn!(%error, database = self.name, "test database not given back");
        }
    }
}

/// Takes the rows of the last test out, and whoever it left connected. `false`
/// when the database is still not as the template.
async fn empty(pool: &PgPool, template: &Template) -> Result<bool> {
    let mut database = pool.acquire().await?;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = current_database() AND pid <> pg_backend_pid()",
    )
    .execute(&mut *database)
    .await?;
    let mut filled: Vec<String> = sqlx::query_scalar(TABLES_WITH_ROWS)
        .fetch_all(&mut *database)
        .await?;
    filled.retain(|table| !template.seeded.contains(table));
    if !filled.is_empty() {
        // Not `TRUNCATE`: the files it replaces are unlinked by the next
        // checkpoint, which every new database waits for.
        let deletes: String = filled
            .iter()
            .map(|table| format!("DELETE FROM \"{table}\"; "))
            .collect();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "BEGIN; SET LOCAL session_replication_role = replica; {deletes}COMMIT"
        )))
        .execute(&mut *database)
        .await?;
        let tables = filled.join("\", \"");
        execute(&mut database, format!("VACUUM \"{tables}\"")).await?;
    }
    Ok(fingerprint_of(&mut database, &template.seeded).await? == template.fingerprint)
}

/// The schema of a database and the rows of its `seeded` tables.
async fn fingerprint_of(database: &mut PgConnection, seeded: &[String]) -> Result<String> {
    let mut parts: Vec<String> = vec![sqlx::query_scalar(SCHEMA).fetch_one(&mut *database).await?];
    for table in seeded {
        let rows = format!(
            "SELECT md5(coalesce(string_agg(t::text, ',' ORDER BY t::text), '')) FROM \"{table}\" t"
        );
        parts.push(
            sqlx::query_scalar(AssertSqlSafe(rows))
                .fetch_one(&mut *database)
                .await?,
        );
    }
    Ok(parts.join(" "))
}

/// Starts the server with the template in it, for a caller alone with it.
async fn start_shared_server(root: &Path, settings: &Settings) -> Result<()> {
    let mut postgres = PostgreSQL::new(settings.clone());
    // Left running by a test process that was killed.
    reclaim_orphaned_cluster(&postgres)?;
    let template_file = root.join(TEMPLATE_FILE);
    let made_from = made_from(settings)?;
    let whole = !settings.data_dir.join("postmaster.pid").try_exists()?
        && std::fs::read(&template_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Template>(&bytes).ok())
            .is_some_and(|template| template.made_from == made_from);
    let spare_dir = root.join(SPARE_DIR);
    if !whole {
        std::fs::remove_dir_all(&spare_dir)?;
        std::fs::create_dir(&spare_dir)?;
        if settings.data_dir.try_exists()? {
            std::fs::remove_dir_all(&settings.data_dir)?;
        }
        initialize_cluster(settings).await?;
    }
    start_postgres(&mut postgres).await?;
    let mut server = connect(settings).await?;
    if whole {
        let made: Vec<String> =
            sqlx::query_scalar("SELECT datname::text FROM pg_database WHERE datname LIKE 'test%'")
                .fetch_all(&mut server)
                .await?;
        for name in made {
            if !spare_dir.join(&name).try_exists()? {
                execute(&mut server, format!("DROP DATABASE {name}")).await?;
            }
        }
    } else {
        execute(&mut server, format!("CREATE DATABASE {TEMPLATE_DATABASE}")).await?;
        let pool = PgPool::connect(&settings.url(TEMPLATE_DATABASE)).await?;
        MIGRATOR.run(&pool).await?;
        let mut database = pool.acquire().await?;
        let seeded: Vec<String> = sqlx::query_scalar(TABLES_WITH_ROWS)
            .fetch_all(&mut *database)
            .await?;
        let fingerprint = fingerprint_of(&mut database, &seeded).await?;
        drop(database);
        pool.close().await;
        let template = Template {
            made_from,
            seeded,
            fingerprint,
        };
        std::fs::write(&template_file, serde_json::to_vec(&template)?)?;
    }
    server.close().await?;
    // Its `Drop` stops the server, which outlives this test.
    std::mem::forget(postgres);
    Ok(())
}

fn made_from(settings: &Settings) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(include_bytes!("test_cluster.rs"));
    hasher.update(&std::fs::read(
        settings.installation_dir.join("package.txt"),
    )?);
    for migration in MIGRATOR.iter() {
        hasher.update(&migration.version.to_le_bytes());
        hasher.update(&migration.checksum);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// The port in the fourth line of `postmaster.pid`.
fn running_port(data_dir: &Path) -> Result<u16> {
    let pid_file = pid_file_text(&std::fs::read(data_dir.join("postmaster.pid"))?);
    pid_file
        .lines()
        .nth(3)
        .and_then(|line| line.trim().parse().ok())
        .ok_or_else(|| std::io::Error::other("the test server names no port").into())
}

/// Starting and stopping the server, and taking a spare database, happen one
/// process at a time.
fn take_turn(root: &Path) -> Result<File> {
    let turn = lock_file(root, "turn.lock")?;
    turn.lock()?;
    Ok(turn)
}

fn lock_file(root: &Path, name: &str) -> Result<File> {
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(name))?)
}

fn alone(users: &File) -> Result<bool> {
    match users.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

async fn connect(settings: &Settings) -> Result<PgConnection> {
    Ok(PgConnection::connect(&settings.url(BOOTSTRAP_DATABASE)).await?)
}

async fn execute(server: &mut PgConnection, statement: String) -> Result<()> {
    sqlx::query(AssertSqlSafe(statement))
        .execute(server)
        .await?;
    Ok(())
}
