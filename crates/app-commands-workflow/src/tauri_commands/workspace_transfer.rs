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

//! Export and import of a workspace as one portable file. The catalog writes
//! and merges the workspace and collection files; the workspace's
//! style travels beside them as the `.redlnxstyle` pack the style commands
//! already export and import. The file is a zip of that folder under the
//! workspace file's own extension; an import also takes a folder exported
//! before, or the workspace file inside it.

use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use redlnx_app::catalog_dir;
use redlnx_app_commands_catalog::tauri_commands::library_mutations::{
    LibraryMutationPayload, emit_library_mutation,
};
use redlnx_app_commands_catalog::tauri_commands::library_workspaces::workspace_store;
use redlnx_catalog::{WorkspaceExport, WorkspaceImport};
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::state::AppState;

#[derive(Debug, serde::Serialize)]
pub struct WorkspaceExportOutcome {
    /// `dir` is the written file.
    #[serde(flatten)]
    pub export: WorkspaceExport,
    /// The style pack inside the file, when the workspace has a user style;
    /// a built-in one exists on every machine.
    pub style: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct WorkspaceImportOutcome {
    #[serde(flatten)]
    pub import: WorkspaceImport,
    pub styles: usize,
}

#[tauri::command]
pub async fn library_workspace_export(
    workspace_id: String,
    dest_path: String,
    state: State<'_, AppState>,
) -> Result<WorkspaceExportOutcome, String> {
    let id: Uuid = workspace_id
        .parse()
        .map_err(|error| format!("bad id: {error}"))?;
    let store = workspace_store().await?;
    let staging = staging_dir();
    let outcome = async {
        let export = store
            .workspace_export(id, &staging)
            .await
            .map_err(|error| error.to_string())?;
        let style_id = store
            .workspace_get(id)
            .await
            .map_err(|error| error.to_string())?
            .and_then(|workspace| workspace.settings.style_id);
        let style = export_style(style_id.as_deref(), Path::new(&export.dir), &state)
            .and_then(|pack| Some(Path::new(&pack).file_name()?.to_string_lossy().into_owned()));
        zip_folder(Path::new(&export.dir), Path::new(&dest_path))?;
        Ok::<_, String>(WorkspaceExportOutcome {
            export: WorkspaceExport {
                dir: dest_path.clone(),
                ..export
            },
            style,
        })
    }
    .await;
    let _ = std::fs::remove_dir_all(&staging);
    outcome
}

/// "New catalog from this workspace": the workspace's export goes into a new
/// catalog, which imports it at its first open; the workspace stays here too.
/// The app restarts on the new catalog.
#[tauri::command]
pub async fn catalog_from_workspace(
    app: AppHandle,
    workspace_id: String,
    parent: String,
    name: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let exported = std::env::temp_dir().join(format!(
        "redlnx-workspace-{}.{}",
        Uuid::now_v7(),
        redlnx_catalog::WORKSPACE_FILE_EXT
    ));
    library_workspace_export(workspace_id, exported.to_string_lossy().into_owned(), state).await?;
    // A new catalog copies the user's assets: gigabytes, on the blocking pool.
    let made = tauri::async_runtime::spawn_blocking(move || {
        let made = catalog_dir::create(Path::new(parent.trim()), &name).and_then(|catalog| {
            std::fs::copy(&exported, catalog.join(catalog_dir::PENDING_WORKSPACE_FILE))
                .map(|_| ())
                .map_err(|error| format!("{}: {error}", exported.display()))
        });
        let _ = std::fs::remove_file(&exported);
        made
    })
    .await
    .map_err(|error| format!("catalog create task: {error}"))?;
    made?;
    redlnx_app_commands_catalog::tauri_commands::app_control::restart_app(app);
    Ok(())
}

#[tauri::command]
pub async fn library_workspace_import(
    app: AppHandle,
    path: String,
    state: State<'_, AppState>,
) -> Result<WorkspaceImportOutcome, String> {
    let picked = PathBuf::from(&path);
    let staging = staging_dir();
    let outcome = async {
        let source = if picked.is_dir() {
            picked.clone()
        } else if is_zip(&picked)? {
            unzip(&picked, &staging)?;
            staging.clone()
        } else {
            // The workspace file of a folder exported before.
            picked
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| format!("{path} is not in a folder"))?
        };
        let styles = import_styles(&source, state).await;
        let import = workspace_store()
            .await?
            .workspace_import(&source)
            .await
            .map_err(|error| error.to_string())?;
        Ok::<_, String>(WorkspaceImportOutcome { import, styles })
    }
    .await;
    let _ = std::fs::remove_dir_all(&staging);
    let outcome = outcome?;
    let mut payload = LibraryMutationPayload::new("workspace-imported");
    payload.browse = true;
    payload.timeline = true;
    emit_library_mutation(&app, payload);
    Ok(outcome)
}

fn staging_dir() -> PathBuf {
    std::env::temp_dir().join(format!("redlnx-workspace-{}", Uuid::now_v7()))
}

/// The export folder holds files only: workspace, collections, style.
fn zip_folder(dir: &Path, archive: &Path) -> Result<(), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|error| format!("{}: {error}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for path in files {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        zip.start_file(name, options)
            .map_err(|error| format!("{}: {error}", archive.display()))?;
        zip.write_all(&bytes)
            .map_err(|error| format!("{}: {error}", archive.display()))?;
    }
    let bytes = zip
        .finish()
        .map_err(|error| format!("{}: {error}", archive.display()))?
        .into_inner();
    redlnx_common::canonical_io::atomic_write_canonical(archive, &bytes)
        .map_err(|error| format!("{}: {error}", archive.display()))
}

fn is_zip(path: &Path) -> Result<bool, String> {
    let mut head = [0u8; 4];
    let mut file = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(file.read_exact(&mut head).is_ok() && &head == b"PK\x03\x04")
}

fn unzip(archive: &Path, dir: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|error| format!("{}: {error}", archive.display()))?;
    zip::ZipArchive::new(BufReader::new(file))
        .and_then(|mut zip| zip.extract(dir))
        .map_err(|error| format!("{}: {error}", archive.display()))
}

fn export_style(style_id: Option<&str>, dir: &Path, state: &State<'_, AppState>) -> Option<String> {
    use super::style_pack::{StylePackSource, export_style_as_pack};
    let style_id: Uuid = style_id?.parse().ok()?;
    match export_style_as_pack(
        StylePackSource::StyleId(style_id),
        dir.to_string_lossy().to_string(),
        state.clone(),
    ) {
        Ok(path) => Some(path.to_string_lossy().to_string()),
        Err(error) => {
            tracing::warn!("workspace export: style {style_id} not exported ({error})");
            None
        }
    }
}

async fn import_styles(source: &Path, state: State<'_, AppState>) -> usize {
    let Ok(read) = std::fs::read_dir(source) else {
        return 0;
    };
    let mut imported = 0;
    for path in read.flatten().map(|entry| entry.path()) {
        if path.extension().and_then(|ext| ext.to_str()) != Some("redlnxstyle") {
            continue;
        }
        let path = path.to_string_lossy().to_string();
        match super::style_pack::import_style_pack(path.clone(), state.clone()).await {
            Ok(_) => imported += 1,
            Err(error) => tracing::warn!("workspace import: style {path} skipped ({error})"),
        }
    }
    imported
}
