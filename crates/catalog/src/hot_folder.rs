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

//! `hot_folder` row ops (migration `0051`): the one watched folder and the
//! files taken from it, known by content.

use std::collections::HashSet;

use sqlx::FromRow;

use crate::error::Result;
use crate::store::Store;

#[derive(Debug, Clone, FromRow)]
pub struct HotFolder {
    pub input_dir: String,
    pub style_id: Option<String>,
    pub style_strength: f32,
    /// The export to run on the new photos, without its photos.
    pub request: serde_json::Value,
    pub paused: bool,
}

impl Store {
    pub async fn hot_folder(&self) -> Result<Option<HotFolder>> {
        Ok(sqlx::query_as(
            "SELECT input_dir, style_id, style_strength, request, paused FROM hot_folder",
        )
        .fetch_optional(&self.pool)
        .await?)
    }

    /// Replaces the hot folder; it starts unpaused.
    pub async fn hot_folder_set(&self, folder: &HotFolder) -> Result<()> {
        sqlx::query(
            "INSERT INTO hot_folder (id, input_dir, style_id, style_strength, request, paused) \
             VALUES (1, $1, $2, $3, $4, false) \
             ON CONFLICT (id) DO UPDATE SET input_dir = EXCLUDED.input_dir, \
             style_id = EXCLUDED.style_id, style_strength = EXCLUDED.style_strength, \
             request = EXCLUDED.request, paused = false",
        )
        .bind(&folder.input_dir)
        .bind(&folder.style_id)
        .bind(folder.style_strength)
        .bind(&folder.request)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn hot_folder_set_paused(&self, paused: bool) -> Result<()> {
        sqlx::query("UPDATE hot_folder SET paused = $1")
            .bind(paused)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn hot_folder_delete(&self) -> Result<()> {
        sqlx::query("DELETE FROM hot_folder")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Where the taken files were last seen.
    pub async fn hot_folder_paths(&self) -> Result<HashSet<String>> {
        let paths: Vec<String> = sqlx::query_scalar("SELECT path FROM hot_folder_file")
            .fetch_all(&self.pool)
            .await?;
        Ok(paths.into_iter().collect())
    }

    pub async fn hot_folder_taken(&self) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT count(*) FROM hot_folder_file")
            .fetch_one(&self.pool)
            .await?)
    }

    pub async fn hot_folder_known(&self, content_hash: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM hot_folder_file WHERE content_hash = $1)",
        )
        .bind(content_hash)
        .fetch_one(&self.pool)
        .await?)
    }

    /// Records the file as taken. `false` when its content was taken already
    /// (a rename or a copy): only its path moves.
    pub async fn hot_folder_take(&self, content_hash: &str, path: &str) -> Result<bool> {
        let inserted: bool = sqlx::query_scalar(
            "INSERT INTO hot_folder_file (content_hash, path) VALUES ($1, $2) \
             ON CONFLICT (content_hash) DO UPDATE SET path = EXCLUDED.path \
             RETURNING xmax = 0",
        )
        .bind(content_hash)
        .bind(path)
        .fetch_one(&self.pool)
        .await?;
        Ok(inserted)
    }
}
