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

use super::candidates::{
    auto_candidates, candidate_keys, probe_candidate, render_adapter_identity,
};
use super::{AutoCandidate, MaskModelFamily};
use redlnx_ml::{KeyedModelLoadCache, MattingSegmenter};

// The winning pinned sessions are retained by one process-wide single-flight.
// Neither rejected probes nor a quality CPU downgrade enter production caches.
pub(in super::super) static AUTO_MASK_PLAN: std::sync::OnceLock<
    KeyedModelLoadCache<AutoPlanInputs, AutoMaskPlan>,
> = std::sync::OnceLock::new();

fn subject_auto_plan_cache() -> KeyedModelLoadCache<AutoPlanInputs, AutoMaskPlan> {
    KeyedModelLoadCache::in_family(
        MaskModelFamily::Subject.name(),
        Some(forget_auto_plan_providers),
    )
}

fn forget_auto_plan_providers() {
    let mut consumers = AUTO_PLAN_CONSUMERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for consumer in consumers.drain(..) {
        redlnx_ml::forget_provider(consumer);
    }
}

pub(in super::super) struct AutoMaskPlan {
    pub(in super::super) coarse: Option<redlnx_ml::BirefnetSegmenter>,
    /// The quality matting graph; `None` runs the coarse model alone.
    pub(in super::super) refinement: Option<MattingSegmenter>,
    pub(in super::super) tier: &'static str,
    pub(super) coarse_path: Option<std::path::PathBuf>,
    pub(super) refinement_path: Option<std::path::PathBuf>,
}

impl AutoMaskPlan {
    /// Its sessions that stayed for a pass no pass holds any more, released;
    /// the plan stays chosen.
    pub(super) fn release_idle_sessions(&self) {
        if let Some(coarse) = &self.coarse {
            coarse.release_idle_session();
        }
        if let Some(refinement) = &self.refinement {
            refinement.release_idle_session();
        }
    }
}

// Registry consumers the current auto plan published; a replacing plan
// withdraws the ones it no longer runs.
static AUTO_PLAN_CONSUMERS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

/// Publish the providers the selected plan actually runs on. Rejected probes
/// were never published; the winning sessions are reused, not reloaded.
fn publish_auto_plan_providers(plan: &AutoMaskPlan) {
    let refinement = plan
        .refinement
        .as_ref()
        .and_then(|model| model.publish_provider());
    let published: Vec<&'static str> = plan
        .coarse
        .as_ref()
        .and_then(|model| model.publish_provider())
        .into_iter()
        .chain(refinement)
        .collect();
    let mut previous = AUTO_PLAN_CONSUMERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for stale in withdrawn_consumers(&previous, &published) {
        redlnx_ml::forget_provider(stale);
    }
    *previous = published;
}

fn withdrawn_consumers(previous: &[&'static str], current: &[&'static str]) -> Vec<&'static str> {
    previous
        .iter()
        .copied()
        .filter(|consumer| !current.contains(consumer))
        .collect()
}

/// Everything the auto plan is chosen from. Settings apply without a restart
/// (the explicit tiers re-resolve on every mask), so a change here replaces
/// the plan instead of serving the one chosen from the previous selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct AutoPlanInputs {
    pub(in super::super) general: Option<std::path::PathBuf>,
    pub(in super::super) lite: Option<std::path::PathBuf>,
    pub(in super::super) quality: Option<redlnx_app::runtime_setup::ResolvedMatting>,
    pub(in super::super) chain: Vec<String>,
    /// The subject graph's TensorRT-RTX engine is compiled: an engine that
    /// lands at rest re-plans the next mask onto it.
    tensorrt_rtx: bool,
}

