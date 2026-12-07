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

//! ncnn Vulkan session for the sensor denoisers. GPU discovery runs in a child process.

use std::{
    ffi::{CString, c_void},
    path::{Path, PathBuf},
    sync::OnceLock,
};

use crate::nr_execution::NcnnDevice;
use redlnx_ncnn_sys as sys;

fn init_gpu() -> Result<(), String> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let driver = {
            use std::os::unix::ffi::OsStrExt;
            std::env::current_exe()
                .ok()
                .and_then(|exe| {
                    exe.parent()
                        .map(|dir| dir.join("../Frameworks/libMoltenVK.dylib"))
                })
                .filter(|path| path.is_file())
                .and_then(|path| CString::new(path.as_os_str().as_bytes()).ok())
        };
        #[cfg(not(target_os = "macos"))]
        let driver: Option<CString> = None;
        // SAFETY: ncnn owns the process-global instance after successful creation.
        let result = unsafe {
            sys::redlnx_ncnn_create_gpu_instance(
                driver
                    .as_ref()
                    .map_or(std::ptr::null(), |path| path.as_ptr()),
            )
        };
        if result == 0 {
            unsafe { sys::redlnx_ncnn_set_cpu_powersave(0) };
            Ok(())
        } else {
            Err(format!("ncnn Vulkan instance failed: {result}"))
        }
    })
    .clone()
}

pub fn probe_devices() -> Result<Vec<NcnnDevice>, String> {
    init_gpu()?;
    // SAFETY: enumeration follows successful instance creation in this process.
    let count = unsafe { sys::redlnx_ncnn_gpu_count() };
    if count < 0 {
        return Err(format!("ncnn GPU enumeration failed: {count}"));
    }
    (0..count)
        .map(|index| {
            let mut info = sys::GpuInfo::default();
            // SAFETY: index is from ncnn's count and info is writable.
            let result = unsafe { sys::redlnx_ncnn_gpu_info(index, &mut info) };
            if result != 0 {
                return Err(format!("ncnn GPU {index} probe failed: {result}"));
            }
            Ok(NcnnDevice {
                index,
                vendor: info.vendor,
                device: info.device,
                kind: info.kind,
                fp16_storage: info.fp16_storage != 0,
                cooperative_matrix: info.cooperative_matrix != 0,
            })
        })
        .collect()
}

pub fn probe_json() -> Result<String, String> {
    serde_json::to_string(&probe_devices()?).map_err(|error| error.to_string())
}

pub struct Session {
    net: sys::Handle,
    cache: sys::Handle,
    cache_path: PathBuf,
    output: CString,
    clamps: Vec<Clamp>,
}

/// A scalar bound that ends the graph. It runs here, after the finite check:
/// on the device ncnn's max/min turns a NaN output into the bound, so a broken
/// inference would arrive as a finite black plane.
#[derive(Clone, Copy)]
enum Clamp {
    Max(f32),
    Min(f32),
}

/// The blob that feeds the scalar max/min layers producing `out0`, and those
/// layers in graph order.
fn unclamped_output(param: &str) -> (String, Vec<Clamp>) {
    let mut producers = std::collections::HashMap::new();
    for line in param.lines().skip(2) {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let counts = (
            tokens.get(2).and_then(|n| n.parse::<usize>().ok()),
            tokens.get(3).and_then(|n| n.parse::<usize>().ok()),
        );
        let (Some(inputs), Some(outputs)) = counts else {
            continue;
        };
        let Some(blobs) = tokens.get(4..4 + inputs + outputs) else {
            continue;
        };
        for output in &blobs[inputs..] {
            producers.insert(
                *output,
                (
                    tokens[0],
                    blobs[..inputs].to_vec(),
                    tokens[4 + inputs + outputs..].to_vec(),
                ),
            );
        }
    }
    let mut blob = "out0";
    let mut clamps = Vec::new();
    while let Some((kind, inputs, params)) = producers.get(blob) {
        let param = |key: &str| {
            params
                .iter()
                .find_map(|entry| entry.strip_prefix(key)?.strip_prefix('='))
        };
        if *kind != "BinaryOp" || inputs.len() != 1 || param("1") != Some("1") {
            break;
        }
        let bound = param("2")
            .and_then(|value| value.parse().ok())
            .unwrap_or(0.0);
        clamps.push(match param("0") {
            Some("4") => Clamp::Max(bound),
            Some("5") => Clamp::Min(bound),
            _ => break,
        });
        blob = inputs[0];
    }
    clamps.reverse();
    (blob.to_owned(), clamps)
}

// ncnn's net and pipeline cache are not tied to the thread that created them;
// every owner uses a session from one thread at a time.
unsafe impl Send for Session {}

