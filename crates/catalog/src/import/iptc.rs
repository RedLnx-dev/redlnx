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

//! The IPTC fields an lrcat import brings in. They go to the index alone, and
//! only for a photo that has no row: an import writes no sidecar, and what was
//! edited here stands.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use redlnx_xmp::IptcFields;
use uuid::Uuid;

use crate::error::{CatalogError, Result};

use super::map::MappedImport;

pub(crate) struct IptcRow {
    pub external_image_id: i64,
    pub asset_id: Uuid,
    pub fields: IptcFields,
}

/// The fields the lrcat has for the images of `links`, one read for all.
async fn read(lrcat_path: &Path, links: HashMap<i64, Uuid>) -> Result<Vec<IptcRow>> {
    if links.is_empty() {
        return Ok(Vec::new());
    }
    let path = lrcat_path.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<Vec<IptcRow>> {
        let fields =
            redlnx_interop::lrcat::load_image_iptc(&path, |image| links.contains_key(&image))
                .map_err(CatalogError::LrcatRead)?;
        Ok(fields
            .into_iter()
            .map(|(image, fields)| IptcRow {
                external_image_id: image,
                asset_id: links[&image],
                fields,
            })
            .collect::<Vec<IptcRow>>())
    })
    .await
    .map_err(|error| CatalogError::LrcatRead(error.to_string()))?
}

/// Distinct external image ids of the master photos registered by `mapped`.
pub(super) fn master_external_ids(mapped: &MappedImport) -> Vec<i64> {
    let copies: HashSet<Uuid> = mapped
        .variants
        .iter()
        .filter(|variant| variant.kind == "virtual_copy")
        .map(|variant| variant.id)
        .collect();
    let mut seen = HashSet::new();
    mapped
        .asset_sources
        .iter()
        .filter(|link| !copies.contains(&link.variant_id) && seen.insert(link.external_image_id))
        .map(|link| link.external_image_id)
        .collect()
}

/// The fields of the photos `mapped` registers. A virtual copy is its master's
/// photo, which takes the master's fields.
pub(super) async fn of_mapped(lrcat_path: &Path, mapped: &MappedImport) -> Result<Vec<IptcRow>> {
    let copies: HashSet<Uuid> = mapped
        .variants
        .iter()
        .filter(|variant| variant.kind == "virtual_copy")
        .map(|variant| variant.id)
        .collect();
    let links = mapped
        .asset_sources
        .iter()
        .filter(|link| !copies.contains(&link.variant_id))
        .map(|link| (link.external_image_id, link.asset_id))
        .collect();
    read(lrcat_path, links).await
}
