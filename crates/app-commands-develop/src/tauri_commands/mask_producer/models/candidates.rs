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

use super::auto::AutoMaskPlan;
use redlnx_ml::MattingSegmenter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AutoKind {
    Quality,
    Coarse,
}

#[derive(Clone, Debug)]
pub(in super::super) struct AutoCandidate {
    pub(super) kind: AutoKind,
    pub(in super::super) coarse: Option<std::path::PathBuf>,
    pub(in super::super) refinement: Option<std::path::PathBuf>,
    pub(super) sigmoid: bool,
    pub(super) provider: String,
}

/// `chain` is the session fallback chain for the requested device. CPU is
/// offered only when that chain ends on CPU: an explicitly selected GPU never
/// falls back to a CPU plan.
///
/// Auto never plans the light tier: RVM and MODNet see only people, so a dog
/// or an object would come out as an empty mask.
pub(in super::super) fn auto_candidates(
    chain: &[String],
    general: Option<std::path::PathBuf>,
    lite: Option<std::path::PathBuf>,
    quality: Option<redlnx_app::runtime_setup::ResolvedMatting>,
) -> Vec<AutoCandidate> {
    let providers: Vec<&String> = chain.iter().filter(|p| *p != "CPU").collect();
    let cpu_floor = chain.iter().any(|p| p == "CPU");
    let coarse_paths: Vec<_> = general.into_iter().chain(lite).collect();
    let mut candidates = Vec::new();
    // Tier outranks provider, while within a tier the user provider order wins.
    if let Some(quality) = quality {
        for coarse in &coarse_paths {
            for provider in &providers {
                candidates.push(AutoCandidate {
                    kind: AutoKind::Quality,
                    coarse: Some(coarse.clone()),
                    refinement: Some(quality.path.clone()),
                    sigmoid: quality.apply_sigmoid,
                    provider: (*provider).clone(),
                });
            }
        }
    }
    for coarse in &coarse_paths {
        for provider in &providers {
            candidates.push(AutoCandidate {
                kind: AutoKind::Coarse,
                coarse: Some(coarse.clone()),
                refinement: None,
                sigmoid: false,
                provider: (*provider).clone(),
            });
        }
    }
    if !cpu_floor {
        return candidates;
    }
    // CPU floor is BiRefNet Lite, never the quality matting graph. If a
    // preferred coarse is explicitly pinned the caller supplies only that path.
    if let Some(coarse) = coarse_paths.last().cloned() {
        candidates.push(AutoCandidate {
            kind: AutoKind::Coarse,
            coarse: Some(coarse),
            refinement: None,
            sigmoid: false,
            provider: "CPU".into(),
        });
    }
    candidates
}

/// The GPU a provider capability verdict belongs to.
pub(super) fn render_adapter_identity() -> String {
    #[cfg(feature = "gpu")]
    {
        redlnx_render::gpu::probe::adapter_identity()
    }
    #[cfg(not(feature = "gpu"))]
    {
        "no-render-adapter".to_string()
    }
}

/// The capability key of each of `candidate`'s graphs, as its probe keys it.
pub(super) fn candidate_keys(
    candidate: &AutoCandidate,
    device: &str,
) -> Result<Vec<redlnx_ml::provider_capability::ProviderCapabilityKey>, String> {
    [candidate.coarse.as_deref(), candidate.refinement.as_deref()]
        .into_iter()
        .flatten()
        .map(|path| {
            redlnx_ml::runtime::mask_probe_capability_key(
                path,
                &candidate.provider,
                device.to_string(),
                1024,
                1024,
            )
            .map_err(|e| e.to_string())
        })
        .collect()
}

