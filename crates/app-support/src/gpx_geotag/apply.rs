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

//! A geotag lands in the catalog at once, in one transaction with its undo
//! rows; [`super::sync`] then brings the XMP sidecars level with it.
use super::{AUTHORING, GeotagPreview, GeotagReport, preview::plan};
use redlnx_catalog::{
    PgPool, Store,
    geotag::{GeotagWrite, GpsProjection},
};
use std::path::Path;

pub async fn apply(pool: PgPool, expected: GeotagPreview) -> Result<GeotagReport, String> {
    let _authoring = AUTHORING.lock().await;
    let (preview, targets) = plan(pool.clone(), expected.request, true).await?;
    if preview.revision != expected.revision {
        return Err("GPX preview is stale; refresh it before applying".into());
    }
    let writes: Vec<GeotagWrite> = preview
        .photos
        .iter()
        .zip(&targets)
        .filter_map(|(photo, target)| {
            let point = photo.coordinates.filter(|_| photo.applicable)?;
            Some(GeotagWrite {
                asset_id: target.asset_id,
                xmp_path: redlnx_xmp::writable_sidecar_path(Path::new(&target.path))
                    .to_string_lossy()
                    .into_owned(),
                prior: target.projection(),
                applied: GpsProjection::from(point),
            })
        })
        .collect();
    let mut report = GeotagReport {
        batch_id: uuid::Uuid::new_v4().to_string(),
        applied: 0,
        skipped: preview.unavailable.len() + preview.photos.len() - writes.len(),
        failed: 0,
        errors: Vec::new(),
    };
    if writes.is_empty() {
        return Ok(report);
    }
    let refused = Store::new(pool)
        .geotag_commit(
            &report.batch_id,
            &preview.revision,
            &chrono::Utc::now().to_rfc3339(),
            &writes,
        )
        .await
        .map_err(|e| e.to_string())?;
    report.applied = writes.len() - refused.len();
    report.failed = refused.len();
    report.errors = refused
        .iter()
        .map(|id| format!("{id}: GPS changed concurrently; left as it is"))
        .collect();
    Ok(report)
}
