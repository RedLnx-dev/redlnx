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

//! XMP owns keywords; the catalog is repaired from that file after publication.

use crate::command_support::security_block::{self, Feature};
use redlnx_catalog::{PgPool, Store};
use redlnx_common::canonical_io::{CanonicalWriteGuard, lock_canonical_path, was_published};
use redlnx_xmp::{XmpKeywords, XmpWriter};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordSnapshot {
    pub paths: Vec<Vec<String>>,
    pub revision: String,
    pub sidecar_path: String,
    pub index_error: Option<String>,
    #[serde(skip)]
    content: Option<String>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordUpdate {
    pub status: String,
    pub snapshot: KeywordSnapshot,
    pub error: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeywordRequest {
    pub asset_id: String,
    pub revision: String,
    pub sidecar_path: String,
    pub paths: Vec<Vec<String>>,
}

fn snapshot(path: &Path) -> Result<KeywordSnapshot, String> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => Some(content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    Ok(KeywordSnapshot {
        paths: content
            .as_deref()
            .map(redlnx_xmp::parse_xmp_keywords_content_checked)
            .transpose()?
            .unwrap_or_default()
            .paths,
        revision: content
            .as_ref()
            .map(|content| blake3::hash(content.as_bytes()).to_hex().to_string())
            .unwrap_or_else(|| "absent".into()),
        sidecar_path: path.to_string_lossy().into_owned(),
        index_error: None,
        content,
    })
}

/// The keywords as they stand, under the lock of the sidecar an edit goes in,
/// which `sidecar_path` names: it can be another than the one read, shared with a
/// namesake until the first edit.
async fn locked_snapshot(
    store: &Store,
    asset_id: Uuid,
) -> Result<(PathBuf, CanonicalWriteGuard, KeywordSnapshot), String> {
    let photo = store
        .asset_details(asset_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("asset not found")?
        .path;
    tokio::task::spawn_blocking(move || {
        let photo = PathBuf::from(photo);
        let guard = lock_canonical_path(&redlnx_xmp::writable_sidecar_path(&photo))
            .map_err(|e| e.to_string())?;
        let read = redlnx_xmp::existing_sidecar_path(&photo);
        let mut current = snapshot(read.as_deref().unwrap_or(guard.path()))?;
        current.sidecar_path = guard.path().to_string_lossy().into_owned();
        Ok((photo, guard, current))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Opening/reloading repairs an index left behind by a prior partial write.
pub async fn load_keywords(pool: PgPool, asset_id: Uuid) -> Result<KeywordSnapshot, String> {
    let store = Store::new(pool);
    let (_, _guard, mut current) = locked_snapshot(&store, asset_id).await?;
    if current.content.is_none() {
        // Imported metadata can predate the first sidecar. Absence is not an
        // explicit keyword clear; keep those paths until an edit publishes XMP.
        current.paths = store
            .keyword_paths(asset_id)
            .await
            .map_err(|e| e.to_string())?;
        return Ok(current);
    }
    let indexed = store
        .keyword_paths(asset_id)
        .await
        .map_err(|e| e.to_string())?;
    if (XmpKeywords { paths: indexed }).normalized()
        != (XmpKeywords {
            paths: current.paths.clone(),
        })
        .normalized()
    {
        current.index_error = store
            .reindex_keyword_paths(asset_id, &current.paths)
            .await
            .err()
            .map(|e| e.to_string());
    }
    Ok(current)
}

/// Writes `keywords` into the locked sidecar if it still is the `revision` the
/// edit started from; a changed one is a validation error and is left alone.
fn write_if_unchanged(
    guard: &CanonicalWriteGuard,
    keywords: &XmpKeywords,
    revision: &str,
) -> redlnx_common::Result<()> {
    // Recheck the UI revision immediately before invoking the locked writer.
    match snapshot(guard.path()) {
        Ok(now) if now.revision == revision => {
            XmpWriter::new().write_keywords_locked(guard, keywords, now.content.as_deref())
        }
        Ok(_) => Err(redlnx_common::PhotoStyleError::Validation(
            "stale keyword sidecar".into(),
        )),
        Err(error) => Err(redlnx_common::PhotoStyleError::XmpParse(error)),
    }
}

pub async fn update_keywords(
    pool: PgPool,
    request: KeywordRequest,
) -> Result<KeywordUpdate, String> {
    let asset_id = request
        .asset_id
        .parse::<Uuid>()
        .map_err(|e| e.to_string())?;
    let store = Store::new(pool);
    let (photo, guard, current) = locked_snapshot(&store, asset_id).await?;
    if current.revision != request.revision
        || Path::new(&current.sidecar_path) != Path::new(&request.sidecar_path)
    {
        return Ok(KeywordUpdate {
            status: "stale".into(),
            snapshot: current,
            error: None,
        });
    }
    let keywords = XmpKeywords {
        paths: request.paths,
    }
    .normalized();
    let (guard, write) = tokio::task::spawn_blocking(move || {
        let write = redlnx_xmp::claim_locked(&photo, &guard)
            .map_err(redlnx_common::PhotoStyleError::from)
            .and_then(|()| write_if_unchanged(&guard, &keywords, &current.revision));
        (guard, write)
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut status = "written";
    let mut error = None;
    if let Err(failure) = write {
        match &failure {
            redlnx_common::PhotoStyleError::Validation(_) => {
                return Ok(KeywordUpdate {
                    status: "stale".into(),
                    snapshot: snapshot(guard.path())?,
                    error: None,
                });
            }
            redlnx_common::PhotoStyleError::Io(io) if was_published(io) => {
                status = "durability-uncertain";
                error = Some(failure.to_string());
            }
            _ => {
                security_block::record_write(
                    Feature::Metadata,
                    guard.path(),
                    guard.path(),
                    &failure,
                );
                return Err(failure.to_string());
            }
        }
    } else {
        security_block::resolve(Feature::Metadata, guard.path());
    }
    // The same canonical lock spans publication and index commit, preventing
    // a slower local writer from indexing an older snapshot after a newer one.
    let mut current = match snapshot(guard.path()) {
        Ok(current) => current,
        Err(failure) => {
            return Ok(KeywordUpdate {
                status: "index-pending".into(),
                snapshot: KeywordSnapshot {
                    paths: Vec::new(),
                    revision: "unreadable".into(),
                    sidecar_path: guard.path().to_string_lossy().into_owned(),
                    index_error: Some(format!(
                        "sidecar published; canonical read failed: {failure}"
                    )),
                    content: None,
                },
                error,
            });
        }
    };
    if let Err(index) = store.reindex_keyword_paths(asset_id, &current.paths).await {
        current.index_error = Some(index.to_string());
        if status == "written" {
            status = "index-pending";
        }
    }
    Ok(KeywordUpdate {
        status: status.into(),
        snapshot: current,
        error,
    })
}