impl AutoPlanInputs {
    /// Only the subject models the System Check offers this machine: one left
    /// on disk from another offer can outgrow its memory on the CPU floor
    /// (BiRefNet lite at 1024 on a 13 GiB laptop measured 6.6 GB RSS and
    /// swap). The matting never reaches the CPU, and stays the user's.
    pub(in super::super) fn resolve() -> Self {
        use redlnx_app::runtime_setup::{
            SubjectModelPreference, resolve_offered_birefnet_model_path_for as resolve_for,
        };
        let offered = redlnx_app::runtime_setup::offered_model_files();
        let preference = SubjectModelPreference::from_env();
        let general = (preference != SubjectModelPreference::Lite)
            .then(|| resolve_for(SubjectModelPreference::General, &offered))
            .flatten();
        // Lite, else the dynamic 512 graph the Auto ladder ends on.
        let lite = (preference != SubjectModelPreference::General)
            .then(|| {
                resolve_for(SubjectModelPreference::Lite, &offered).or_else(|| {
                    (preference == SubjectModelPreference::Auto)
                        .then(|| resolve_for(SubjectModelPreference::Auto, &offered))
                        .flatten()
                })
            })
            .flatten()
            .filter(|path| general.as_ref() != Some(path));
        Self {
            tensorrt_rtx: general
                .as_deref()
                .is_some_and(redlnx_ml::tensorrt_rtx::compiled),
            general,
            lite,
            quality: redlnx_app::runtime_setup::resolve_matting_model_path(),
            chain: redlnx_ml::provider_fallback_chain()
                .into_iter()
                .filter(|provider| redlnx_ml::mask_cpu_allowed() || provider != "CPU")
                .collect(),
        }
    }
}

/// Each stage of the chosen plan drops its session at the end of its Run and
/// loads it again for the next, so the next stage loads into the room it left.
/// Where the provider holds idle sessions, a session stays for a pending pass
/// of the photo that uses its file ([`plan_model_files`]).
pub(in super::super) fn resolve_auto_mask_plan(
    threads: usize,
) -> Result<redlnx_ml::CachedModel<AutoMaskPlan>, String> {
    let inputs = AutoPlanInputs::resolve();
    AUTO_MASK_PLAN.get_or_init(subject_auto_plan_cache).get_or_load(inputs.clone(), || {
        let started = std::time::Instant::now();
        let AutoPlanInputs { general, lite, quality, chain, .. } = inputs;
        if chain.is_empty() && !redlnx_ml::mask_cpu_allowed() {
            return Err(format!(
                "Masks run on the GPU only, and no GPU engine is available (requested device {})",
                redlnx_ml::requested_device()
            ));
        }
        if chain.is_empty() {
            return Err(format!(
                "Requested ONNX execution provider '{}' is unavailable; explicit device selection does not fall back to CPU",
                redlnx_ml::requested_device()
            ));
        }
        // Tier and model outrank the provider. Among the providers that run the
        // first runnable model, the one measured faster wins (a mask is one
        // raster). The CPU races only a model the System Check weighs for it;
        // for the others (BiRefNet general, 8 GiB there) it stays the fallback
        // behind the GPU.
        let raced = |candidate: &AutoCandidate| {
            candidate.provider != "CPU"
                || candidate
                    .coarse
                    .as_deref()
                    .and_then(|path| path.file_name()?.to_str())
                    .is_some_and(redlnx_common::hardware_offer::runs_on_cpu)
        };
        let mut groups: Vec<Vec<AutoCandidate>> = Vec::new();
        for candidate in auto_candidates(&chain, general, lite, quality) {
            match groups.last_mut() {
                Some(group)
                    if raced(&candidate)
                        && group[0].kind == candidate.kind
                        && group[0].coarse == candidate.coarse
                        && group[0].refinement == candidate.refinement =>
                {
                    group.push(candidate)
                }
                _ => groups.push(vec![candidate]),
            }
        }
        let device = render_adapter_identity();
        let mut rejected = Vec::new();
        for mut group in groups {
            // Measured before: the fastest is tried first and alone.
            let known: Option<Vec<u64>> = (group.len() > 1)
                .then(|| {
                    group
                        .iter()
                        .map(|candidate| {
                            candidate_keys(candidate, &device).ok()?.iter().try_fold(0, |sum, key| {
                                Some(sum + redlnx_ml::provider_capability::measured_warm_ms(key)?)
                            })
                        })
                        .collect()
                })
                .flatten();
            if let Some(known) = &known {
                let mut ranked: Vec<_> = known.iter().copied().zip(group).collect();
                ranked.sort_by_key(|(ms, _)| *ms);
                group = ranked.into_iter().map(|(_, candidate)| candidate).collect();
            }
            let mut best: Option<(u64, AutoMaskPlan, String)> = None;
            for candidate in &group {
                match probe_candidate(candidate, threads) {
                    Ok((plan, warm_ms)) => {
                        if best.as_ref().is_none_or(|(best_ms, ..)| warm_ms < *best_ms) {
                            best = Some((warm_ms, plan, candidate.provider.clone()));
                        }
                        if known.is_some() {
                            break;
                        }
                    }
                    Err(reason) => rejected.push(format!("{:?} {} {:?}/{:?}: {reason}", candidate.kind,
                        candidate.provider, candidate.coarse, candidate.refinement)),
                }
            }
            if let Some((warm_ms, plan, provider)) = best {
                tracing::info!(target: "redlnx_app::mask_producer", requested = "auto", tier = plan.tier,
                    coarse_model = ?plan.coarse_path, refinement_model = ?plan.refinement_path,
                    coarse_provider = plan.coarse.as_ref().map_or("none".to_string(), |m| m.execution_provider()),
                    refinement_provider = %provider, warm_ms, rejected = ?rejected,
                    elapsed_ms = started.elapsed().as_millis(), "mask auto plan selected");
                publish_auto_plan_providers(&plan);
                if let Some(coarse) = &plan.coarse {
                    coarse.release_after_each_run();
                }
                if let Some(refinement) = &plan.refinement {
                    refinement.release_after_each_run();
                }
                return Ok(plan);
            }
        }
        Err(format!("no installed mask model executed successfully (requested device {}, chain {}): {}",
            redlnx_ml::requested_device(), chain.join(","), rejected.join(" | ")))
    })
}