impl Session {
    pub fn load(
        param: &Path,
        bin: &Path,
        device: NcnnDevice,
        cache_dir: &Path,
    ) -> Result<Self, String> {
        init_gpu()?;
        if !device.fp16_storage || device.kind == 3 {
            return Err("ncnn Vulkan device lacks fp16 storage or is a CPU device".into());
        }
        std::fs::create_dir_all(cache_dir)
            .map_err(|error| format!("create ncnn cache {}: {error}", cache_dir.display()))?;
        let stem = param
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or("invalid ncnn model name")?;
        let model_bytes = std::fs::read(bin)
            .map_err(|error| format!("read ncnn model {}: {error}", bin.display()))?;
        let model_digest = blake3::hash(&model_bytes).to_hex();
        let graph = std::fs::read_to_string(param)
            .map_err(|error| format!("read ncnn graph {}: {error}", param.display()))?;
        let (output, clamps) = unclamped_output(&graph);
        let output = CString::new(output).map_err(|_| "ncnn output blob name contains NUL")?;
        let cache_path = cache_dir.join(format!(
            "{stem}-{}-{:04x}-{:04x}.ncnncache",
            &model_digest[..12],
            device.vendor,
            device.device
        ));
        // SAFETY: ncnn returns owned handles; Drop releases them in dependency order.
        let net = unsafe { sys::ncnn_net_create() };
        let cache = unsafe { sys::ncnn_pipelinecache_create(device.index) };
        if net.is_null() || cache.is_null() {
            if !net.is_null() {
                unsafe { sys::ncnn_net_destroy(net) };
            }
            if !cache.is_null() {
                unsafe { sys::ncnn_pipelinecache_destroy(cache) };
            }
            return Err("ncnn session allocation failed".into());
        }
        let session = Self {
            net,
            cache,
            cache_path,
            output,
            clamps,
        };
        let opt = unsafe { sys::ncnn_net_get_option(net) };
        unsafe {
            sys::ncnn_net_set_vulkan_device(net, device.index);
            sys::ncnn_option_set_use_vulkan_compute(opt, 1);
            sys::ncnn_option_set_use_fp16_packed(opt, 1);
            sys::ncnn_option_set_use_fp16_storage(opt, 1);
            sys::ncnn_option_set_use_fp16_arithmetic(opt, 0);
            sys::ncnn_option_set_use_winograd_convolution(opt, 1);
            sys::ncnn_option_set_use_cooperative_matrix(opt, 1);
            sys::ncnn_option_set_pipeline_cache(opt, cache);
        }
        if session.cache_path.is_file() {
            let result = session.cache_io(&session.cache_path, true)?;
            redlnx_common::trace_event!(
                "ncnn_pipeline_cache_loaded",
                "path={} result={}",
                redlnx_common::trace::quoted(&(session.cache_path.display()).to_string()),
                result
            );
            if result != 0 {
                unsafe { sys::ncnn_pipelinecache_clear(session.cache) };
            }
        }
        let param_result = load_param(net, param)?;
        let model_result = if param_result == 0 {
            load_model(net, bin)?
        } else {
            -1
        };
        if param_result != 0 || model_result != 0 {
            return Err(format!(
                "load ncnn model {}: param={param_result}, bin={model_result}",
                param.display()
            ));
        }
        // Persist compiled pipelines for the next process. A stale driver cache is
        // rejected by ncnn's cache loader and replaced after model load.
        let temp = session.cache_path.with_extension("ncnncache.tmp");
        if session.cache_io(&temp, false)? == 0 {
            #[cfg(windows)]
            if session.cache_path.exists() {
                let _ = std::fs::remove_file(&session.cache_path);
            }
            std::fs::rename(&temp, &session.cache_path).map_err(|error| {
                format!("save ncnn cache {}: {error}", session.cache_path.display())
            })?;
        } else {
            let _ = std::fs::remove_file(temp);
            tracing::warn!(path = %session.cache_path.display(), "ncnn pipeline cache could not be saved");
        }
        Ok(session)
    }

