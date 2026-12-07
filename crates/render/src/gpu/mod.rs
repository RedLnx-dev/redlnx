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

// SPDX-License-Identifier: AGPL-3.0-only
//
// GPU acceleration of the render, powered by wgpu compute (WGSL) and gated
// behind the `gpu` cargo feature. When the feature is on but the runtime
// adapter init fails (no DX12 / Vulkan / Metal, or a headless host),
// `context::try_init` returns `None` and every caller keeps the CPU path.
//
// The work is in `spatial`: the ported spatial operators and the chain
// residency that runs a contiguous group of them on one upload. Both the
// preview and the export drive it; `export_admission` is what keeps the
// export's many workers from putting more images on the one device than it
// holds. `pixel_ops` is a single-dispatch scalar kernel kept for the macOS
// colour check binary, not part of either render path.
//
// Pixel buffers are padded to vec4<f32> for alignment.

pub mod context;
mod device_budget;
pub mod export_admission;
pub mod memory;
pub mod pixel_ops;
pub mod probe;
pub mod spatial;

pub use context::GpuContext;
pub use pixel_ops::{PixelOpsParams, run_pixel_passes};
