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
    CpuThreadBudget, GraphOptimizationLevel, Path, PathBuf, ProviderChoice, ProviderProbe, Session,
    SessionBuildPolicy, commit_session, configure_builder, provider_downgrade_note,
    provider_is_chain_eligible, provider_is_ready, session_build_policy, test_ort_dylib,
};

/// Readiness is registration only: from file presence, the WebGPU DLLs would
/// show "Vulkan · Ready" while a core without WebGPU runs every session on
/// CUDA. The chain still offers an unprobed provider, so both verdicts are
/// asserted together.
#[test]
fn only_a_registered_provider_is_ready_and_only_a_rejected_one_leaves_the_chain() {
    let rejected = || ProviderProbe::Rejected {
        reason: "the loaded core has no such provider".to_string(),
    };
    let matrix = [
        // (assets on disk, probe verdict) -> (chain eligible, ready)
        (true, ProviderProbe::Unknown, true, false),
        (true, ProviderProbe::Registered, true, true),
        (true, rejected(), false, false),
        (false, ProviderProbe::Unknown, false, false),
        (false, rejected(), false, false),
        // Registration proves the assets are there whatever the file hunt
        // concluded: the verdict of the loaded core outranks the scan.
        (false, ProviderProbe::Registered, false, true),
    ];
    for (assets, probe, eligible, ready) in matrix {
        assert_eq!(
            provider_is_chain_eligible(assets, &probe),
            eligible,
            "chain eligibility for assets={assets} probe={probe:?}"
        );
        assert_eq!(
            provider_is_ready(&probe),
            ready,
            "readiness for assets={assets} probe={probe:?}"
        );
    }
    // A rejection carries why: "wrong flavour loaded" and "a dependency is
    // missing" are the same badge and opposite fixes.
    assert_eq!(
        rejected().reason(),
        Some("the loaded core has no such provider")
    );
    assert_eq!(ProviderProbe::Registered.state(), "registered");
}

/// A GPU provider that was tried and lost to the CPU must leave a note; a
/// session that never tried one, or that kept its accelerator, must not.
/// Without it a CPU fallback runs silently, many times slower.
#[test]
fn cpu_after_a_failed_accelerator_is_reported_and_a_clean_run_is_not() {
    let failure = vec!["CUDA: Failed to load libcublasLt.so.12".to_string()];
    let note = provider_downgrade_note("cuda", "CPU", &failure)
        .expect("a failed CUDA attempt that ends on CPU must be reported");
    assert!(
        note.contains("cuda"),
        "the note must name the request: {note}"
    );
    assert!(
        note.contains("libcublasLt.so.12"),
        "the note must carry the real cause: {note}"
    );

    assert_eq!(
        provider_downgrade_note("auto", "CUDA", &failure),
        None,
        "a session that kept an accelerator is not a downgrade"
    );
    assert_eq!(
        provider_downgrade_note("cpu", "CPU", &[]),
        None,
        "asking for the CPU and getting it is not a downgrade"
    );
}

