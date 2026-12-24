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

//! Read model for the develop of a photo: the store's develop against its XMP.
//!
//! A photo saved in RedLnx opens on its RedLnx version, read from the store.
//! One never saved here opens on the newer of the lrcat develop and the XMP.
//! An XMP changed elsewhere after a RedLnx save becomes
//! an "external" history step and leaves the photo on its RedLnx version
//! (see [`ImportedDevelop::external_edit`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use redlnx_common::types::DevelopSettings;
use redlnx_common::{CameraCalibration, ColoristSettings, ColourMode, HslPerceptual};
use redlnx_xmp::XmpLoadState;
use uuid::Uuid;

use crate::error::{CatalogError, Result};
use crate::mood_facts::MoodDevelop;
use crate::store::Store;
use crate::train_sources::NATIVE_DEVELOP_SOURCE;

/// The develop the store holds, with the lrcat catalog's last touch of the photo.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedDevelop {
    pub adjustments: DevelopSettings,
    pub lrcat_touched_unix: Option<i64>,
    /// Saved in RedLnx: this version wins over any sidecar.
    pub redlnx_saved: bool,
    /// The XMP as RedLnx last wrote it.
    pub xmp_stamp: Option<XmpStamp>,
    /// The render version the RedLnx save recorded; `None` for a develop not
    /// saved in RedLnx. A save from before saves recorded it reads as
    /// [`redlnx_common::render_version::UNSTAMPED_RENDER_VERSION`].
    pub render_version: Option<u32>,
}

/// Size and modification time of an XMP file: what tells a write made
/// elsewhere from RedLnx's own, without reading the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct XmpStamp {
    pub bytes: u64,
    pub modified_ms: i64,
}

impl XmpStamp {
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let modified = meta.modified().ok()?;
        Some(Self {
            bytes: meta.len(),
            modified_ms: DateTime::<Utc>::from(modified).timestamp_millis(),
        })
    }
}

impl ImportedDevelop {
    /// The sidecar state, with a sidecar this develop outranks read as absent.
    /// A sidecar of a saved develop that changed since the save and does not
    /// parse is still invalid: opening on the saved develop would let the next
    /// save write over it unnoticed.
    pub fn load_sidecar(imported: Option<&Self>, xmp_path: &Path) -> XmpLoadState {
        match imported {
            Some(develop) if develop.redlnx_saved => {
                let changed =
                    XmpStamp::of(xmp_path).is_some_and(|found| develop.xmp_stamp != Some(found));
                match changed.then(|| redlnx_xmp::load_xmp(xmp_path)) {
                    Some(invalid @ XmpLoadState::Invalid(_)) => invalid,
                    _ => XmpLoadState::Absent,
                }
            }
            Some(develop) => {
                redlnx_xmp::load_xmp_over_catalog(xmp_path, develop.lrcat_touched_unix)
            }
            None => redlnx_xmp::load_xmp(xmp_path),
        }
    }

    /// The render version the develop a photo opens on was saved under: the
    /// sidecar's when it is that develop (`sidecar` as [`Self::load_sidecar`]
    /// read it), else the store's.
    pub fn saved_render_version(
        imported: Option<&Self>,
        sidecar: &XmpLoadState,
        xmp_path: &Path,
    ) -> Option<u32> {
        match sidecar {
            XmpLoadState::Parsed(_) => redlnx_xmp::saved_render_version(xmp_path),
            XmpLoadState::Absent => imported.and_then(|develop| develop.render_version),
            XmpLoadState::Invalid(_) => None,
        }
    }

    /// What happened to the XMP since RedLnx saved the photo: nothing (no
    /// read), a rewrite holding the RedLnx develop (a rating or keyword write,
    /// whose stamp is worth keeping so the next open does not read it again),
    /// or a develop changed elsewhere, with the time of that change.
    pub fn external_edit(imported: Option<&Self>, xmp_path: &Path) -> SidecarChange {
        let Some(develop) = imported.filter(|develop| develop.redlnx_saved) else {
            return SidecarChange::Unchanged;
        };
        let Some(found) = XmpStamp::of(xmp_path) else {
            return SidecarChange::Unchanged;
        };
        if develop.xmp_stamp == Some(found) {
            return SidecarChange::Unchanged;
        }
        let XmpLoadState::Parsed(mut adjustments) = redlnx_xmp::load_xmp(xmp_path) else {
            return SidecarChange::Unchanged;
        };
        settle_foreign_colour(&mut adjustments, &develop.adjustments);
        if same_develop(&adjustments, &develop.adjustments) {
            return SidecarChange::Restamp(found);
        }
        match DateTime::from_timestamp_millis(found.modified_ms) {
            Some(changed_at) => SidecarChange::External(adjustments, changed_at),
            None => SidecarChange::Unchanged,
        }
    }
}

