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

//! Import assignments fill missing XMP axes; ratings_flags indexes that file.

use crate::command_support::security_block::{self, Feature};
use redlnx_catalog::{PgPool, Store, import::flags};
use redlnx_common::canonical_io::{CanonicalWriteGuard, lock_canonical_path};
use redlnx_xmp::{XmpWriter, xmp_parser::parse_import_grading};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportGrading {
    pub rating: Option<i8>,
    pub color_label: Option<u8>,
}

impl ImportGrading {
    pub fn validate(&self) -> Result<(), String> {
        if self.rating.is_some_and(|v| !(0..=5).contains(&v))
            || self.color_label.is_some_and(|v| v > 5)
        {
            return Err("invalid import rating or color label".into());
        }
        Ok(())
    }
}

/// The same operation serves initial import, retries and existing-asset re-link.
/// The lock spans canonical publication and index repair; errors keep the item
/// resumable, including a published sidecar whose index update failed.
pub async fn prepare_import_grading(
    source: Option<PathBuf>,
    target: PathBuf,
    assignment: ImportGrading,
) -> Result<ImportSidecar, String> {
    assignment.validate()?;
    tokio::task::spawn_blocking(move || {
        let path = redlnx_xmp::claim_sidecar(&target).map_err(|e| e.to_string())?;
        let guard = lock_canonical_path(&path).map_err(|e| e.to_string())?;
        let source_sidecar = source
            .as_deref()
            .filter(|source| *source != target && !guard.path().exists())
            .and_then(redlnx_xmp::existing_sidecar_path);
        let source_content = source_sidecar
            .as_deref()
            .map(std::fs::read_to_string)
            .transpose()
            .map_err(|e| e.to_string())?;
        let label = assignment
            .color_label
            .map(|code| ["", "Red", "Yellow", "Green", "Blue", "Purple"][usize::from(code)]);
        let written = XmpWriter::new().write_import_grading_locked(
            &guard,
            source_content.as_deref(),
            assignment.rating,
            label,
        );
        match &written {
            Ok(_) => security_block::resolve(Feature::Metadata, guard.path()),
            Err(error) => {
                security_block::record_write(Feature::Metadata, guard.path(), guard.path(), error)
            }
        }
        written.map_err(|e| e.to_string())?;
        Ok::<_, String>(ImportSidecar { guard })
    })
    .await
    .map_err(|e| e.to_string())?
}

pub struct ImportSidecar {
    guard: CanonicalWriteGuard,
}

impl ImportSidecar {
    pub async fn index(self, pool: &PgPool, asset_id: Uuid) -> Result<(), String> {
        // Registration may be slow; index the current authoritative bytes, not
        // a snapshot taken before the EXIF probe or an external editor's change.
        let (guard, grading) = tokio::task::spawn_blocking(move || {
            let grading = match std::fs::read_to_string(self.guard.path()) {
                Ok(content) => Some(parse_import_grading(&content)?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.to_string()),
            };
            Ok::<_, String>((self.guard, grading))
        })
        .await
        .map_err(|e| e.to_string())??;
        if let Some(grading) = grading {
            let mask = if grading.rating_present {
                flags::RATING_MASK
            } else {
                0
            } | if grading.label_present {
                flags::COLOR_LABEL_MASK
            } else {
                0
            } | if grading.pick_present {
                flags::PICK_BIT | flags::REJECT_BIT
            } else {
                0
            };
            if mask != 0 {
                let metadata = grading.metadata;
                Store::new(pool.clone())
                    .patch_ratings_flags(
                        asset_id,
                        mask,
                        flags::encode(
                            metadata.rating,
                            metadata.pick_status,
                            metadata.label.as_deref(),
                        ),
                    )
                    .await
                    .map_err(|e| format!("canonical sidecar kept; grading index pending: {e}"))?;
            }
        }
        drop(guard);
        Ok(())
    }
}

pub async fn apply_duplicate_grading(
    pool: &PgPool,
    asset_id: Uuid,
    assignment: &ImportGrading,
) -> Result<(), String> {
    if assignment.rating.is_none() && assignment.color_label.is_none() {
        return Ok(());
    }
    let photo = Store::new(pool.clone())
        .asset_details(asset_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("duplicate asset not found")?
        .path;
    prepare_import_grading(None, Path::new(&photo).to_path_buf(), assignment.clone())
        .await?
        .index(pool, asset_id)
        .await
}
