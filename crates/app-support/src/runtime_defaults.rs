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

//! Every ONNX Runtime download RedLnx pins, shared by build staging
//! (`crates/app/build.rs`) and the Settings installer: a runtime bump is an
//! edit of this file alone. Download each archive once and update its URL,
//! archive name, lowercase SHA256 and size together.
// Each consumer reads only its own platform's rows.
#![allow(dead_code)]

/// One pinned archive: where it is fetched, the name it is cached under, its
/// lowercase SHA256 and its size in bytes (shown before an install starts and
/// checked before the hash).
pub struct PinnedArchive {
    pub url: &'static str,
    pub archive: &'static str,
    pub sha256: &'static str,
    pub bytes: u64,
}

pub const DEFAULT_ORT_VERSION: &str = "1.31.1";

/// RedLnx-owned mirror of the exact upstream Microsoft ONNX Runtime CUDA 13 zip.
pub const WINDOWS_CUDA_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-windows-runtime/onnxruntime-win-x64-gpu_cuda13-1.31.1.zip",
    archive: "onnxruntime-win-x64-gpu_cuda13-1.31.1.zip",
    sha256: "6c64508de9c04f9d938297287e9d81fa47a2fbbb30cc04e6fac0db88f6cb68c1",
    bytes: 309_101_542,
};
/// The CUDA and cuDNN user-space DLLs the Windows CUDA provider loads: CUDA
/// 13.0 and cuDNN 9.14, the versions Microsoft builds that zip with.
pub const WINDOWS_CUDA_LIBS: [PinnedArchive; 2] = [
    PinnedArchive {
        url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2/cuda13-win-x64.zip",
        archive: "cuda13-win-x64.zip",
        sha256: "6ad15bd0c923e79b244bd756ae93e8ff73fad1eb61875cbb5da22d1d337c6d5d",
        bytes: 912_269_982,
    },
    PinnedArchive {
        url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2/cudnn9-cuda13-win-x64.zip",
        archive: "cudnn9-cuda13-win-x64.zip",
        sha256: "b8f6681b1ea295b2f99ae21d6f00101eb69105af467f7cc2a6688f22b7952997",
        bytes: 417_403_905,
    },
];
pub const WINDOWS_WEBGPU_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-windows-runtime/redlnx-onnxruntime-windows-x64-webgpu-1.31.1.zip",
    archive: "redlnx-onnxruntime-windows-x64-webgpu-1.31.1.zip",
    sha256: "1eb67098882a2144cf12bad349e69e8ab3698da9a7f0a0d800f748379ccde28c",
    bytes: 19_163_282,
};
pub const WINDOWS_DIRECTML_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-windows-runtime/redlnx-onnxruntime-windows-x64-directml-1.31.1.zip",
    archive: "redlnx-onnxruntime-windows-x64-directml-1.31.1.zip",
    sha256: "179ca7485f0bf6af7bd7899505bf1164b8bbd97f106b5c495266a805e10c71ca",
    bytes: 17_252_325,
};
/// Windows ML's provider catalog (`Microsoft.Windows.AI.MachineLearning.dll`
/// of the NuGet 2.5.96, redistributable under its licence, section 3a) and
/// that licence: the AMD MIGraphX plugin install loads it in a child process.
pub const WINDOWS_WINML_CATALOG: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-windows-runtime/redlnx-winml-catalog-windows-x64-2.5.96.zip",
    archive: "redlnx-winml-catalog-windows-x64-2.5.96.zip",
    sha256: "2b2ecb2676233640e42755d9399479b496ca2c9ccc05b81fa3f05aa93ac221ce",
    bytes: 437_301,
};
/// NVIDIA's TensorRT-RTX plugin and runtime as the PyPI wheel
/// onnxruntime-ep-nv-tensorrt-rtx-cu13 0.5.0 ships them (TensorRT-RTX 1.7),
/// with the plugin's Apache-2.0 licence and NVIDIA's SLA.
pub const WINDOWS_TENSORRT_RTX: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-windows-runtime/redlnx-tensorrt-rtx-windows-x64-1.7-ep0.5.0.zip",
    archive: "redlnx-tensorrt-rtx-windows-x64-1.7-ep0.5.0.zip",
    sha256: "f8346c94ad6c1ab01464103228fb4d328f863d7be8ec64f66a52abf2b9964e17",
    bytes: 112_755_061,
};

