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

//! Narrow bindings to the pinned ncnn C API and GPU enumeration shim.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

pub type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuInfo {
    pub vendor: u32,
    pub device: u32,
    pub kind: c_int,
    pub fp16_storage: c_int,
    pub cooperative_matrix: c_int,
}

unsafe extern "C" {
    pub fn redlnx_ncnn_create_gpu_instance(driver_path: *const c_char) -> c_int;
    pub fn redlnx_ncnn_gpu_count() -> c_int;
    pub fn redlnx_ncnn_gpu_info(index: c_int, out: *mut GpuInfo) -> c_int;
    pub fn redlnx_ncnn_set_cpu_powersave(mode: c_int);

    pub fn ncnn_net_create() -> Handle;
    pub fn ncnn_net_destroy(net: Handle);
    pub fn ncnn_net_get_option(net: Handle) -> Handle;
    pub fn ncnn_net_set_vulkan_device(net: Handle, index: c_int);
    pub fn ncnn_net_load_param(net: Handle, path: *const c_char) -> c_int;
    pub fn ncnn_net_load_model(net: Handle, path: *const c_char) -> c_int;
    #[cfg(windows)]
    pub fn ncnn_net_load_param_w(net: Handle, path: *const u16) -> c_int;
    #[cfg(windows)]
    pub fn ncnn_net_load_model_w(net: Handle, path: *const u16) -> c_int;
    pub fn ncnn_option_set_use_vulkan_compute(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_use_fp16_packed(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_use_fp16_storage(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_use_fp16_arithmetic(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_use_winograd_convolution(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_use_cooperative_matrix(opt: Handle, enabled: c_int);
    pub fn ncnn_option_set_pipeline_cache(opt: Handle, cache: Handle);
    pub fn ncnn_pipelinecache_create(index: c_int) -> Handle;
    pub fn ncnn_pipelinecache_destroy(cache: Handle);
    pub fn ncnn_pipelinecache_clear(cache: Handle);
    pub fn ncnn_pipelinecache_load(cache: Handle, path: *const c_char) -> c_int;
    pub fn ncnn_pipelinecache_save(cache: Handle, path: *const c_char) -> c_int;
    #[cfg(windows)]
    pub fn ncnn_pipelinecache_load_w(cache: Handle, path: *const u16) -> c_int;
    #[cfg(windows)]
    pub fn ncnn_pipelinecache_save_w(cache: Handle, path: *const u16) -> c_int;

    pub fn ncnn_mat_create_external_3d(
        w: c_int,
        h: c_int,
        c: c_int,
        data: *mut c_void,
        allocator: Handle,
    ) -> Handle;
    pub fn ncnn_mat_create_external_1d(w: c_int, data: *mut c_void, allocator: Handle) -> Handle;
    pub fn ncnn_mat_destroy(mat: Handle);
    pub fn ncnn_mat_get_w(mat: Handle) -> c_int;
    pub fn ncnn_mat_get_h(mat: Handle) -> c_int;
    pub fn ncnn_mat_get_c(mat: Handle) -> c_int;
    pub fn ncnn_mat_get_elemsize(mat: Handle) -> usize;
    pub fn ncnn_mat_get_elempack(mat: Handle) -> c_int;
    pub fn ncnn_mat_get_channel_data(mat: Handle, channel: c_int) -> *mut c_void;
    pub fn ncnn_extractor_create(net: Handle) -> Handle;
    pub fn ncnn_extractor_destroy(extractor: Handle);
    pub fn ncnn_extractor_input(extractor: Handle, name: *const c_char, mat: Handle) -> c_int;
    pub fn ncnn_extractor_extract(
        extractor: Handle,
        name: *const c_char,
        mat: *mut Handle,
    ) -> c_int;
}
