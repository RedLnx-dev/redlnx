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

//! What the System Check offers a machine: the ONNX engine for its system and GPU, the
//! space the models get there, and per feature family the model that fits.
//! Pure over the machine's figures; the needs are `resource_budget::need`'s.

use crate::resource_budget::DEFAULT_PERCENT;
use crate::resource_budget::need::{self, Engine as Column};

const GIB: u64 = 1 << 30;
/// The render's resident device memory at 45 MP (`ResidentSlot`, NR), at
/// most its half of the device quota.
const RESIDENT_RENDER: u64 = 5 * GIB / 2;
/// The app's base at startup plus the resident render, where the GPU's memory
/// is the host's.
const SHARED_BASE: u64 = 5 * GIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    MacOs,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Other,
}

impl Vendor {
    pub fn from_pci(vendor: u32) -> Self {
        match vendor {
            0x10de => Vendor::Nvidia,
            0x1002 => Vendor::Amd,
            0x8086 => Vendor::Intel,
            0x106b => Vendor::Apple,
            _ => Vendor::Other,
        }
    }
}

/// The lowest compute capability of the NVIDIA generation a PCI device id
/// belongs to, known before any CUDA is on the machine. Ids grow with the
/// generation: Kepler up to 0x12ff, Maxwell 0x1340-0x17ff, Pascal 0x15f0-0x15ff
/// (GP100) and 0x1b00-0x1d80, Volta 0x1d81-0x1dff, Turing 0x1e00-0x1fff and
/// TU116 0x21xx, Ampere from 0x2000 (GA100 0x20xx, GA102 0x22xx on) with
/// everything after it (Ada 0x26xx-0x28xx, Blackwell 0x2bxx). Only the 7.5
/// and 8.0 cuts are decided on it.
pub fn nvidia_compute_capability(device: u32) -> (u32, u32) {
    match device {
        0x2000..=0x20ff | 0x2200.. => (8, 0),
        0x1e00.. => (7, 5),
        0x1d81..=0x1dff => (7, 0),
        0x15f0..=0x15ff => (6, 0),
        0x1b00..=0x1d80 => (6, 1),
        0x1340..=0x17ff => (5, 0),
        _ => (3, 0),
    }
}

/// The NVIDIA driver branch (580 for 580.65.06) in the adapter's driver
/// string. Vulkan reports the version as is ("NVIDIA 610.88"); DX12 in the
/// Windows form 32.0.16.1088, whose last five digits are branch and release.
pub fn nvidia_driver_branch(driver: &str) -> Option<u32> {
    let fields: Vec<u32> = driver
        .split_whitespace()
        .last()?
        .split('.')
        .map(|field| field.parse().ok())
        .collect::<Option<_>>()?;
    match fields[..] {
        [_, _, build, revision] => Some(build % 10 * 100 + revision / 100),
        [branch, ..] => Some(branch),
        [] => None,
    }
}

/// Whether an AMD PCI device id is RDNA 3 or later (pci.ids): Navi 3x
/// (0x73f0, 0x7440-0x749f), Navi 4x (0x7550-0x759f), and the Phoenix,
/// Hawk Point, Strix, Strix Halo and Krackan APUs. Navi 24 (0x7420-0x743f),
/// Vega and older APUs are not.
pub fn amd_rdna3_or_later(device: u32) -> bool {
    matches!(
        device,
        0x73f0
            | 0x7440..=0x749f
            | 0x7550..=0x759f
            | 0x15bf
            | 0x15c8
            | 0x164f
            | 0x1900
            | 0x1901
            | 0x150e
            | 0x1586
            | 0x1114
            | 0x1902
    )
}

/// CUDA 13's driver floor, the R580 branch (CUDA 13.0 release notes).
pub const CUDA_MIN_DRIVER_BRANCH: u32 = 580;

#[derive(Clone, Copy, Debug)]
pub struct Gpu {
    pub vendor: Vendor,
    /// NVIDIA only.
    pub compute_capability: Option<(u32, u32)>,
    /// NVIDIA only: [`nvidia_driver_branch`] of the adapter's driver; `None`
    /// where CUDA's driver library does not load or no CUDA runtime is built
    /// for the system.
    pub nvidia_driver: Option<u32>,
    /// AMD only: [`amd_rdna3_or_later`] of the PCI device id.
    pub amd_rdna3: bool,
    /// AMD on Linux: ROCm's compute device opens for this user, which
    /// MIGraphX computes through. A Flatpak sandbox does not expose it, and a
    /// user outside its group is refused; arm64 has no MIGraphX runtime.
    pub rocm_device: bool,
    /// Device memory; ignored when `unified`.
    pub vram: u64,
    /// The GPU's memory is the host's: Apple silicon, integrated graphics.
    pub unified: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Machine {
    pub os: Os,
    /// `None`: no GPU the render can use.
    pub gpu: Option<Gpu>,
    pub ram: u64,
}

/// Named as the saved engine order names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub enum Engine {
    #[serde(rename = "cuda")]
    Cuda,
    #[serde(rename = "directml")]
    DirectMl,
    #[serde(rename = "vulkan")]
    WebGpu,
    #[serde(rename = "metal")]
    CoreMl,
    #[serde(rename = "cpu")]
    Cpu,
}

