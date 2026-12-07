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

use super::*;

fn plan(host: HostPlatform, vendor: AdapterVendor, backend: ShaderBackend) -> NrExecutionPlan {
    NrExecutionPlan::resolve(NrPlanInput {
        host,
        device: "auto".to_string(),
        priority: vec![
            "cuda".to_string(),
            "rocm".to_string(),
            "migraphx".to_string(),
            "vulkan".to_string(),
            "directml".to_string(),
            "metal".to_string(),
            "cpu".to_string(),
        ],
        runtime: NrRuntimeIdentity {
            dylib_path: Some(PathBuf::from("runtime/onnxruntime")),
            build: "fake".to_string(),
        },
        adapter: NrAdapterIdentity {
            name: "fake".to_string(),
            vendor,
            device: 1,
            backend,
            driver: "fake-driver".to_string(),
        },
        available: vec![
            NrProvider::Cuda,
            NrProvider::Rocm,
            NrProvider::MiGraphX,
            NrProvider::WebGpu,
            NrProvider::DirectMl,
            NrProvider::CoreMl,
        ],
        models: NrModelPaths {
            linear: Some(PathBuf::from("linear.onnx")),
            bayer: Some(PathBuf::from("bayer.onnx")),
        },
        ncnn: None,
    })
}

#[test]
fn explicit_gpu_policy_never_silently_appends_cpu() {
    let mut resolved = plan(
        HostPlatform::Windows,
        AdapterVendor::Nvidia,
        ShaderBackend::Dx12,
    );
    resolved.device_policy = DevicePolicy::from_setting("cuda");
    let explicit = NrExecutionPlan::resolve(NrPlanInput {
        host: resolved.host,
        device: "cuda".to_string(),
        priority: vec!["cuda".to_string(), "cpu".to_string()],
        runtime: resolved.runtime,
        adapter: resolved.adapter,
        available: vec![NrProvider::Cuda],
        models: resolved.models,
        ncnn: None,
    });
    assert_eq!(explicit.provider_labels(), ["CUDA"]);
    assert!(!explicit.cpu_fallback);
}

#[test]
fn ncnn_route_requires_exact_usable_pci_device_and_preserves_fallback() {
    let mut input = plan(
        HostPlatform::Linux,
        AdapterVendor::Amd,
        ShaderBackend::Vulkan,
    );
    let adapter = input.adapter.clone();
    let wrong = NcnnDevice {
        index: 0,
        vendor: 0x8086,
        device: 1,
        kind: 0,
        fp16_storage: true,
        cooperative_matrix: true,
    };
    let cpu = NcnnDevice {
        index: 1,
        vendor: 0x1002,
        device: 1,
        kind: 3,
        fp16_storage: true,
        cooperative_matrix: false,
    };
    let valid = NcnnDevice {
        index: 2,
        vendor: 0x1002,
        device: 1,
        kind: 1,
        fp16_storage: true,
        cooperative_matrix: false,
    };
    assert_eq!(matching_ncnn_device(&adapter, &[wrong, cpu]), None);
    assert_eq!(
        matching_ncnn_device(&adapter, &[wrong, cpu, valid]),
        Some(valid)
    );
    let no_match = NrExecutionPlan::resolve(NrPlanInput {
        host: input.host,
        device: "auto".into(),
        priority: vec!["ncnn-vulkan".into(), "vulkan".into()],
        runtime: input.runtime.clone(),
        adapter: adapter.clone(),
        available: vec![NrProvider::WebGpu],
        models: input.models.clone(),
        ncnn: None,
    });
    assert_eq!(no_match.providers, [NrProvider::WebGpu, NrProvider::Cpu]);
    input.ncnn = Some(NcnnPlan {
        device: valid,
        model_dir: "models/ncnn".into(),
        cache_dir: "cache".into(),
    });
    let resolved = NrExecutionPlan::resolve(NrPlanInput {
        host: input.host,
        device: "auto".into(),
        priority: vec!["vulkan".into()],
        runtime: input.runtime,
        adapter,
        available: vec![NrProvider::NcnnVulkan, NrProvider::WebGpu],
        models: input.models,
        ncnn: input.ncnn,
    });
    assert_eq!(
        resolved.providers,
        [NrProvider::NcnnVulkan, NrProvider::WebGpu, NrProvider::Cpu]
    );
}