/// See [`ImportedDevelop::external_edit`].
#[derive(Debug, Clone, PartialEq)]
pub enum SidecarChange {
    Unchanged,
    Restamp(XmpStamp),
    External(Box<DevelopSettings>, DateTime<Utc>),
}

/// A sidecar read against the develop RedLnx last stored for the photo. The
/// other application writes only `crs:` and keeps the `redlnx:` attributes as
/// RedLnx wrote them. So a sidecar that comes back with the photo's Perceptual
/// or Colorist mode, those sets and the Mood as stored, but with the colour
/// that mode folds away moved (Classic HSL; the Calibration primaries in
/// Colorist, as Perceptual shows the Calibration and Colorist keeps its
/// ShadowTint), was edited there, on the Classic picture: the newest intent.
/// It becomes a Classic develop with that colour, the Perceptual and Colorist
/// sets cleared, so the two do not stack.
pub(crate) fn settle_foreign_colour(sidecar: &mut DevelopSettings, stored: &DevelopSettings) {
    // `crs:` keeps the primaries on two decimals.
    const PRIMARY_STEP: f32 = 0.006;
    let primaries = |calibration: &CameraCalibration| {
        [
            calibration.red_hue,
            calibration.red_saturation,
            calibration.green_hue,
            calibration.green_saturation,
            calibration.blue_hue,
            calibration.blue_saturation,
        ]
    };
    let modes_as_stored = sidecar.colour_mode == stored.colour_mode
        && sidecar.hsl_perceptual == stored.hsl_perceptual
        && sidecar.colorist == stored.colorist
        && sidecar.mood == stored.mood;
    let primaries_moved = sidecar.colour_mode == ColourMode::Colorist
        && primaries(&sidecar.calibration)
            .iter()
            .zip(primaries(&stored.calibration))
            .any(|(a, b)| (a - b).abs() > PRIMARY_STEP);
    let classic_moved = sidecar.hsl != stored.hsl || primaries_moved;
    if !sidecar.colour_mode.is_classic() && modes_as_stored && classic_moved {
        sidecar.colour_mode = ColourMode::Classic;
        sidecar.hsl_perceptual = HslPerceptual::default();
        sidecar.colorist = ColoristSettings::default();
    }
}

/// The two develops set the same look, both taken as a sidecar keeps them: one
/// read back from its XMP and one held as written differ in spelling (an
/// identity curve as points, an effect's amount while it is off), not in look.
/// The capture facts copied from EXIF and the grading (rating, label, flag) are
/// left aside, and numbers may differ by what an XMP round trip rounds.
pub fn same_develop(a: &DevelopSettings, b: &DevelopSettings) -> bool {
    let look = |adjustments: &DevelopSettings| {
        let mut look = redlnx_xmp::xmp_parser::parse_xmp_content(
            &redlnx_xmp::XmpWriter::new().generate_xmp(adjustments),
        )
        .ok()?;
        look.iso = None;
        look.focal_length = None;
        look.aperture = None;
        look.exposure_time = None;
        look.flash_used = None;
        look.rating = None;
        look.label = None;
        look.pick_status = None;
        serde_json::to_value(look).ok()
    };
    match (look(a), look(b)) {
        (Some(a), Some(b)) => close(&a, &b),
        _ => false,
    }
}

fn close(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-3,
            _ => a == b,
        },
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| close(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| close(value, other)))
        }
        _ => a == b,
    }
}

/// Whether a stored develop envelope was saved in RedLnx.
pub(crate) fn saved_in_redlnx(envelope: &serde_json::Value) -> bool {
    envelope.get("source").and_then(|source| source.as_str()) == Some(NATIVE_DEVELOP_SOURCE)
}

/// "Constrain to image" is on for a develop not saved in RedLnx: an imported
/// develop stored before the parser stopped reading `crs:CropConstrainToWarp`
/// still carries that value, which is off on nearly every photo. Only an off
/// set in RedLnx stays off.
pub(crate) fn constrain_imported_crop(adjustments: &mut DevelopSettings) {
    adjustments.transform.crop.constrain_to_image = true;
    adjustments.transform.constrain_crop = true;
}

