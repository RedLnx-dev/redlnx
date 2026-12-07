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

//! AMD MIGraphX: the Linux core built with it, or AMD's plugin on Windows. It
//! runs `MIGRAPHX_GRAPHS` in place of the generic engine once each is compiled
//! at rest ([`compile`]): a compilation takes minutes, so no click waits on it.

use std::path::{Path, PathBuf};

use redlnx_common::{PhotoStyleError, Result};

use crate::optimized_graph_cache;

pub const LABEL: &str = "MIGraphX";
/// Windows: AMD's plugin, copied here from Windows ML's package; it registers
/// into the DirectML core.
pub const PLUGIN_DIR: &str = "migraphx-plugin";
/// The plugin's EP name and library, relative to [`PLUGIN_DIR`].
pub const PLUGIN_MANIFEST: &str = "plugin.json";

#[derive(serde::Deserialize, serde::Serialize)]
pub struct PluginManifest {
    pub ep: String,
    pub library: PathBuf,
}

/// The installed Windows plugin: its EP name and library.
pub fn plugin() -> Option<(String, PathBuf)> {
    if !cfg!(target_os = "windows") {
        return None;
    }
    let directory = crate::managed_runtime::default_runtime_assets_dir().join(PLUGIN_DIR);
    let manifest: PluginManifest =
        serde_json::from_slice(&std::fs::read(directory.join(PLUGIN_MANIFEST)).ok()?).ok()?;
    let library = directory.join(manifest.library);
    library.is_file().then_some((manifest.ep, library))
}

/// Linux: ROCm's compute device (`/dev/kfd`) opens for this user, read and
/// write, which MIGraphX computes through. A Flatpak sandbox does not expose
/// it, and a user outside its group is refused. `true` elsewhere.
pub fn compute_device_accessible() -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: a NUL-terminated path; access(2) reads nothing else.
        unsafe { libc::access(c"/dev/kfd".as_ptr(), libc::R_OK | libc::W_OK) == 0 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

static REGISTERED: std::sync::OnceLock<std::result::Result<String, String>> =
    std::sync::OnceLock::new();

/// The plugin's device, the library registered on the first call.
pub(crate) fn device() -> std::result::Result<ort::device::Device<'static>, String> {
    let environment = crate::runtime::ort_environment().map_err(|error| error.to_string())?;
    let ep = REGISTERED
        .get_or_init(|| {
            let (ep, library) = plugin().ok_or("the MIGraphX plugin is not installed")?;
            environment
                .register_ep_library(&ep, &library)
                .map(|()| ep)
                .map_err(|error| format!("register {}: {error}", library.display()))
        })
        .clone()?;
    environment
        .devices()
        .find(|device| device.ep().is_ok_and(|name| name == ep))
        .ok_or_else(|| "the MIGraphX plugin lists no supported GPU".to_string())
}

/// The level part of a marker's key: the marker records that this core
/// compiled the graph on this machine.
const LEVEL: &str = "compiled";

/// The graphs MIGraphX is measured faster on (Radeon 780M, warm Run against
/// WebGPU): the TreeNets, 132-141 ms a batch against 310. ZIM, the face
/// detector and the scene classifier run no faster and open slower; the
/// Subject, the mattings and the sky are unmeasured.
const MIGRAPHX_GRAPHS: [(&str, &str); 2] = [
    ("treenet-bayer.onnx", "sensor-denoise"),
    ("treenet-xtrans.onnx", "sensor-denoise"),
];

fn routed(model: &Path) -> Option<&'static str> {
    let name = model.file_name()?.to_str()?;
    MIGRAPHX_GRAPHS
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, consumer)| *consumer)
}

fn slot(model: &Path) -> Option<optimized_graph_cache::OptimizedGraph> {
    routed(model)?;
    optimized_graph_cache::lookup_migraphx(model, LEVEL)
}

pub fn compiled(model: &Path) -> bool {
    slot(model).is_some_and(|slot| slot.hit().is_some())
}

/// MIGraphX runs `model` in this process: compiled, and the provider
/// registers. A caller choosing a graph for MIGraphX asks this.
pub fn serves(model: &Path) -> bool {
    compiled(model) && crate::runtime::migraphx_ready()
}

pub fn needs_compile(model: &Path) -> bool {
    crate::runtime::migraphx_ready()
        && slot(model).is_some_and(|slot| slot.hit().is_none())
        && !failed(model)
}

fn failed(model: &Path) -> bool {
    optimized_graph_cache::lookup_migraphx_failed(model, LEVEL)
        .is_some_and(|slot| slot.hit().is_some())
}

/// Keep a failed compilation, its process killed included, from being retried
/// at every rest.
pub fn mark_failed(model: &Path) {
    let Some(slot) = optimized_graph_cache::lookup_migraphx_failed(model, LEVEL) else {
        return;
    };
    if let Some(staged) = slot.stage()
        && std::fs::write(staged.path(), []).is_ok()
    {
        staged.publish();
    }
}

/// Compile `model` and run it at each shape the app feeds it, so its programs
/// are on disk before a session needs them. `Ok(false)`: nothing to compile.
pub fn compile(model: &Path) -> Result<bool> {
    let consumer = routed(model).ok_or_else(|| {
        PhotoStyleError::Inference(format!("{} is not a MIGraphX graph", model.display()))
    })?;
    let slot = slot(model).ok_or_else(|| {
        PhotoStyleError::Inference("the MIGraphX cache directory is unavailable".to_string())
    })?;
    let Some(staged) = slot.stage() else {
        return Ok(false);
    };
    let started = std::time::Instant::now();
    let mut session = crate::runtime::load_accelerated_session(model, consumer, LABEL)?;
    crate::tensorrt_rtx::run_once(model, &mut session).map_err(|error| {
        PhotoStyleError::Inference(format!("run {} on MIGraphX: {error}", model.display()))
    })?;
    drop(session);
    std::fs::write(staged.path(), []).map_err(|error| {
        PhotoStyleError::Inference(format!("write {}: {error}", staged.path().display()))
    })?;
    redlnx_common::trace_event!(
        "migraphx_graph_compiled",
        "consumer={} model={} compiled_s={}",
        consumer,
        redlnx_common::trace::quoted(&(model.display()).to_string()),
        started.elapsed().as_secs_f32()
    );
    Ok(staged.publish().is_some())
}