    fn cache_io(&self, path: &Path, load: bool) -> Result<i32, String> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            Ok(unsafe {
                if load {
                    sys::ncnn_pipelinecache_load_w(self.cache, wide.as_ptr())
                } else {
                    sys::ncnn_pipelinecache_save_w(self.cache, wide.as_ptr())
                }
            })
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::ffi::OsStrExt;
            let path = CString::new(path.as_os_str().as_bytes())
                .map_err(|_| "ncnn cache path contains NUL")?;
            Ok(unsafe {
                if load {
                    sys::ncnn_pipelinecache_load(self.cache, path.as_ptr())
                } else {
                    sys::ncnn_pipelinecache_save(self.cache, path.as_ptr())
                }
            })
        }
    }

    pub fn infer(
        &mut self,
        input: &mut [f32],
        channels: usize,
        size: usize,
        condition: Option<f32>,
        output_channels: usize,
    ) -> Result<Vec<f32>, String> {
        let expected = channels
            .checked_mul(size)
            .and_then(|n| n.checked_mul(size))
            .ok_or("ncnn tensor size overflow")?;
        if input.len() != expected {
            return Err(format!(
                "ncnn input has {} samples, expected {expected}",
                input.len()
            ));
        }
        let dim = i32::try_from(size).map_err(|_| "ncnn tensor dimension overflow")?;
        let channels = i32::try_from(channels).map_err(|_| "ncnn tensor channels overflow")?;
        let mat = unsafe {
            sys::ncnn_mat_create_external_3d(
                dim,
                dim,
                channels,
                input.as_mut_ptr().cast::<c_void>(),
                std::ptr::null_mut(),
            )
        };
        if mat.is_null() {
            return Err("ncnn input allocation failed".into());
        }
        let extractor = unsafe { sys::ncnn_extractor_create(self.net) };
        if extractor.is_null() {
            unsafe { sys::ncnn_mat_destroy(mat) };
            return Err("ncnn extractor allocation failed".into());
        }
        let mut cond = condition.map(|value| [value]);
        let mut cond_mat = std::ptr::null_mut();
        let mut output = std::ptr::null_mut();
        let result = (|| {
            let rc = unsafe { sys::ncnn_extractor_input(extractor, c"in0".as_ptr(), mat) };
            if rc != 0 {
                return Err(format!("ncnn input in0 failed: {rc}"));
            }
            if let Some(ref mut value) = cond {
                cond_mat = unsafe {
                    sys::ncnn_mat_create_external_1d(
                        1,
                        value.as_mut_ptr().cast(),
                        std::ptr::null_mut(),
                    )
                };
                if cond_mat.is_null() {
                    return Err("ncnn condition allocation failed".into());
                }
                let rc = unsafe { sys::ncnn_extractor_input(extractor, c"in1".as_ptr(), cond_mat) };
                if rc != 0 {
                    return Err(format!("ncnn input in1 failed: {rc}"));
                }
            }
            let rc = unsafe {
                sys::ncnn_extractor_extract(extractor, self.output.as_ptr(), &mut output)
            };
            if rc != 0 || output.is_null() {
                return Err(format!("ncnn extraction failed: {rc}"));
            }
            let (w, h, c, elem, pack) = unsafe {
                (
                    sys::ncnn_mat_get_w(output),
                    sys::ncnn_mat_get_h(output),
                    sys::ncnn_mat_get_c(output),
                    sys::ncnn_mat_get_elemsize(output),
                    sys::ncnn_mat_get_elempack(output),
                )
            };
            if (w, h, c, elem, pack) != (dim, dim, output_channels as i32, 4, 1) {
                return Err(format!(
                    "ncnn output shape/type {c}x{h}x{w}, elem={elem}, pack={pack}"
                ));
            }
            let plane = size * size;
            let mut values = Vec::with_capacity(output_channels * plane);
            for channel in 0..output_channels {
                let data = unsafe { sys::ncnn_mat_get_channel_data(output, channel as i32) };
                if data.is_null() {
                    return Err(format!("ncnn output channel {channel} is null"));
                }
                values.extend_from_slice(unsafe {
                    std::slice::from_raw_parts(data.cast::<f32>(), plane)
                });
            }
            if values.iter().any(|value| !value.is_finite()) {
                return Err("ncnn returned non-finite output".into());
            }
            for clamp in &self.clamps {
                for value in &mut values {
                    *value = match *clamp {
                        Clamp::Max(bound) => value.max(bound),
                        Clamp::Min(bound) => value.min(bound),
                    };
                }
            }
            Ok(values)
        })();
        unsafe {
            if !output.is_null() {
                sys::ncnn_mat_destroy(output);
            }
            if !cond_mat.is_null() {
                sys::ncnn_mat_destroy(cond_mat);
            }
            sys::ncnn_extractor_destroy(extractor);
            sys::ncnn_mat_destroy(mat);
        }
        result
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            sys::ncnn_net_destroy(self.net);
            sys::ncnn_pipelinecache_destroy(self.cache);
        }
    }
}

fn load_param(net: sys::Handle, path: &Path) -> Result<i32, String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        Ok(unsafe { sys::ncnn_net_load_param_w(net, wide.as_ptr()) })
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "ncnn model path contains NUL")?;
        Ok(unsafe { sys::ncnn_net_load_param(net, path.as_ptr()) })
    }
}

fn load_model(net: sys::Handle, path: &Path) -> Result<i32, String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        Ok(unsafe { sys::ncnn_net_load_model_w(net, wide.as_ptr()) })
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "ncnn model path contains NUL")?;
        Ok(unsafe { sys::ncnn_net_load_model(net, path.as_ptr()) })
    }
}