/// The model files the Subject's Auto plan is chosen from, the one or two it
/// runs among them; none on another tier.
pub(in super::super) fn plan_model_files() -> Vec<std::path::PathBuf> {
    if redlnx_app::runtime_setup::resolve_mask_engine_tier()
        != redlnx_app::runtime_setup::MaskEngineTier::Auto
    {
        return Vec::new();
    }
    let AutoPlanInputs {
        general,
        lite,
        quality,
        ..
    } = AutoPlanInputs::resolve();
    general
        .into_iter()
        .chain(lite)
        .chain(quality.map(|quality| quality.path))
        .collect()
}

pub(in super::super) fn plan_is_cpu(plan: &AutoMaskPlan) -> bool {
    plan.coarse
        .as_ref()
        .is_none_or(|m| m.execution_provider() == "CPU")
        && plan
            .refinement
            .as_ref()
            .is_none_or(|m| m.execution_provider() == "CPU")
}

/// The Auto plan already resolved for these inputs runs on the CPU alone: its
/// job then needs no GPU token and does not queue behind the click model.
pub(in super::super) fn cached_auto_plan_is_cpu() -> bool {
    redlnx_app::runtime_setup::resolve_mask_engine_tier()
        == redlnx_app::runtime_setup::MaskEngineTier::Auto
        && AUTO_MASK_PLAN.get().is_some_and(|cache| {
            cache.is_loaded_for(&AutoPlanInputs::resolve())
                && cache
                    .with_loaded(|plan, _| plan_is_cpu(plan))
                    .unwrap_or(false)
        })
}

/// The ViTMatte edge pass applies: its model is installed and the Auto plan
/// that drew the subject has no hair matting of its own.
pub(in super::super) fn subject_matte_model() -> Option<std::path::PathBuf> {
    let model = redlnx_app::runtime_setup::resolve_vitmatte_model_path()?;
    (redlnx_app::runtime_setup::resolve_mask_engine_tier()
        == redlnx_app::runtime_setup::MaskEngineTier::Auto
        && AUTO_MASK_PLAN.get().is_some_and(|cache| {
            cache
                .with_loaded(|plan, _| plan.refinement.is_none())
                .unwrap_or(false)
        }))
    .then_some(model)
}

/// The edge at the photo's size applies: its model is installed and the
/// Auto plan that drew the subject has its own hair matting (on the GPU).
pub(in super::super) fn subject_hr_model() -> Option<std::path::PathBuf> {
    let model = redlnx_app::runtime_setup::resolve_hr_matting_model_path()?;
    (redlnx_app::runtime_setup::resolve_mask_engine_tier()
        == redlnx_app::runtime_setup::MaskEngineTier::Auto
        && AUTO_MASK_PLAN.get().is_some_and(|cache| {
            cache
                .with_loaded(|plan, _| plan.refinement.is_some())
                .unwrap_or(false)
        }))
    .then_some(model)
}
