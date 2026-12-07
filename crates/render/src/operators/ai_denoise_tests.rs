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

use super::{
    ExternalDenoiseBackend, ExternalDenoiseError, NrExecutionPlan, apply_with_strength,
    install_external_backend, resolve_external_failure,
};
use crate::denoise_plane::DenoisePlaneStore;
use crate::nr_execution::{
    DevicePolicy, HostPlatform, NrAdapterIdentity, NrModelPaths, NrProvider, NrRuntimeIdentity,
    NrVariantPolicy,
};
use crate::pipeline::LinearImage;
use std::sync::Arc;

#[test]
fn gpu_failure_and_cancellation_are_loud_pipeline_errors() {
    let backend = resolve_external_failure(ExternalDenoiseError::BackendFailed(
        "exit status 2".to_string(),
    ));
    assert!(backend.to_string().contains("backend failed"));

    let cancelled = resolve_external_failure(ExternalDenoiseError::Cancelled);
    assert!(cancelled.to_string().contains("cancelled"));
}

fn synthetic_frame(width: usize, height: usize) -> redlnx_core::RawLinearFrame {
    use redlnx_core::RawLinearFrame;
    RawLinearFrame::new_synthetic_for_test(
        width,
        height,
        vec![0.25; width * height * 3],
        [
            [0.9, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.8, 0.0],
        ],
        [1.0; 4],
        "Synthetic",
    )
}

struct FixedBackend;

impl ExternalDenoiseBackend for FixedBackend {
    fn denoise(
        &self,
        image: &mut LinearImage,
        _cam_to_xyz: [[f32; 4]; 3],
    ) -> Result<(), ExternalDenoiseError> {
        image.pixels.fill([0.5, 0.4, 0.3]);
        Ok(())
    }

    fn tiling(&self) -> (usize, usize) {
        (1024, 96)
    }
}

fn plan_with_real_model() -> NrExecutionPlan {
    let model =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/raw_denoiser.onnx");
    NrExecutionPlan {
        host: HostPlatform::current(),
        device_policy: DevicePolicy::Auto,
        settings_priority: Vec::new(),
        runtime: NrRuntimeIdentity {
            dylib_path: None,
            build: "test".to_string(),
        },
        adapter: NrAdapterIdentity::unavailable(),
        models: NrModelPaths {
            linear: Some(model),
            bayer: None,
        },
        ncnn: None,
        providers: vec![NrProvider::Cpu],
        cpu_fallback: true,
        variant: NrVariantPolicy::Auto,
        tile: 1024,
        overlap: 96,
    }
}

#[test]
fn fresh_inference_defers_the_collateral_write_and_keeps_the_raw_plane() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = DenoisePlaneStore::at(dir.path().join("plane.collateral"));
    let _backend = install_external_backend(Arc::new(FixedBackend)).expect("backend slot");
    let mut image = LinearImage {
        width: 32,
        height: 24,
        pixels: vec![[0.1, 0.2, 0.3]; 32 * 24],
    };
    let frame = synthetic_frame(32, 24);

    let telemetry = apply_with_strength(
        &mut image,
        &frame,
        1.0,
        Some(&store),
        Some(&plan_with_real_model()),
        &|| false,
    )
    .expect("fresh inference");

    assert_eq!(telemetry.provider, "external-worker");
    // The freshly inferred plane is authoritative in memory: the frame is
    // delivered before any encode/decode/write, and the pixels are the raw
    // inference output — not a codec round-trip.
    assert!(image.pixels[0] == [0.5, 0.4, 0.3]);
    assert!(
        !store.path().exists(),
        "collateral must not block the frame"
    );
    // The memory cache serves the next render of this tier without ONNX.
    let mut again = LinearImage {
        width: 32,
        height: 24,
        pixels: vec![[0.1, 0.2, 0.3]; 32 * 24],
    };
    let reused = apply_with_strength(
        &mut again,
        &frame,
        1.0,
        Some(&store),
        Some(&plan_with_real_model()),
        &|| false,
    )
    .expect("memory reuse");
    assert_eq!(reused.provider, "not-run");
    assert!(reused.plane_reused);
    assert_eq!(again.pixels[0], [0.5, 0.4, 0.3]);

    let pending = telemetry.pending_collateral.expect("deferred plane");
    pending.persist().expect("persist after frame delivery");
    let reopened = DenoisePlaneStore::at(store.path().to_path_buf());
    let guide = LinearImage {
        width: 32,
        height: 24,
        pixels: vec![[0.1, 0.2, 0.3]; 32 * 24],
    };
    let expected = crate::denoise_plane::read_plane(reopened.path(), pending.key(), Some(&guide))
        .expect("read codec representation")
        .expect("matching representation");
    let mut from_disk = guide;
    let reused = apply_with_strength(
        &mut from_disk,
        &frame,
        1.0,
        Some(&reopened),
        Some(&plan_with_real_model()),
        &|| false,
    )
    .expect("disk reuse");
    assert_eq!(reused.provider, "not-run");
    assert!(reused.plane_reused);
    assert!(reopened.outcome().unwrap().reused);
    assert_eq!(from_disk.pixels, expected.pixels);
}
