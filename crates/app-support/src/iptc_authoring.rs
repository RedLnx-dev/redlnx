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

//! The photo's XMP owns its IPTC fields; the catalog index is repaired from
//! that file after publication and whenever the fields are read. The fields of
//! an imported lrcat, which no XMP holds, are shown from the index until the
//! photo's first edit writes them all.

use std::collections::HashMap;
use std::path::Path;

use redlnx_catalog::{PgPool, Store, StoredIptc};
use redlnx_common::canonical_io::{CanonicalWriteGuard, lock_canonical_path, was_published};
use redlnx_xmp::{IptcFields, XmpWriter, read_iptc};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::command_support::security_block::{self, Feature};

/// What the photo's XMP holds, and whether it is a sidecar: without one it is
/// the packet embedded in the file.
fn xmp_fields(photo: &Path) -> Result<(IptcFields, bool), String> {
    let sidecar = redlnx_xmp::resolve_sidecar_path(photo);
    let original = read_packet(&sidecar)?;
    Ok((fields_of(photo, original.as_deref())?, original.is_some()))
}

fn read_packet(sidecar: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(sidecar) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn fields_of(photo: &Path, original: Option<&str>) -> Result<IptcFields, String> {
    match original {
        Some(content) => read_iptc(content),
        None => redlnx_xmp::embedded_packet(photo)
            .map_or_else(|| Ok(IptcFields::new()), |packet| read_iptc(&packet)),
    }
}

/// The photo's fields. While the stored ones live in the catalog alone, a
/// sidecar's stand over them one by one; over the packet inside the file they
/// stand themselves, the catalog they came from having read it. Fields an XMP
/// held last also stand for a photo that has no sidecar or cannot be reached.
fn shown(stored: Option<&StoredIptc>, held: &IptcFields, sidecar: bool) -> IptcFields {
    let Some(stored) = stored else {
        return held.clone();
    };
    if stored.in_xmp {
        let unheld = !sidecar && held.is_empty();
        return if unheld { &stored.fields } else { held }.clone();
    }
    let (under, over) = if sidecar {
        (&stored.fields, held)
    } else {
        (held, &stored.fields)
    };
    let mut fields = under.clone();
    fields.extend(over.clone());
    fields
}

type Catalogued = (HashMap<String, Uuid>, HashMap<Uuid, StoredIptc>);

/// The asset of each catalogued photo, and the fields the catalog holds of it.
async fn catalogued(store: &Store, photos: &[String]) -> Result<Catalogued, String> {
    let assets = store
        .asset_ids_for_paths(photos)
        .await
        .map_err(|error| error.to_string())?;
    let ids: Vec<Uuid> = assets.values().copied().collect();
    let stored = store
        .stored_iptc(&ids)
        .await
        .map_err(|error| error.to_string())?;
    Ok((assets, stored))
}

/// Indexes what the photo's XMP holds now; the caller holds the sidecar's
/// lock. An index left behind is repaired when the fields are next read.
fn index(runtime: &Handle, store: &Store, asset: Uuid, photo: &Path) {
    let indexed = xmp_fields(photo).and_then(|(fields, _)| {
        runtime
            .block_on(store.index_iptc(asset, &fields))
            .map_err(|error| error.to_string())
    });
    if let Err(error) = indexed {
        tracing::warn!(photo = %photo.display(), %error, "IPTC fields not indexed");
    }
}

/// The fields of each photo of `photos`, in the same order.
pub async fn load_iptc(pool: PgPool, photos: Vec<String>) -> Result<Vec<IptcFields>, String> {
    let store = Store::new(pool);
    let (assets, stored) = catalogued(&store, &photos).await?;
    let runtime = Handle::current();
    tokio::task::spawn_blocking(move || {
        photos
            .iter()
            .map(|name| -> Result<IptcFields, String> {
                let photo = Path::new(name);
                let asset = assets.get(name).copied();
                let stored = asset.and_then(|asset| stored.get(&asset));
                let (held, sidecar) =
                    xmp_fields(photo).map_err(|error| format!("{name}: {error}"))?;
                let fields = shown(stored, &held, sidecar);
                let current = stored.map_or(held.is_empty(), |stored| {
                    !stored.in_xmp || stored.fields == fields
                });
                if let Some(asset) = asset
                    && !current
                {
                    let _guard = lock_canonical_path(&redlnx_xmp::resolve_sidecar_path(photo))
                        .map_err(|error| format!("{name}: {error}"))?;
                    index(&runtime, &store, asset, photo);
                }
                Ok(fields)
            })
            .collect::<Result<Vec<IptcFields>, String>>()
    })
    .await
    .map_err(|error| format!("IPTC read task failed: {error}"))?
}

/// What the XMP of a photo holds, for the index; `None` while the photo is out
/// of reach or its files are not on this disk, which reading would download.
pub fn unread_fields(photo: &Path) -> Option<IptcFields> {
    use crate::job_runner::cloud_only;
    let sidecar = redlnx_xmp::resolve_sidecar_path(photo);
    if !photo.is_file() || cloud_only(photo) || cloud_only(&sidecar) {
        return None;
    }
    Some(xmp_fields(photo).map_or_else(|_| IptcFields::new(), |(fields, _)| fields))
}

/// The stored fields that count beside what the photo's files hold, as [`shown`]
/// has them: the ones the catalog alone holds, and the ones an XMP held last of a
/// photo with none left.
pub fn standing<'a>(photo: &Path, stored: Option<&'a StoredIptc>) -> Option<&'a IptcFields> {
    let stored = stored?;
    let unheld = || {
        redlnx_xmp::existing_sidecar_path(photo).is_none()
            && xmp_fields(photo).is_ok_and(|(held, _)| held.is_empty())
    };
    (!stored.in_xmp || unheld()).then_some(&stored.fields)
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct IptcReport {
    pub written: usize,
    /// One line per photo that kept its fields, with the reason.
    pub failed: Vec<String>,
}