impl Engine {
    pub fn id(self) -> &'static str {
        match self {
            Engine::Cuda => "cuda",
            Engine::DirectMl => "directml",
            Engine::WebGpu => "vulkan",
            Engine::CoreMl => "metal",
            Engine::Cpu => "cpu",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "cuda" => Engine::Cuda,
            "directml" => Engine::DirectMl,
            "vulkan" => Engine::WebGpu,
            "metal" => Engine::CoreMl,
            "cpu" => Engine::Cpu,
            _ => return None,
        })
    }
}

/// CUDA from compute capability 7.5, the oldest the shipped cuDNN 9 lists, on
/// a driver CUDA 13 runs on: a driver it cannot read is not one. Other NVIDIA
/// cards, AMD and Intel take DirectML on Windows and WebGPU on Linux. macOS
/// keeps CoreML for the NR and WebGPU on Metal for the rest.
pub fn engine(machine: &Machine) -> Engine {
    let Some(gpu) = machine.gpu else {
        return Engine::Cpu;
    };
    let cuda = gpu.vendor == Vendor::Nvidia
        && gpu.compute_capability.is_some_and(|cc| cc >= (7, 5))
        && gpu
            .nvidia_driver
            .is_some_and(|branch| branch >= CUDA_MIN_DRIVER_BRANCH);
    match machine.os {
        Os::MacOs => Engine::CoreMl,
        Os::Windows | Os::Linux if cuda => Engine::Cuda,
        Os::Windows => Engine::DirectMl,
        Os::Linux => Engine::WebGpu,
    }
}

/// The driver branch that moves this machine to CUDA, where only its NVIDIA
/// driver keeps it from CUDA: a card from compute capability 7.5 on a driver
/// older than [`CUDA_MIN_DRIVER_BRANCH`].
pub fn cuda_driver_update(machine: &Machine) -> Option<u32> {
    machine
        .gpu
        .filter(|gpu| {
            machine.os != Os::MacOs
                && gpu.vendor == Vendor::Nvidia
                && gpu.compute_capability.is_some_and(|cc| cc >= (7, 5))
                && gpu
                    .nvidia_driver
                    .is_some_and(|branch| branch < CUDA_MIN_DRIVER_BRANCH)
        })
        .map(|_| CUDA_MIN_DRIVER_BRANCH)
}

/// TensorRT for RTX beside CUDA: its plugin runs on Ampere (RTX 30) and
/// later, and RedLnx ships it for Windows.
pub fn tensorrt_rtx(machine: &Machine) -> bool {
    machine.os == Os::Windows
        && engine(machine) == Engine::Cuda
        && machine
            .gpu
            .and_then(|gpu| gpu.compute_capability)
            .is_some_and(|cc| cc >= (8, 0))
}

/// MIGraphX in front of the generic engine on an AMD GPU of RDNA 3 or later:
/// on Linux the core built with it, ahead of WebGPU, where ROCm's compute
/// device opens; on Windows AMD's plugin from Windows ML, ahead of DirectML.
/// ROCm lists Radeons from RDNA 3 on Linux, and Windows ML's plugin refuses
/// older cards at install.
pub fn migraphx(machine: &Machine) -> bool {
    matches!(machine.os, Os::Linux | Os::Windows)
        && matches!(engine(machine), Engine::WebGpu | Engine::DirectMl)
        && machine.gpu.is_some_and(|gpu| {
            gpu.vendor == Vendor::Amd
                && gpu.amd_rdna3
                && (machine.os == Os::Windows || gpu.rocm_device)
        })
}

fn share(bytes: u64) -> u64 {
    bytes / 100 * u64::from(DEFAULT_PERCENT)
}

