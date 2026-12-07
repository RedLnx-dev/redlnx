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

use std::io::{BufRead, Read, Write};
use std::process::{ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde::Deserialize;

#[derive(Deserialize)]
struct Job {
    input: std::path::PathBuf,
    output: std::path::PathBuf,
    executable: std::path::PathBuf,
    parameters: std::collections::BTreeMap<String, serde_json::Value>,
}

pub fn run() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            emit(serde_json::json!({ "error": error }));
            ExitCode::FAILURE
        }
    }
}

fn emit(value: serde_json::Value) {
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{value}");
    let _ = stdout.flush();
}

fn execute() -> Result<(), String> {
    let mut stdin = std::io::BufReader::new(std::io::stdin());
    let mut line = String::new();
    (&mut stdin)
        .take(1024 * 1024 + 1)
        .read_line(&mut line)
        .map_err(|error| error.to_string())?;
    if line.len() > 1024 * 1024 || !line.ends_with('\n') {
        return Err("enhancer job exceeds 1 MiB".into());
    }
    let job: Job = serde_json::from_str(&line).map_err(|error| error.to_string())?;
    let integer = |key: &str| -> Result<u64, String> {
        let value = job
            .parameters
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0);
        if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
            return Err(format!("invalid enhancer parameter: {key}"));
        }
        Ok(value as u64)
    };
    let tile = integer("tile")?;
    let gpu = integer("gpu")?;
    if tile > 2048 || gpu > 32 {
        return Err("invalid enhancer parameters".into());
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let input_cancelled = cancelled.clone();
    std::thread::spawn(move || {
        let mut cancel = [0u8; 1];
        let _ = stdin.read(&mut cancel);
        input_cancelled.store(true, Ordering::Relaxed);
    });
    let model_dir = job
        .executable
        .parent()
        .ok_or("enhancer executable has no parent")?
        .join("models");
    let mut command = std::process::Command::new(&job.executable);
    command
        .arg("-i")
        .arg(job.input)
        .arg("-o")
        .arg(job.output)
        .arg("-n")
        .arg("realesrgan-x4plus")
        .arg("-s")
        .arg("4")
        .arg("-m")
        .arg(model_dir)
        .arg("-t")
        .arg(tile.to_string())
        .arg("-g")
        .arg(gpu.to_string())
        .arg("-f")
        .arg("png")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if job
        .parameters
        .get("tta")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        command.arg("-x");
    }
    // The enhancer is a console program: without this flag Windows opens a
    // console window for it, since this worker has none to share.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("start Vulkan enhancer: {error}"))?;
    #[cfg(windows)]
    let _containment = match ChildJob::attach(&child) {
        Ok(job) => job,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let (updates, receive) = mpsc::sync_channel(64);
    for pipe in [
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let updates = updates.clone();
        std::thread::spawn(move || {
            let mut reader = std::io::BufReader::new(pipe);
            loop {
                let mut record = Vec::new();
                let mut limited = (&mut reader).take(64 * 1024);
                let Ok(count) = limited.read_until(b'\n', &mut record) else {
                    break;
                };
                if count == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&record);
                if let Some(number) = text
                    .trim()
                    .strip_suffix('%')
                    .and_then(|value| value.parse::<f32>().ok())
                {
                    let _ = updates.try_send((number / 100.0).clamp(0.0, 1.0));
                }
            }
        });
    }
    drop(updates);
    emit(serde_json::json!({ "progress": 0.0 }));
    loop {
        if cancelled.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("enhancer cancelled".into());
        }
        while let Ok(progress) = receive.try_recv() {
            emit(serde_json::json!({ "progress": progress }));
        }
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        };
        if let Some(status) = status {
            if !status.success() {
                return Err(format!("Vulkan enhancer exited with {status}"));
            }
            emit(serde_json::json!({ "progress": 1.0 }));
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
struct ChildJob(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl ChildJob {
    fn attach(child: &std::process::Child) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // Closing the last handle also terminates the GPU child if this adapter crashes.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(format!(
                    "create enhancer job: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let job = Self(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const _,
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0
            {
                return Err(format!(
                    "contain enhancer process: {}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(job)
        }
    }
}

#[cfg(windows)]
impl Drop for ChildJob {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