/// Microsoft's onnxruntime-linux-x64-gpu_cuda13-1.31.1.tgz repackaged: its
/// libraries unmodified, without headers and the TensorRT provider.
pub const LINUX_CUDA_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-cuda/redlnx-onnxruntime-linux-x64-cuda-1.31.1.tar.zst",
    archive: "redlnx-onnxruntime-linux-x64-cuda-1.31.1.tar.zst",
    sha256: "925587c9894f73e1b099dfab59be7846e45a15c2ccac6dbaf2f6045017a76b9a",
    bytes: 198_979_128,
};
/// The CUDA and cuDNN user-space libraries the Linux CUDA provider loads:
/// CUDA 13.0 and cuDNN 9.14, the versions Microsoft builds that package with.
pub const LINUX_CUDA_LIBS: [PinnedArchive; 2] = [
    PinnedArchive {
        url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-cuda/redlnx-cuda13-linux-x64.tar.zst",
        archive: "redlnx-cuda13-linux-x64.tar.zst",
        sha256: "2e124f165f2e7de903b207fa2e2548171c4855fb886686c93b6231a377746c56",
        bytes: 670_798_696,
    },
    PinnedArchive {
        url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-cuda/redlnx-cudnn9-cuda13-linux-x64.tar.zst",
        archive: "redlnx-cudnn9-cuda13-linux-x64.tar.zst",
        sha256: "25e0abb1317d82fb098bdc42ea24629fdc8458b3faed70cb191ba017e7410702",
        bytes: 324_539_705,
    },
];
/// The sonames of those libraries the Linux CUDA flavour must carry: they
/// follow the CUDA major of the pinned bundles.
pub const LINUX_CUDA_SONAMES: [&str; 5] = [
    "libcublasLt.so.13",
    "libcublas.so.13",
    "libcurand.so.10",
    "libcudart.so.13",
    "libcudnn.so.9",
];
/// The MIGraphX and WebGPU core for AMD GPUs, AMD's ROCm 7.1.1 libraries
/// beside it (RUNPATH=$ORIGIN): no ROCm needed on the machine. glibc 2.28.
pub const LINUX_MIGRAPHX_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-runtime/redlnx-onnxruntime-linux-x64-migraphx-1.31.1-rocm7.1.1-bundled.tar.zst",
    archive: "redlnx-onnxruntime-linux-x64-migraphx-1.31.1-rocm7.1.1-bundled.tar.zst",
    sha256: "6ea690136247d8aaa37238793ae98db3b921a9ecb73dcf93e5370c1bb494dcb4",
    bytes: 544_075_264,
};
/// Built on glibc 2.28, so it loads on every current distribution.
pub const LINUX_WEBGPU_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-runtime/redlnx-onnxruntime-linux-x64-webgpu-1.31.1-glibc2.28.tar.zst",
    archive: "redlnx-onnxruntime-linux-x64-webgpu-1.31.1-glibc2.28.tar.zst",
    sha256: "5ccc2d2cd3f81060762874337b40e739a4f5c6d65a9c55927891cc77528fc983",
    bytes: 13_117_010,
};

/// The same core for arm64, on the same glibc.
pub const LINUX_AARCH64_WEBGPU_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-linux-arm64-runtime/redlnx-onnxruntime-linux-aarch64-webgpu-1.31.1-glibc2.28.tar.zst",
    archive: "redlnx-onnxruntime-linux-aarch64-webgpu-1.31.1-glibc2.28.tar.zst",
    sha256: "e400d2c9ba225cdc1997a084ac70038c5a7fa379ecf15fd0637df8dd85710912",
    bytes: 15_532_895,
};

/// Microsoft's ONNX Runtime NuGet package (nuget.org keeps each version
/// immutable), and the macOS arm64 core inside it: CoreML and WebGPU compiled
/// in, minimum macOS 14.0.
pub const MACOS_ORT: PinnedArchive = PinnedArchive {
    url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.31.1/microsoft.ml.onnxruntime.1.31.1.nupkg",
    archive: "microsoft.ml.onnxruntime.1.31.1.nupkg",
    sha256: "6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a",
    bytes: 159_626_394,
};
pub const MACOS_ORT_DYLIB: &str = "runtimes/osx-arm64/native/libonnxruntime.dylib";
/// The Intel Mac core, which that package does not hold: the same providers
/// and minimum macOS, in the package's layout.
pub const MACOS_X64_ORT: PinnedArchive = PinnedArchive {
    url: "https://github.com/RedLnx-deps/redlnx-runtime-deps/releases/download/v2-macos-intel-runtime/redlnx-onnxruntime-macos-x64-webgpu-1.31.1.zip",
    archive: "redlnx-onnxruntime-macos-x64-webgpu-1.31.1.zip",
    sha256: "4d153a7fe731cfdad81a1a6f7cb3609e11c7bce6baf650143cd9fe6657b411dc",
    bytes: 13_120_432,
};
pub const MACOS_X64_ORT_DYLIB: &str = "runtimes/osx-x64/native/libonnxruntime.dylib";
