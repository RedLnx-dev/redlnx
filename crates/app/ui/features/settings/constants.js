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

//! Settings feature: static defaults and engine constants. Pure data: no DOM,
//! no app state, no imports.

export const DEFAULT_SETTINGS = {
  device: 'auto',
  enginePriority: ['cuda', 'ncnn-vulkan', 'rocm', 'migraphx', 'vulkan', 'directml', 'metal', 'cpu'],
  batchSize: 32,
  workers: 0,
  hddSafe: false,
  memoryPercent: 80,
  theme: 'carbon',
  appIcon: 'dark',
  language: 'en',
  mediaWatcherEnabled: true,
  suppressedMediaDevices: [],
  a11yContrastHigh: false,
  a11yUiScale: 100,
  a11yColorblind: false,
  aiDenoiseModel: 'tree_net',
  subjectModel: 'auto',
  embeddingModel: 'siglip',
  faceModel: 'r50',
  collateralPlacement: 'beside-photos',
  trashMovedOriginals: false,
  secureTransfers: false,
  indexGps: true,
  allowOnlineMaps: false,
  exportIdentityMetadata: false,
  proxyUrl: '',
  proxyUsername: '',
  proxyPassword: ''
};

export const ENGINE_DEFINITIONS = {
  cuda: {
    provider: 'CUDA',
    title: 'NVIDIA GPU',
    description: 'Fastest path for NVIDIA workstations. Uses RedLnx-tested CUDA/cuDNN files from app storage, not random system DLLs.'
  },
  rocm: {
    provider: 'ROCm',
    title: 'AMD ROCm GPU',
    description: 'Linux AMD acceleration through ONNX Runtime ROCm. Best option when the local ROCm runtime and provider library are installed.'
  },
  migraphx: {
    provider: 'MIGraphX',
    title: 'AMD MIGraphX GPU',
    description: 'Alternative Linux AMD path backed by ROCm/MIGraphX. RedLnx tries it after ROCm when available.'
  },
  'ncnn-vulkan': {
    provider: 'ncnn-Vulkan',
    title: 'ncnn Vulkan GPU',
    description: 'Sensor AI denoise on a matching AMD, Intel or Apple GPU. Other AI models use the default ONNX engine order.'
  },
  vulkan: {
    provider: 'Vulkan',
    title: 'Vulkan GPU (universal)',
    description: 'Cross-vendor GPU path via ONNX Runtime WebGPU and the Dawn Vulkan backend. On Windows it is the recommended fallback for AMD Radeon, Intel iGPU/Arc, and older NVIDIA GPUs where DirectML is unstable or slow. On Linux it is the option of choice when CUDA/ROCm are not installed.'
  },
  directml: {
    provider: 'DirectML',
    title: 'Windows DirectML',
    description: 'DirectX 12 GPU path on Windows. Works on most modern AMD/Intel/NVIDIA cards but training can be unstable on Radeon and some integrated GPUs; switch to Vulkan in that case.'
  },
  metal: {
    provider: 'CoreML',
    title: 'Apple Neural/GPU',
    description: 'Apple acceleration path for macOS. RedLnx falls back to CPU if CoreML is not available.'
  },
  cpu: {
    provider: 'CPU',
    title: 'CPU Safety Net',
    description: 'Reliable fallback for every machine. It is slower, but keeps processing available when accelerators are unavailable.'
  }
};

// A theme id, stored as `<id>` for its dark variant and `<id>-light` for the light one.
export const SUPPORTED_THEMES = new Set([
  'carbon', 'darkroom', 'ember', 'sage', 'neotokyo', 'cyberlemon', 'rosepine', 'gruvbox', 'mono', 'boringgrey', 'custom'
]);
export const LEGACY_THEME_MAP = {
  dark: 'carbon',
  light: 'carbon-light',
  default: 'carbon',
  paper: 'carbon-light',
  mist: 'darkroom-light',
  black: 'mono-light',
  white: 'mono',
  fatpuccino: 'carbon'
};