/// The optimization level and the cached graph served in place of an online
/// build must not change the output: on a soft alpha, a fraction of a level
/// is a visible halo no downstream assertion catches.
///
/// Runs on the in-repo YuNet model (310 KB, CPU EP): small enough for the
/// default suite, a real convolutional graph with something to fuse.
#[test]
fn optimization_level_and_the_cached_graph_leave_the_output_alone_ort() {
    let Some(dylib) = test_ort_dylib() else {
        // The dylib is a build artefact, not a repo file: without it the
        // test reports a skip.
        println!(
            "SKIPPED optimization_level_and_the_cached_graph_leave_the_output_alone_ort: no ONNX Runtime dylib"
        );
        return;
    };
    super::initialize_onnxruntime(Some(&dylib)).expect("initialize ORT");
    let model = repo_root().join("models/face_detection_yunet_n_2024.onnx");
    assert!(
        model.is_file(),
        "in-repo model missing: {}",
        model.display()
    );

    let serialized = std::env::temp_dir().join(format!(
        "redlnx-opt-level-parity-{}.onnx",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&serialized);

    let input = probe_input();
    let level1 = run_probe(
        &mut build_probe_session(&model, GraphOptimizationLevel::Level1, None),
        &input,
    );
    // CPU sessions keep no cached graph on macOS: its ORT build cannot save one.
    let caches_the_graph = !cfg!(target_os = "macos");
    let level3 = run_probe(
        &mut build_probe_session(
            &model,
            GraphOptimizationLevel::Level3,
            caches_the_graph.then_some(serialized.as_path()),
        ),
        &input,
    );
    let mut comparisons = vec![("Level1 vs Level3", level1)];
    if caches_the_graph {
        assert!(
            serialized.is_file(),
            "ORT did not serialize the optimized graph to {}",
            serialized.display()
        );
        // What a cache hit does: load the stored graph with optimization off.
        let cached = run_probe(
            &mut commit_session(
                configure_builder(
                    &model,
                    "cull_face_detector",
                    ProviderChoice::Cpu,
                    probe_policy(),
                    None,
                )
                .expect("builder"),
                GraphOptimizationLevel::Disable,
                &serialized,
            )
            .expect("session from the serialized graph"),
            &input,
        );
        comparisons.push(("cached vs Level3", cached));
        let _ = std::fs::remove_file(&serialized);
    }

    // A vacuous pass (all-zero or NaN outputs would compare equal) is not
    // a pass.
    assert!(
        level3.values().any(|values| values
            .iter()
            .any(|value| value.is_finite() && value.abs() > 1e-3)),
        "the probe produced no signal to compare"
    );
    assert!(
        level3.values().flatten().all(|value| value.is_finite()),
        "non-finite output"
    );

    // Declared tolerance: 1e-4 absolute. Measured here: the cached graph
    // is bit-identical (0), and Level1 vs Level3 stays at ~1e-6 — the
    // float reassociation a fusion is allowed to cause. Two orders of
    // margin over that, so the gate fires on a real shift, not on noise.
    for (label, other) in &comparisons {
        assert_eq!(
            other.keys().collect::<Vec<_>>(),
            level3.keys().collect::<Vec<_>>(),
            "{label}: output set changed"
        );
        for (name, expected) in &level3 {
            let actual = &other[name];
            assert_eq!(actual.len(), expected.len(), "{label}: {name} length");
            let deviation = actual
                .iter()
                .zip(expected)
                .map(|(left, right)| (left - right).abs())
                .fold(0.0f32, f32::max);
            assert!(
                deviation <= 1e-4,
                "{label}: output {name} moved by {deviation}"
            );
        }
    }
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn probe_policy() -> SessionBuildPolicy {
    session_build_policy(
        "cull_face_detector",
        ProviderChoice::Cpu,
        CpuThreadBudget {
            requested: Some(2),
            pool_size: 1,
        },
    )
}

fn build_probe_session(
    model: &Path,
    level: GraphOptimizationLevel,
    serialize_to: Option<&Path>,
) -> Session {
    let builder = configure_builder(
        model,
        "cull_face_detector",
        ProviderChoice::Cpu,
        probe_policy(),
        serialize_to,
    )
    .expect("builder");
    commit_session(builder, level, model).expect("session")
}

/// Deterministic, structured input: a flat field gives a fused graph
/// nothing to disagree about.
fn probe_input() -> ndarray::Array4<f32> {
    ndarray::Array4::from_shape_fn((1, 3, 640, 640), |(_, c, y, x)| {
        let wave = ((x * 7 + y * 13 + c * 29) % 251) as f32 / 251.0;
        let ramp = (x as f32 / 640.0) * (y as f32 / 640.0);
        (wave * 160.0 + ramp * 95.0) - 128.0
    })
}

fn run_probe(
    session: &mut Session,
    input: &ndarray::Array4<f32>,
) -> std::collections::BTreeMap<String, Vec<f32>> {
    let tensor = ort::value::TensorRef::from_array_view(input).expect("input tensor");
    let outputs = session.run(ort::inputs![tensor]).expect("probe inference");
    outputs
        .iter()
        .map(|(name, value)| {
            let (_, values) = value.try_extract_tensor::<f32>().expect("f32 output");
            (name.to_string(), values.to_vec())
        })
        .collect()
}
