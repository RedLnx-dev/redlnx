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

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::Result;
use crate::store::Store;

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct StyleManifest {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub kind: String,
    #[serde(default)]
    pub provenance: Value,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default = "default_version")]
    pub version: i32,
    #[serde(default)]
    pub content_hash: Option<String>,
    #[serde(default)]
    pub layers: Value,
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Clone, FromRow, serde::Serialize)]
pub struct StyleRow {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub provenance: Value,
    pub license: Option<String>,
    pub version: i32,
    pub content_hash: String,
    pub path: String,
    pub created_ts: DateTime<Utc>,
    pub updated_ts: DateTime<Utc>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StyleRescanResult {
    pub styles: Vec<StyleRow>,
    pub skipped: usize,
}

fn default_version() -> i32 {
    1
}

pub fn scan_styles_dirs(dirs: &[PathBuf]) -> Vec<StyleManifest> {
    scan_styles_dirs_with_skipped(dirs).0
}

fn scan_styles_dirs_with_skipped(dirs: &[PathBuf]) -> (Vec<StyleManifest>, usize) {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for dir in dirs {
        scan_styles_dir(dir, &mut out, &mut skipped);
    }
    (out, skipped)
}

pub async fn rescan_styles_index(store: &Store, dirs: &[PathBuf]) -> Result<StyleRescanResult> {
    let (manifests, mut skipped) = scan_styles_dirs_with_skipped(dirs);
    let mut paths = Vec::new();
    for manifest in &manifests {
        match store.upsert_style_by_content_hash(manifest).await {
            Ok(_) => paths.push(manifest.path.clone()),
            Err(err) => {
                skipped += 1;
                tracing::warn!(
                    "styles: skip indexing style slug='{}' path='{}' ({err})",
                    manifest.slug,
                    manifest.path.display()
                );
            }
        }
    }
    store.delete_styles_not_in(&paths).await?;
    Ok(StyleRescanResult {
        styles: store.list_styles().await?,
        skipped,
    })
}

fn scan_styles_dir(dir: &Path, out: &mut Vec<StyleManifest>, skipped: &mut usize) {
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) => {
            tracing::debug!("styles: skip dir {} ({err})", dir.display());
            return;
        }
    };

    for entry in read.flatten() {
        let style_dir = entry.path();
        let manifest_path = style_dir.join("style.json");
        if !style_dir.is_dir() || !manifest_path.exists() {
            continue;
        }
        match load_style_manifest(&style_dir, &manifest_path) {
            Ok(manifest) => out.push(manifest),
            Err(err) => {
                *skipped += 1;
                tracing::warn!(
                    "styles: skip malformed style {} ({err})",
                    style_dir.display()
                );
            }
        }
    }
}

fn load_style_manifest(
    style_dir: &Path,
    manifest_path: &Path,
) -> std::result::Result<StyleManifest, String> {
    let text = std::fs::read_to_string(manifest_path).map_err(|err| err.to_string())?;
    let mut manifest: StyleManifest = serde_json::from_str(&text).map_err(|err| err.to_string())?;
    if !is_valid_style_kind(&manifest.kind) {
        return Err(format!("invalid style kind '{}'", manifest.kind));
    }
    manifest.path = style_dir.to_path_buf();
    if manifest.content_hash.as_deref().unwrap_or("").is_empty() {
        manifest.content_hash = Some(hash_style_layers(style_dir, &manifest.layers)?);
    }
    Ok(manifest)
}

pub fn is_valid_style_kind(kind: &str) -> bool {
    matches!(
        kind,
        "extracted" | "authored" | "pack" | "lr_preset" | "dtstyle" | "costyle"
    )
}

pub fn hash_style_layers(style_dir: &Path, layers: &Value) -> std::result::Result<String, String> {
    let mut files = BTreeSet::new();
    collect_layer_files(layers, &mut files);
    let mut hasher = Sha256::new();
    for file in files {
        let path = Path::new(&file);
        if path.is_absolute() || file.contains("..") {
            return Err(format!("unsafe layer path '{file}'"));
        }
        let bytes = std::fs::read(style_dir.join(path)).map_err(|err| err.to_string())?;
        hasher.update(file.as_bytes());
        hasher.update([0]);
        hasher.update(bytes);
        hasher.update([0]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn collect_layer_files(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if matches!(key.as_str(), "file" | "parametric" | "spatial")
                    && let Some(path) = value.as_str()
                {
                    out.insert(path.to_string());
                }
                collect_layer_files(value, out);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_layer_files(value, out);
            }
        }
        _ => {}
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

impl Store {
    pub async fn style_by_id(&self, id: Uuid) -> Result<Option<StyleRow>> {
        let row = sqlx::query_as::<_, StyleRow>(
            "SELECT id, slug, name, kind, provenance, license, version, content_hash, path, \
                    created_ts, updated_ts \
             FROM style WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    pub async fn upsert_style_by_content_hash(&self, style: &StyleManifest) -> Result<Uuid> {
        let content_hash = style.content_hash.as_deref().unwrap_or_default();
        let path = style.path.to_string_lossy();
        let (id,): (Uuid,) = sqlx::query_as(
            "INSERT INTO style \
             (id, slug, name, kind, provenance, license, version, content_hash, path) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
             ON CONFLICT (content_hash) DO UPDATE SET \
               slug = EXCLUDED.slug, name = EXCLUDED.name, kind = EXCLUDED.kind, \
               provenance = EXCLUDED.provenance, license = EXCLUDED.license, \
               version = EXCLUDED.version, path = EXCLUDED.path, updated_ts = now() \
             RETURNING id",
        )
        .bind(style.id)
        .bind(&style.slug)
        .bind(&style.name)
        .bind(&style.kind)
        .bind(&style.provenance)
        .bind(style.license.as_deref())
        .bind(style.version)
        .bind(content_hash)
        .bind(path.as_ref())
        .fetch_one(&self.pool)
        .await?;
        Ok(id)
    }

    pub async fn update_style_by_id(&self, style: &StyleManifest) -> Result<bool> {
        let content_hash = style.content_hash.as_deref().unwrap_or_default();
        let path = style.path.to_string_lossy();
        let result = sqlx::query(
            "UPDATE style SET \
               slug = $2, name = $3, kind = $4, provenance = $5, license = $6, \
               version = $7, content_hash = $8, path = $9, updated_ts = now() \
             WHERE id = $1",
        )
        .bind(style.id)
        .bind(&style.slug)
        .bind(&style.name)
        .bind(&style.kind)
        .bind(&style.provenance)
        .bind(style.license.as_deref())
        .bind(style.version)
        .bind(content_hash)
        .bind(path.as_ref())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn delete_style(&self, id: Uuid) -> Result<()> {
        sqlx::query("DELETE FROM style WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn list_styles(&self) -> Result<Vec<StyleRow>> {
        let rows = sqlx::query_as::<_, StyleRow>(
            "SELECT id, slug, name, kind, provenance, license, version, content_hash, path, \
                    created_ts, updated_ts \
             FROM style ORDER BY name, slug",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    pub async fn delete_styles_not_in(&self, paths: &[PathBuf]) -> Result<u64> {
        let paths: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect();
        let result = sqlx::query("DELETE FROM style WHERE NOT (path = ANY($1))")
            .bind(&paths)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }
}
