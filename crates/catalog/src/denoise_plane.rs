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

//! Catalog census of the AI-denoised plane collaterals.
//!
//! The authority on whether a plane is usable is the plane itself: its header
//! carries the identity the render matches on, so this table can be lost,
//! rebuilt or lag behind without a photo ever rendering wrong. It exists so the
//! library can answer what the denoiser has already paid for — how many photos,
//! how many bytes, which key — without walking every shoot's collateral folder.

use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DenoisePlaneRow {
    pub plane_key: String,
    pub path: String,
    pub width: i32,
    pub height: i32,
    pub bytes: i64,
}

impl Store {
    /// Record the plane a render just wrote for `path`'s asset. Returns false
    /// when the photo is not in the catalog — an export of a loose file is a
    /// legitimate way to reach the denoiser, and it is not an error.
    pub async fn upsert_denoise_plane_by_path(
        &self,
        photo_path: &str,
        plane: &DenoisePlaneRow,
    ) -> Result<bool> {
        let asset_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT a.id FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.path = $1 LIMIT 1",
        )
        .bind(photo_path)
        .fetch_optional(&self.pool)
        .await?;
        let Some(asset_id) = asset_id else {
            return Ok(false);
        };
        sqlx::query(
            "INSERT INTO ai_denoise_plane \
                 (asset_id, plane_key, path, width, height, bytes, written_at) \
             VALUES ($1, $2, $3, $4, $5, $6, now()) \
             ON CONFLICT (asset_id) DO UPDATE SET \
               plane_key = EXCLUDED.plane_key, \
               path = EXCLUDED.path, \
               width = EXCLUDED.width, \
               height = EXCLUDED.height, \
               bytes = EXCLUDED.bytes, \
               written_at = now()",
        )
        .bind(asset_id)
        .bind(&plane.plane_key)
        .bind(&plane.path)
        .bind(plane.width)
        .bind(plane.height)
        .bind(plane.bytes)
        .execute(&self.pool)
        .await?;
        Ok(true)
    }
}