/// The fields of the photo its XMP does not hold: they go in its sidecar with
/// the first edit.
fn unwritten(
    photo: &Path,
    stored: &StoredIptc,
    original: Option<&str>,
) -> Result<IptcFields, String> {
    let held = fields_of(photo, original)?;
    let mut fields = shown(Some(stored), &held, original.is_some());
    fields.retain(|key, value| held.get(key) != Some(&*value));
    Ok(fields)
}

/// Makes `change` to the photo's sidecar, whose lock is returned for the index
/// to be written under it. Reads stored catalog-only IPTC under the sidecar
/// lock so concurrent edits or background backfill batches cannot lose fields.
fn write(
    runtime: &Handle,
    store: &Store,
    asset: Uuid,
    photo: &Path,
    change: &IptcFields,
) -> Result<CanonicalWriteGuard, String> {
    let sidecar = redlnx_xmp::claim_sidecar(photo).map_err(|error| error.to_string())?;
    let guard = lock_canonical_path(&sidecar).map_err(|error| error.to_string())?;
    std::fs::File::open(photo).map_err(|error| error.to_string())?;
    if cfg!(target_os = "linux")
        && sidecar.file_stem() != photo.file_stem()
        && sidecar.file_stem() != photo.file_name()
    {
        return Err(format!("ambiguous XMP spelling: {}", sidecar.display()));
    }
    let stored = runtime
        .block_on(store.stored_iptc(&[asset]))
        .map_err(|error| error.to_string())?
        .remove(&asset);
    let original = read_packet(guard.path())?;
    let mut fields = match stored.as_ref() {
        Some(stored) => unwritten(photo, stored, original.as_deref())?,
        None => IptcFields::new(),
    };
    fields.extend(change.clone());
    match XmpWriter::new().write_iptc_locked(&guard, photo, original, &fields) {
        Ok(()) => {
            security_block::resolve(Feature::Metadata, guard.path());
            Ok(guard)
        }
        // On disk, though the system could not vouch for its durability.
        Err(redlnx_common::PhotoStyleError::Io(io)) if was_published(&io) => Ok(guard),
        Err(failure) => {
            security_block::record_write(Feature::Metadata, guard.path(), guard.path(), &failure);
            Err(failure.to_string())
        }
    }
}

/// Makes `change` to every catalogued photo of `photos`. A photo that cannot
/// take it is named in the report and does not stop the others.
pub async fn update_iptc(
    pool: PgPool,
    photos: Vec<String>,
    change: IptcFields,
) -> Result<IptcReport, String> {
    let store = Store::new(pool);
    let assets = store
        .asset_ids_for_paths(&photos)
        .await
        .map_err(|error| error.to_string())?;
    let runtime = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut report = IptcReport::default();
        for name in photos {
            let photo = Path::new(&name);
            let Some(asset) = assets.get(&name).copied() else {
                report.failed.push(format!("{name}: not in the catalog"));
                continue;
            };
            match write(&runtime, &store, asset, photo, &change) {
                Ok(_guard) => {
                    report.written += 1;
                    index(&runtime, &store, asset, photo);
                }
                Err(error) => report.failed.push(format!("{name}: {error}")),
            }
        }
        report
    })
    .await
    .map_err(|error| format!("IPTC write task failed: {error}"))
}