fn decode_imported_develop(
    value: serde_json::Value,
    lrcat_touched_unix: Option<i64>,
) -> Result<ImportedDevelop> {
    let adjustments = value
        .get("adjustments")
        .cloned()
        .ok_or_else(|| CatalogError::Invalid("invalid imported develop envelope".to_string()))?;
    let redlnx_saved = saved_in_redlnx(&value);
    let mut adjustments: DevelopSettings = serde_json::from_value(adjustments)?;
    if !redlnx_saved {
        constrain_imported_crop(&mut adjustments);
    }
    Ok(ImportedDevelop {
        adjustments,
        lrcat_touched_unix,
        redlnx_saved,
        xmp_stamp: value
            .get("xmp")
            .and_then(|stamp| serde_json::from_value(stamp.clone()).ok()),
        render_version: redlnx_saved.then(|| {
            value
                .get("render_version")
                .and_then(serde_json::Value::as_u64)
                .and_then(|version| u32::try_from(version).ok())
                .unwrap_or(redlnx_common::render_version::UNSTAMPED_RENDER_VERSION)
        }),
    })
}

impl Store {
    /// Master develop used when no XMP outranks it. Imported lrcat and
    /// native envelopes share the versioned `adjustments` payload.
    pub async fn imported_master_develop_for_path(
        &self,
        path: &str,
    ) -> Result<Option<ImportedDevelop>> {
        let row: Option<(serde_json::Value, Option<i64>)> = sqlx::query_as(
            "SELECT d.adjustments, \
               (SELECT max(cas.observed_touch_seconds) FROM catalog_asset_source cas \
                WHERE cas.variant_id = v.id) \
             FROM file f \
             JOIN variant v ON v.asset_id = f.asset_id AND v.kind = 'master' \
             JOIN develop d ON d.variant_id = v.id \
             WHERE f.path = $1 \
             ORDER BY (f.id = (SELECT primary_file_id FROM asset WHERE id = f.asset_id)) DESC \
             LIMIT 1",
        )
        .bind(crate::path_text::canonical_path_text(path))
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(value, touched)| decode_imported_develop(value, touched))
            .transpose()
    }

    /// Batched equivalent for multi-photo operations; avoids one catalog
    /// round-trip per target while preserving exact path identity.
    pub async fn imported_master_develop_for_paths(
        &self,
        paths: &[String],
    ) -> Result<HashMap<String, ImportedDevelop>> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, serde_json::Value, Option<i64>)> = sqlx::query_as(
            "SELECT DISTINCT ON (f.path) f.path, d.adjustments, \
               (SELECT max(cas.observed_touch_seconds) FROM catalog_asset_source cas \
                WHERE cas.variant_id = v.id) \
             FROM file f \
             JOIN variant v ON v.asset_id = f.asset_id AND v.kind = 'master' \
             JOIN develop d ON d.variant_id = v.id \
             WHERE f.path = ANY($1) \
             ORDER BY f.path, \
               (f.id = (SELECT primary_file_id FROM asset WHERE id = f.asset_id)) DESC",
        )
        .bind(paths)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(path, value, touched)| {
                decode_imported_develop(value, touched).map(|develop| (path, develop))
            })
            .collect()
    }

    /// The XMP of a photo saved in RedLnx, as RedLnx just wrote it (or as it
    /// was when an external change was taken into the history).
    pub async fn record_xmp_stamp(&self, path: &str, stamp: XmpStamp) -> Result<()> {
        sqlx::query(
            "UPDATE develop d SET adjustments = jsonb_set(d.adjustments, '{xmp}', $2) \
             FROM file f JOIN variant v ON v.asset_id = f.asset_id AND v.kind = 'master' \
             WHERE f.path = $1 AND d.variant_id = v.id \
               AND d.adjustments->>'source' = $3",
        )
        .bind(crate::path_text::canonical_path_text(path))
        .bind(serde_json::to_value(stamp)?)
        .bind(NATIVE_DEVELOP_SOURCE)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Another catalog's develop of a photo this catalog already holds, met
    /// while importing a folder that carries it. Developed here too and
    /// different: it becomes an External step dated `changed_at`, once, and
    /// the photo stays as it is here.
    pub async fn take_incoming_develop(
        &self,
        photo: &Path,
        incoming: DevelopSettings,
        changed_at: DateTime<Utc>,
    ) -> Result<IncomingDevelop> {
        let local = self
            .imported_master_develop_for_path(&photo.to_string_lossy())
            .await?;
        let xmp = redlnx_xmp::resolve_sidecar_path(photo);
        let shown = match ImportedDevelop::load_sidecar(local.as_ref(), &xmp) {
            XmpLoadState::Parsed(adjustments) => Some(*adjustments),
            _ => local.map(|develop| develop.adjustments),
        };
        let Some(shown) = shown else {
            return Ok(if xmp.exists() {
                IncomingDevelop::Same
            } else {
                IncomingDevelop::Adopt
            });
        };
        if same_develop(&shown, &incoming) {
            return Ok(IncomingDevelop::Same);
        }
        let carrier = crate::collateral_path::photo_sidecar_path(photo, &self.collateral)?;
        let taken = crate::history_file::read_history_file(&carrier)?
            .iter()
            .any(|step| {
                step.source == crate::history_file::HistorySource::External
                    && step.occurred_at == changed_at
            });
        if !taken {
            self.append_external_history(photo, incoming, changed_at)
                .await?;
        }
        Ok(IncomingDevelop::External)
    }

    /// RedLnx's batch writes (paste, apply, their undo, an XMP export) land in
    /// the XMP, and a photo saved in RedLnx opens from the store: the develop
    /// each write left in `(photo, sidecar)` goes there too, as one history
    /// step, stamped with that sidecar. A photo with copies keeps its develop
    /// in their records.
    pub async fn take_batch_sidecars(
        &self,
        written: &[(String, PathBuf)],
        saved_at: DateTime<Utc>,
    ) -> Result<()> {
        let written = written
            .iter()
            .map(|(path, xmp)| (path.clone(), xmp.clone(), None))
            .collect();
        self.take_batch_develops(written, saved_at).await
    }

    /// [`Store::take_batch_sidecars`] with the develop each write put in its
    /// sidecar when the writer has it; `None` reads it back from the sidecar.
    pub async fn take_batch_develops(
        &self,
        written: Vec<(String, PathBuf, Option<DevelopSettings>)>,
        saved_at: DateTime<Utc>,
    ) -> Result<()> {
        let paths: Vec<String> = written.iter().map(|(path, _, _)| path.clone()).collect();
        let develops = self.imported_master_develop_for_paths(&paths).await?;
        let photos = self.mood_photos_by_paths(&paths).await?;
        let saved: Vec<_> = written
            .into_iter()
            .filter(|(path, _, _)| {
                develops
                    .get(path)
                    .is_some_and(|develop| develop.redlnx_saved)
                    && photos.get(path).is_some_and(|photo| !photo.has_copies)
            })
            .collect();
        if saved.is_empty() {
            return Ok(());
        }
        let read = tokio::task::spawn_blocking(move || {
            saved
                .into_iter()
                .filter_map(|(path, xmp, adjustments)| {
                    let adjustments = match adjustments {
                        Some(adjustments) => adjustments,
                        None => match redlnx_xmp::load_xmp(&xmp) {
                            XmpLoadState::Parsed(adjustments) => *adjustments,
                            _ => return None,
                        },
                    };
                    Some(MoodDevelop {
                        path,
                        adjustments,
                        xmp: XmpStamp::of(&xmp),
                    })
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|error| CatalogError::Invalid(format!("sidecar read task failed: {error}")))?;
        self.save_native_develops(&read, saved_at).await?;
        let histories = read
            .into_iter()
            .map(|develop| (PathBuf::from(develop.path), develop.adjustments))
            .collect();
        self.append_user_histories(histories, saved_at).await
    }

    /// [`Store::take_batch_sidecars`] after an undo. The journal names a photo
    /// by its asset id (paste) or its path (apply); the photo is the file of
    /// the asset whose sidecar the undo restored.
    pub async fn take_restored_sidecars(
        &self,
        restored: &[(String, PathBuf)],
        saved_at: DateTime<Utc>,
    ) -> Result<()> {
        let assets: Vec<Uuid> = restored
            .iter()
            .filter_map(|(photo, _)| Uuid::parse_str(photo).ok())
            .collect();
        let files: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT asset_id, path FROM file WHERE asset_id = ANY($1)")
                .bind(&assets)
                .fetch_all(&self.pool)
                .await?;
        let restored = restored.to_vec();
        let written = tokio::task::spawn_blocking(move || {
            restored
                .into_iter()
                .map(|(photo, xmp)| {
                    let path = Uuid::parse_str(&photo)
                        .ok()
                        .and_then(|asset| {
                            files.iter().find(|(owner, path)| {
                                *owner == asset
                                    && redlnx_xmp::resolve_sidecar_path(Path::new(path)) == xmp
                            })
                        })
                        .map_or(photo, |(_, path)| path.clone());
                    (path, xmp)
                })
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|error| CatalogError::Invalid(format!("sidecar owner task failed: {error}")))?;
        self.take_batch_sidecars(&written, saved_at).await
    }
}

/// What [`Store::take_incoming_develop`] made of another catalog's develop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomingDevelop {
    /// Nothing here develops the photo and it has no XMP: the incoming work
    /// is to become its own.
    Adopt,
    /// The photo already shows that develop, or its XMP cannot be read.
    Same,
    /// Developed on both sides: taken as an External step.
    External,
}
