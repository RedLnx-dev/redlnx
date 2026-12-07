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

use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use redlnx_common::plugins::{PluginProvenance, PluginSelection};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::{InstalledPlugin, asset_path, platform, verify};

const MAX_RECORD_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginProgress {
    pub progress: f32,
    #[serde(default)]
    pub message: String,
}

struct JobDirectory(std::path::PathBuf);

impl Drop for JobDirectory {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "plugin handoff cleanup failed");
        }
    }
}

pub async fn run(
    plugin: &InstalledPlugin,
    selection: &PluginSelection,
    app_data: &Path,
    input_png: &[u8],
    cancelled: &AtomicBool,
    progress: &(dyn Fn(PluginProgress) + Send + Sync),
    host_adapter: Option<&Path>,
) -> Result<(Vec<u8>, PluginProvenance), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("plugin job cancelled".into());
    }
    let provenance = verify(plugin, selection)?;
    let root = app_data.join("plugin-jobs");
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    if !root
        .canonicalize()
        .map_err(|error| error.to_string())?
        .starts_with(app_data.canonicalize().map_err(|error| error.to_string())?)
    {
        return Err("plugin handoff directory escapes app-data".into());
    }
    let directory = root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&directory).map_err(|error| error.to_string())?;
    let directory = JobDirectory(directory);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&directory.0, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    let input = directory.0.join("input.png");
    let output = directory.0.join("output.png");
    std::fs::write(&input, input_png).map_err(|error| error.to_string())?;
    let entry = &plugin.manifest.entries[platform()];
    let executable = asset_path(plugin, &entry.executable)?;
    let job = serde_json::to_vec(&serde_json::json!({
        "protocol": 1, "input": input, "output": output,
        "format": plugin.manifest.image_format, "colorspace": "srgb", "slot": selection.slot,
        "executable": executable,
        "parameters": provenance.parameters,
        "models": plugin.manifest.models.iter().map(|model| (&model.file, plugin.directory.join(&model.file))).collect::<std::collections::BTreeMap<_, _>>()
    })).map_err(|error| error.to_string())?;
    let mut command = match entry.adapter {
        Some(_) => {
            let mut command = tokio::process::Command::new(
                host_adapter.ok_or("plugin requires the RedLnx enhancer adapter")?,
            );
            command.arg("--enhancer-worker");
            command
        }
        None => {
            let mut command = tokio::process::Command::new(executable);
            command.args(&entry.args);
            command
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err("plugin job cancelled".into());
    }
    let mut child = command
        .current_dir(&plugin.directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("start plugin: {error}"))?;
    let mut stdin = Some(child.stdin.take().ok_or("plugin stdin unavailable")?);
    let mut stdout = BufReader::new(child.stdout.take().ok_or("plugin stdout unavailable")?);
    let exchange = async {
        if cancelled.load(Ordering::Relaxed) {
            return Err("plugin job cancelled".into());
        }
        let input = stdin.as_mut().ok_or("plugin stdin unavailable")?;
        input
            .write_all(&job)
            .await
            .map_err(|error| error.to_string())?;
        input
            .write_all(b"\n")
            .await
            .map_err(|error| error.to_string())?;
        input.flush().await.map_err(|error| error.to_string())?;
        if entry.adapter.is_none() {
            drop(stdin.take());
        }
        let mut total_bytes = 0usize;
        loop {
            let record = read_record(&mut stdout).await?;
            if record.is_empty() {
                break;
            }
            total_bytes += record.len();
            if total_bytes > 64 * 1024 * 1024 {
                return Err("plugin stdout exceeds protocol limit".into());
            }
            let record: serde_json::Value = serde_json::from_slice(&record)
                .map_err(|error| format!("plugin progress protocol: {error}"))?;
            if let Some(error) = record.get("error").and_then(serde_json::Value::as_str) {
                return Err(format!("plugin failed: {error}"));
            }
            let update: PluginProgress = serde_json::from_value(record)
                .map_err(|error| format!("plugin progress protocol: {error}"))?;
            if !update.progress.is_finite() || !(0.0..=1.0).contains(&update.progress) {
                return Err("invalid plugin progress".into());
            }
            progress(update);
        }
        let status = child.wait().await.map_err(|error| error.to_string())?;
        if !status.success() {
            return Err(format!("plugin exited with {status}"));
        }
        Ok(())
    };
    let cancellation = async {
        loop {
            if cancelled.load(Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let result = tokio::select! {
        biased;
        () = cancellation => Err("plugin job cancelled".into()),
        result = exchange => result,
    };
    if let Err(error) = result {
        drop(stdin.take());
        if entry.adapter.is_none()
            || tokio::time::timeout(Duration::from_secs(5), child.wait())
                .await
                .is_err()
        {
            if let Some(pid) = child.id() {
                terminate_tree(pid).await;
            }
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
        return Err(error);
    }
    let output = output
        .canonicalize()
        .map_err(|error| format!("plugin produced no output: {error}"))?;
    if !output.starts_with(
        directory
            .0
            .canonicalize()
            .map_err(|error| error.to_string())?,
    ) {
        return Err("plugin output escapes handoff directory".into());
    }
    let metadata = std::fs::metadata(&output).map_err(|error| error.to_string())?;
    if metadata.len() > 2 * 1024 * 1024 * 1024 {
        return Err("plugin output exceeds 2 GiB".into());
    }
    let bytes = std::fs::read(output).map_err(|error| error.to_string())?;
    Ok((bytes, provenance))
}

async fn terminate_tree(pid: u32) {
    #[cfg(unix)]
    let _ = tokio::process::Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    #[cfg(windows)]
    let _ = tokio::process::Command::new("taskkill.exe")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
}

async fn read_record<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> Result<Vec<u8>, String> {
    let mut record = Vec::new();
    loop {
        let buffer = reader.fill_buf().await.map_err(|error| error.to_string())?;
        if buffer.is_empty() {
            return Ok(record);
        }
        let length = buffer
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(buffer.len(), |index| index + 1);
        let complete = buffer[length - 1] == b'\n';
        if record.len() + length > MAX_RECORD_BYTES {
            return Err("plugin progress record exceeds 64 KiB".into());
        }
        record.extend_from_slice(&buffer[..length]);
        reader.consume(length);
        if complete {
            return Ok(record);
        }
    }
}
