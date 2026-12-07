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

fn native_decimal() -> String {
    unsafe {
        std::ffi::CStr::from_ptr((*libc::localeconv()).decimal_point)
            .to_str()
            .unwrap()
            .to_owned()
    }
}

fn session_for(model: &std::path::Path, provider: super::ProviderChoice) -> ort::session::Session {
    let policy = super::session_build_policy(
        "numeric_locale_regression",
        provider,
        super::CpuThreadBudget::SINGLE,
    );
    let builder =
        super::configure_builder(model, "numeric_locale_regression", provider, policy, None)
            .unwrap();
    let builder = if matches!(provider, super::ProviderChoice::Vulkan) {
        builder.with_disable_cpu_fallback().unwrap()
    } else {
        builder
    };
    super::commit_session(
        builder,
        ort::session::builder::GraphOptimizationLevel::Level3,
        model,
    )
    .unwrap()
}
#[test]
#[ignore = "requires the Italian system locale, managed WebGPU runtime and shipped RawNIND model"]
fn numeric_locale_webgpu_rawnind_italian_regression() {
    use ort::value::TensorRef;

    let _italian = crate::numeric_locale::NumericLocale::enter(c"it_IT.UTF-8").unwrap();
    assert_eq!(native_decimal(), ",");
    let dylib = crate::resolve_managed_onnxruntime().unwrap();
    super::initialize_onnxruntime(Some(&dylib)).unwrap();
    let model =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/raw_denoiser.onnx");
    let input = (0..3 * 64 * 64)
        .map(|index| 0.1 + (index % 251) as f32 / 1000.0)
        .collect::<Vec<_>>();
    let run = |session: &mut ort::session::Session| {
        let tensor = TensorRef::from_array_view(([1, 3, 64, 64], input.as_slice()))?;
        let outputs = session.run(ort::inputs![tensor])?;
        Ok::<_, ort::Error>(outputs[0].try_extract_tensor::<f32>()?.1.to_vec())
    };
    let gpu = session_for(&model, super::ProviderChoice::Vulkan);
    let mut session =
        super::InferenceSession::new(gpu, &model, "numeric_locale_regression", "Vulkan", false);
    let actual = session.run("Italian RawNIND", run).unwrap();
    assert_eq!(session.provider(), "Vulkan");
    println!("WebGPU runtime: {}", dylib.display());
    for entry in std::fs::read_dir("/proc/self/fdinfo").unwrap().flatten() {
        if let Ok(info) = std::fs::read_to_string(entry.path())
            && info.contains("drm-driver:")
        {
            for line in info
                .lines()
                .filter(|line| line.starts_with("drm-driver:") || line.starts_with("drm-memory-"))
            {
                println!("{line}");
            }
        }
    }
    assert_eq!(native_decimal(), ",");
    let repeated = session.run("warm Italian RawNIND", run).unwrap();
    assert_eq!(actual, repeated);
    let mut cpu = session_for(&model, super::ProviderChoice::Cpu);
    let reference = run(&mut cpu).unwrap();
    assert_eq!(actual.len(), reference.len());
    assert!(
        actual
            .iter()
            .chain(reference.iter())
            .all(|value| value.is_finite())
    );
    let error: f64 = actual
        .iter()
        .zip(&reference)
        .map(|(a, b)| (*a as f64 - *b as f64).powi(2))
        .sum();
    let energy: f64 = reference.iter().map(|v| (*v as f64).powi(2)).sum();
    let relative_rms = (error / energy).sqrt();
    println!("RawNIND Vulkan vs CPU: relative_rms={relative_rms}");
    assert!(relative_rms < 1e-5, "relative RMS: {relative_rms}");
}