/// The memory one model may take on `engine`: the share of the device less
/// the resident render, or of the RAM less the app where the two are one.
pub fn model_space(machine: &Machine, engine: Engine) -> u64 {
    match machine.gpu {
        Some(gpu) if engine != Engine::Cpu && !gpu.unified => {
            let quota = share(gpu.vram);
            quota - RESIDENT_RENDER.min(quota / 2)
        }
        Some(_) if engine != Engine::Cpu => share(machine.ram).saturating_sub(SHARED_BASE),
        _ => share(machine.ram).saturating_sub(RESIDENT_RENDER),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Subject,
    Hair,
    /// The Subject's edge at the photo's own size, behind the hair matting.
    SubjectEdge,
    Click,
    Sky,
    Depth,
    Faces,
    Upright,
    Denoise,
    /// The sky's edge and the crowns near it, matted behind the sky's model.
    /// Last: where it is left out, every family before it keeps its index.
    SkyEdge,
}

struct Candidate {
    id: &'static str,
    file: &'static str,
    /// The graph ORT's WebGPU provider runs instead of `file`.
    webgpu_file: Option<&'static str>,
    /// Offered without a GPU, weighed by its CPU arena.
    cpu: bool,
}

const fn model(id: &'static str, file: &'static str, cpu: bool) -> Candidate {
    Candidate {
        id,
        file,
        webgpu_file: None,
        cpu,
    }
}

/// Per family, the candidates best first; the first that fits is offered,
/// every one that fits for the NR and the face models, which are not
/// alternatives.
const FAMILIES: &[(Family, &[Candidate])] = &[
    (
        Family::Subject,
        &[
            Candidate {
                id: "birefnet-general",
                file: "birefnet-general-fp16.onnx",
                webgpu_file: Some("birefnet-general-fp16-webgpu.onnx"),
                cpu: false,
            },
            // Lite at 512 draws the subject twice, on the frame and on its box:
            // on the CPU it beats lite at 1024 in time and takes a seventh of
            // its RAM. Not measured on CUDA or DirectML, so not offered there.
            model("birefnet-lite-512", "birefnet-lite-512-fp32.onnx", true),
            model("birefnet-lite", "birefnet_lite_fp16.onnx", true),
            model(
                "birefnet-dynamic-512",
                "birefnet-dynamic-512-fp16.onnx",
                false,
            ),
            // People only: RVM does not take animals.
            model("rvm", "rvm_mobilenetv3_fp32.onnx", true),
        ],
    ),
    (
        Family::Hair,
        &[
            Candidate {
                id: "birefnet-matting",
                file: "birefnet-matting-fp16.onnx",
                webgpu_file: Some("birefnet-matting-fp16-gather.onnx"),
                cpu: false,
            },
            // The subject's edge matted on its band where the matting does
            // not fit: 4.5 s a 2048 px subject on a Radeon 780M; 9-11 s on
            // its CPU, so not offered there.
            model("vitmatte-small", "vitmatte-small-512-fp32.onnx", false),
        ],
    ),
    (
        Family::SubjectEdge,
        &[model(
            "birefnet-hr-matting",
            "birefnet-hr-matting-1024-fp16.onnx",
            false,
        )],
    ),
    (
        Family::Click,
        &[
            model("zim-vitb", "zim-vitb-encoder-fp16-f16out.onnx", false),
            model("efficient-sam", "efficient-sam-ti-2025apr.onnx", true),
        ],
    ),
    (
        Family::Sky,
        &[model(
            "upernet-sky",
            "upernet_convnext_large_landscape_768_v2_fp16.onnx",
            false,
        )],
    ),
    (
        Family::Depth,
        &[model(
            "depth-anything-v2-small",
            "depth-anything-v2-small-fp16.onnx",
            true,
        )],
    ),
    (
        Family::Faces,
        &[
            model("face-parts-resnet18", "parsing_resnet18_gpu.onnx", true),
            // The people index's recognizer; the CPU runs the bundled SFace.
            model("arcface-r50", "w600k_r50_fp16.onnx", false),
        ],
    ),
    (
        Family::Upright,
        &[model(
            "geocalib",
            "geocalib-perspective-field-pinhole.onnx",
            true,
        )],
    ),
    (
        Family::Denoise,
        &[
            model("treenet", "treenet-bayer.onnx", false),
            model("ansel", "ansel-large-fp16.onnx", false),
            model("rawnind", "raw_denoiser.onnx", false),
        ],
    ),
    (
        Family::SkyEdge,
        &[model("vitmatte-base", "vitmatte-base-fp32.onnx", false)],
    ),
];

impl Candidate {
    /// What it takes on `engine`; `None` where it does not run there.
    fn need(&self, engine: Engine) -> Option<u64> {
        match engine {
            Engine::Cuda => need::model_peak(self.file, Column::Cuda),
            Engine::DirectMl => need::model_peak(self.file, Column::DirectMl),
            // A Mac runs the models on WebGPU over Metal and the NR on CoreML,
            // unmeasured there: WebGPU's figures weigh them.
            Engine::WebGpu | Engine::CoreMl => {
                need::model_peak(self.webgpu_file.unwrap_or(self.file), Column::WebGpu)
            }
            Engine::Cpu => self.cpu.then(|| need::model_cpu_named(self.file)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyOffer {
    pub family: Family,
    /// Offered model ids, best first; empty when nothing fits.
    pub models: Vec<&'static str>,
    /// With nothing offered, the least any candidate takes on this engine;
    /// `None` when none runs on it.
    pub need: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub engine: Engine,
    /// TensorRT-RTX is offered beside the engine ([`tensorrt_rtx`]).
    pub tensorrt_rtx: bool,
    /// MIGraphX is offered ahead of the engine ([`migraphx`]).
    pub migraphx: bool,
    /// The NVIDIA driver branch that would move the machine to CUDA
    /// ([`cuda_driver_update`]).
    pub cuda_driver: Option<u32>,
    pub space: u64,
    pub families: Vec<FamilyOffer>,
}

impl Offer {
    pub fn model_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.families
            .iter()
            .flat_map(|family| family.models.iter().copied())
    }
}

/// `file` is a model the System Check weighs for the CPU.
pub fn runs_on_cpu(file: &str) -> bool {
    FAMILIES
        .iter()
        .flat_map(|(_, candidates)| candidates.iter())
        .any(|candidate| candidate.cpu && candidate.file == file)
}

/// The graph files of model `id`: its own and the one WebGPU runs instead.
pub fn model_files(id: &str) -> Vec<&'static str> {
    FAMILIES
        .iter()
        .flat_map(|(_, candidates)| candidates.iter())
        .filter(|candidate| candidate.id == id)
        .flat_map(|candidate| std::iter::once(candidate.file).chain(candidate.webgpu_file))
        .collect()
}

/// The models only a dedicated card is offered, where the GPU computes in the
/// host's memory through WebGPU: there BiRefNet lite at 512 and ViTMatte-S
/// draw the subject, its edge and the people by the sky, measured on a
/// Radeon 780M with 16 GB of RAM. There General took 5.4 s and
/// 7.9 GB, the hair matting 4.1 s and 6.0 GB, filling the carve-out and the
/// GTT without the render; the HR matting runs only beside the hair matting.
/// UperNet's sky hung that GPU (amdgpu ring timeout, device lost, process
/// stuck).
const DEDICATED_ONLY: [&str; 4] = [
    "birefnet-general",
    "birefnet-matting",
    "birefnet-hr-matting",
    "upernet-sky",
];

/// A model is offered when its need on `engine` fits [`model_space`]; the
/// admission runs one large model at a time, so models are not summed. The
/// sky's edge matte is listed only where it is offered beside the sky's
/// model, and not on CoreML, where it is not measured. An integrated GPU on
/// WebGPU is offered none of [`DEDICATED_ONLY`], and lists no subject edge at
/// the photo's size.
pub fn offer(machine: &Machine, engine: Engine) -> Offer {
    let space = model_space(machine, engine);
    let integrated = engine == Engine::WebGpu && machine.gpu.is_some_and(|gpu| gpu.unified);
    let mut families: Vec<FamilyOffer> = FAMILIES
        .iter()
        .map(|(family, candidates)| {
            let fits = candidates
                .iter()
                .filter(|candidate| !(integrated && DEDICATED_ONLY.contains(&candidate.id)))
                .filter(|candidate| candidate.need(engine).is_some_and(|need| need <= space));
            let models: Vec<&'static str> = if matches!(*family, Family::Denoise | Family::Faces) {
                fits.map(|candidate| candidate.id).collect()
            } else {
                fits.take(1).map(|candidate| candidate.id).collect()
            };
            FamilyOffer {
                family: *family,
                need: models
                    .is_empty()
                    .then(|| candidates.iter().filter_map(|c| c.need(engine)).min())
                    .flatten(),
                models,
            }
        })
        .collect();
    let sky = families
        .iter()
        .any(|family| family.family == Family::Sky && !family.models.is_empty());
    families.retain(|family| match family.family {
        Family::SkyEdge => sky && engine != Engine::CoreMl && !family.models.is_empty(),
        Family::SubjectEdge => !integrated,
        _ => true,
    });
    Offer {
        engine,
        tensorrt_rtx: engine == Engine::Cuda && tensorrt_rtx(machine),
        migraphx: engine == self::engine(machine) && migraphx(machine),
        cuda_driver: cuda_driver_update(machine),
        space,
        families,
    }
}

#[cfg(test)]
#[path = "hardware_offer_tests.rs"]
mod tests;
