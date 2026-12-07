#include "gpu.h"
#include "cpu.h"

#if defined(__APPLE__)
// simplevk weak-imports vkGetInstanceProcAddr as a statically linked MoltenVK
// fallback. RedLnx loads MoltenVK by path instead, so the symbol is pinned to
// address zero: the fallback reads "not linked" and no binary needs a Vulkan
// library at launch.
__asm__(".globl _vkGetInstanceProcAddr\n_vkGetInstanceProcAddr = 0\n");
#endif

extern "C" {

struct RedlnxNcnnGpuInfo {
    unsigned int vendor;
    unsigned int device;
    int type;
    int fp16_storage;
    int cooperative_matrix;
};

int redlnx_ncnn_create_gpu_instance(const char* driver_path) { return ncnn::create_gpu_instance(driver_path); }
int redlnx_ncnn_gpu_count() { return ncnn::get_gpu_count(); }
int redlnx_ncnn_gpu_info(int index, RedlnxNcnnGpuInfo* out) {
    if (!out || index < 0 || index >= ncnn::get_gpu_count()) return -1;
    const auto& info = ncnn::get_gpu_info(index);
    out->vendor = info.vendor_id();
    out->device = info.device_id();
    out->type = info.type();
    out->fp16_storage = info.support_fp16_storage();
    out->cooperative_matrix = info.support_cooperative_matrix();
    return 0;
}
void redlnx_ncnn_set_cpu_powersave(int mode) { ncnn::set_cpu_powersave(mode); }

}