/// The plan and its warm run in ms: measured on the first probe of a graph on
/// this machine, read back afterwards. A graph measured before is not run
/// again: its first Run is the mask's.
pub(super) fn probe_candidate(
    candidate: &AutoCandidate,
    threads: usize,
) -> Result<(AutoMaskPlan, u64), String> {
    use redlnx_ml::provider_capability::{
        measured_warm_ms, record_measured, record_unsupported, unsupported_reason,
    };
    let device = render_adapter_identity();
    let attempt = |key: redlnx_ml::provider_capability::ProviderCapabilityKey,
                   run: &mut dyn FnMut(&str, bool) -> Result<u64, String>| {
        if candidate.provider != "CPU"
            && let Some(reason) = unsupported_reason(&key)
        {
            return Err(format!("cached unsupported: {reason}"));
        }
        let known = measured_warm_ms(&key);
        let key_for_failure = key.clone();
        let warm_ms = run(&key.provider, known.is_none()).inspect_err(|reason| {
            if candidate.provider != "CPU"
                && let Err(error) = record_unsupported(key_for_failure, reason.clone())
            {
                tracing::warn!(%error, "mask provider capability could not be persisted");
            }
        })?;
        Ok(known.unwrap_or_else(|| {
            if let Err(error) = record_measured(key, warm_ms) {
                tracing::warn!(%error, "mask provider timing could not be persisted");
            }
            warm_ms
        }))
    };
    // The key names the engine that runs the graph: TensorRT-RTX in CUDA's
    // place where its engine is compiled. Refused there, CUDA runs it at once.
    let probe = |path: &std::path::Path,
                 shape: (usize, usize),
                 run: &mut dyn FnMut(&str, bool) -> Result<u64, String>| {
        let key = redlnx_ml::runtime::mask_probe_capability_key(
            path,
            &candidate.provider,
            device.clone(),
            shape.0,
            shape.1,
        )
        .map_err(|e| e.to_string())?;
        let stand_in = key.provider != candidate.provider;
        match attempt(key.clone(), run) {
            Err(reason) if stand_in => {
                tracing::warn!(target: "redlnx_app::mask_producer", model = %path.display(),
                    %reason, "TensorRT-RTX refused the graph; CUDA serves it");
                let provider = candidate.provider.clone();
                attempt(
                    redlnx_ml::provider_capability::ProviderCapabilityKey { provider, ..key },
                    run,
                )
            }
            outcome => outcome,
        }
    };
    // The second run is the warm one: the first compiles a GPU provider's
    // shaders.
    let warm = |measure: bool,
                side: usize,
                run: &dyn Fn(&redlnx_ml::PreparedBirefnetInput) -> Result<(), String>|
     -> Result<u64, String> {
        if !measure {
            return Ok(0);
        }
        let input = birefnet_warmup_input(side).ok_or("mask probe input unavailable")?;
        run(&input)?;
        let started = std::time::Instant::now();
        run(&input)?;
        Ok(started.elapsed().as_millis() as u64)
    };
    let mut warm_ms = 0;
    let coarse = if let Some(path) = candidate.coarse.as_deref() {
        let mut model = None;
        warm_ms += probe(path, (1024, 1024), &mut |provider, measure| {
            let built = redlnx_ml::BirefnetSegmenter::load_probe(path, provider, threads)
                .map_err(|e| e.to_string())?;
            let ms = warm(measure, built.input_size(), &|input| {
                built
                    .predict_prepared(input)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            })?;
            model = Some(built);
            Ok(ms)
        })?;
        model
    } else {
        None
    };
    let (refinement, tier) = match candidate.kind {
        AutoKind::Quality => {
            let path = candidate
                .refinement
                .as_deref()
                .ok_or("quality model missing")?;
            let mut model = None;
            warm_ms += probe(path, (1024, 1024), &mut |provider, measure| {
                let built =
                    MattingSegmenter::load_probe(path, candidate.sigmoid, provider, threads)
                        .map_err(|e| e.to_string())?;
                let ms = warm(measure, redlnx_ml::BIREFNET_INPUT_SIZE, &|input| {
                    built
                        .predict_prepared(input)
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                })?;
                model = Some(built);
                Ok(ms)
            })?;
            (Some(model.expect("successful probe")), "quality")
        }
        AutoKind::Coarse => (None, "coarse"),
    };
    Ok((
        AutoMaskPlan {
            coarse,
            refinement,
            tier,
            coarse_path: candidate.coarse.clone(),
            refinement_path: candidate.refinement.clone(),
        },
        warm_ms,
    ))
}

/// One grey frame at a graph's side, prepared through the production
/// preprocessor, for the probe's timed Runs. Coarse and matting share the 1024
/// contract; the dynamic coarse takes 512.
fn birefnet_warmup_input(side: usize) -> Option<redlnx_ml::PreparedBirefnetInput> {
    let grey = vec![128_u8; side * side * 3];
    redlnx_ml::prepare_birefnet_input_sized(&grey, side as u32, side as u32, side)
        .inspect_err(|error| {
            tracing::warn!(
                target: "redlnx_app::mask_producer",
                %error,
                "mask probe input could not be prepared"
            );
        })
        .ok()
}
