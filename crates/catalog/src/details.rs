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

//! Single-asset detail aggregate for the viewer info panel: one query joining
//! file/metadata/ratings + keyword and collection names as array subselects —
//! no per-section round-trips.

use chrono::{DateTime, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::import::flags;
use crate::store::Store;

#[derive(Debug, Clone, FromRow)]
struct DetailsRow {
    path: String,
    kind: String,
    bytes: Option<i64>,
    capture_ts: Option<DateTime<Utc>>,
    make: Option<String>,
    model: Option<String>,
    lens: Option<String>,
    focal_length: Option<f32>,
    iso: Option<i32>,
    aperture: Option<f32>,
    shutter_speed: Option<f32>,
    width: Option<i32>,
    height: Option<i32>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    flags: i32,
    keywords: Vec<String>,
    collections: Vec<String>,
    collection_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AssetDetails {
    pub asset_id: Uuid,
    pub path: String,
    pub kind: String,
    pub bytes: Option<i64>,
    pub capture_ts: Option<DateTime<Utc>>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
    pub focal_length: Option<f32>,
    pub iso: Option<i32>,
    pub aperture: Option<f32>,
    pub shutter_speed: Option<f32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub rating: u8,
    pub pick: bool,
    pub reject: bool,
    pub color_label: i32,
    pub keywords: Vec<String>,
    pub collections: Vec<String>,
    pub collection_ids: Vec<Uuid>,
}

impl Store {
    pub async fn asset_details(&self, asset_id: Uuid) -> Result<Option<AssetDetails>> {
        let row = sqlx::query_as::<_, DetailsRow>(
            "SELECT f.path, f.kind, f.bytes, a.capture_ts, \
                    m.make, m.model, m.lens, m.focal_length, m.iso, m.aperture, \
                    m.shutter_speed, m.width, m.height, \
                    g.lat AS latitude, g.lon AS longitude, \
                    COALESCE(rf.flags, 0) AS flags, \
                    ARRAY(SELECT k.name FROM asset_keyword ak \
                          JOIN keyword k ON k.id = ak.keyword_id \
                          WHERE ak.asset_id = a.id ORDER BY k.name) AS keywords, \
                    ARRAY(SELECT c.name FROM collection_member cm \
                          JOIN collection c ON c.id = cm.collection_id \
                          WHERE cm.asset_id = a.id ORDER BY c.name, c.id) AS collections, \
                    ARRAY(SELECT c.id FROM collection_member cm \
                          JOIN collection c ON c.id = cm.collection_id \
                          WHERE cm.asset_id = a.id ORDER BY c.name, c.id) AS collection_ids \
             FROM asset a \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id \
             LEFT JOIN ratings_flags rf ON rf.asset_id = a.id \
             LEFT JOIN gps g ON g.asset_id = a.id \
             WHERE a.id = $1",
        )
        .bind(asset_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| {
            let decoded = flags::decode(row.flags);
            AssetDetails {
                asset_id,
                path: row.path,
                kind: row.kind,
                bytes: row.bytes,
                capture_ts: row.capture_ts,
                make: row.make,
                model: row.model,
                lens: row.lens,
                focal_length: row.focal_length,
                iso: row.iso,
                aperture: row.aperture,
                shutter_speed: row.shutter_speed,
                width: row.width,
                height: row.height,
                latitude: row.latitude,
                longitude: row.longitude,
                rating: decoded.rating,
                pick: decoded.pick,
                reject: decoded.reject,
                color_label: decoded.color_label,
                keywords: row.keywords,
                collections: row.collections,
                collection_ids: row.collection_ids,
            }
        }))
    }
}
