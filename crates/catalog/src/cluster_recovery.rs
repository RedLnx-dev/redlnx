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

//! Offline preparation of application-owned PG16 clusters. Only the unused
//! replication-origin checkpoint is quarantined; database pages and WAL stay untouched.
//! The caller must hold cluster ownership and stop PostgreSQL before preparation.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::Path;

use postgresql_embedded::PostgreSQL;

use crate::error::{CatalogError, Result};

// PostgreSQL 16, src/backend/replication/logical/origin.c; stored in native byte order.
const REPLICATION_STATE_MAGIC: u32 = 0x1257_DADE;

/// Its lock is held by the owner of the cluster.
pub(super) const LOCK_FILE: &str = "catalog.lock";

pub(super) fn claim(root: &Path) -> Result<File> {
    std::fs::create_dir_all(root)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(LOCK_FILE))?;
    file.try_lock()
        .map_err(|error| CatalogError::Busy(error.to_string()))?;
    Ok(file)
}

pub(super) fn prepare(postgres: &PostgreSQL) -> Result<()> {
    let settings = postgres.settings();
    quarantine_checkpoint(&settings.data_dir)?;
    let marker = settings.data_dir.join("redlnx-fsync-enabled");
    if marker.try_exists()? {
        return Ok(());
    }
    // Enabling fsync cannot retroactively flush writes from an earlier -F session.
    let initdb = settings.binary_dir().join(if cfg!(windows) {
        "initdb.exe"
    } else {
        "initdb"
    });
    let status = super::pg_ctl_command(&initdb)
        .arg("--sync-only")
        .arg("-D")
        .arg(&settings.data_dir)
        .status()?;
    if !status.success() {
        return Err(
            std::io::Error::other(format!("catalog durability sync failed: {status}")).into(),
        );
    }
    redlnx_common::canonical_io::atomic_write_canonical(&marker, b"1\n")?;
    Ok(())
}

fn quarantine_checkpoint(data_dir: &Path) -> Result<()> {
    let path = data_dir.join("pg_logical/replorigin_checkpoint");
    let mut file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let mut header = [0; 8];
    let malformed = match file.read_exact(&mut header) {
        Ok(()) => u32::from_ne_bytes(header[..4].try_into().unwrap()) != REPLICATION_STATE_MAGIC,
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => true,
        Err(error) => return Err(error.into()),
    };
    drop(file);
    if !malformed {
        return Ok(());
    }
    let quarantine = path.with_file_name(format!(
        "replorigin_checkpoint.corrupt-{}",
        uuid::Uuid::now_v7()
    ));
    std::fs::rename(&path, &quarantine)?;
    tracing::warn!(path = %quarantine.display(), "quarantined malformed unused replication-origin checkpoint");
    Ok(())
}
