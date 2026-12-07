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

//! Tauri commands backing the first-launch wizard and the Liberation section.

use crate::user_profile::{
    LiberationSummary, UserProfile, liberation_summary, load, profile_path, save,
};
use redlnx_catalog::{JobSchedule, Store};

/// The onboarding's analysis choices, written where the jobs read them: the
/// search index is built in the background (idle schedule) only when allowed,
/// and the semantic pass refuses to start when not allowed. With the search
/// consent on, the setup downloads the search model with its other models,
/// and the idle start downloads it first where it is still missing; with it
/// off nothing is downloaded or indexed. The faces consent is read by the
/// model offer (ArcFace R50); the faces pass starts from People.
async fn apply_consents(profile: &UserProfile) -> Result<(), String> {
    let consents = &profile.onboarding.ingest_consents;
    let store = Store::new(super::library::library_pool().await?);
    let embedding = redlnx_catalog::embedding_stage(redlnx_ml::clip::search_model());
    let mut policy = store
        .job_policy(&embedding)
        .await
        .map_err(|error| error.to_string())?;
    policy.enabled = consents.embedding;
    policy.schedule = if consents.embedding {
        JobSchedule::Idle
    } else {
        JobSchedule::Manual
    };
    store
        .job_policy_set(&policy)
        .await
        .map_err(|error| error.to_string())?;
    let mut policy = store
        .job_policy(redlnx_catalog::SEMANTIC_STAGE)
        .await
        .map_err(|error| error.to_string())?;
    policy.enabled = consents.semantic;
    store
        .job_policy_set(&policy)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn user_profile_status() -> Result<WizardStatus, String> {
    let profile = load()?;
    Ok(WizardStatus {
        needed: !profile.wizard_completed && !profile.wizard_skipped,
        profile_path: profile_path().to_string_lossy().to_string(),
        wizard_completed: profile.wizard_completed,
        wizard_skipped: profile.wizard_skipped,
    })
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WizardStatus {
    pub needed: bool,
    pub profile_path: String,
    pub wizard_completed: bool,
    pub wizard_skipped: bool,
}

#[tauri::command]
pub async fn load_user_profile() -> Result<UserProfile, String> {
    load()
}

#[tauri::command]
pub async fn save_user_profile(profile: UserProfile) -> Result<UserProfile, String> {
    save(&profile)?;
    load()
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteWizardRequest {
    pub skipped: bool,
    pub profile: Option<UserProfile>,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletedWizard {
    pub profile: UserProfile,
    /// Why the analysis choices did not reach the catalog's job policies; the
    /// profile is saved and the setup complete all the same.
    pub consent_error: Option<String>,
}

/// Saves the setup as completed or skipped. Skipping a setup completed before
/// (the tutorial reopens it) leaves it completed.
#[tauri::command]
pub async fn complete_wizard(request: CompleteWizardRequest) -> Result<CompletedWizard, String> {
    let mut profile = match request.profile {
        Some(profile) => profile,
        None => load()?,
    };
    if request.skipped {
        if profile.wizard_completed {
            return Ok(CompletedWizard {
                profile,
                consent_error: None,
            });
        }
        profile.wizard_skipped = true;
    } else {
        profile.wizard_completed = true;
        profile.wizard_skipped = false;
    }
    save(&profile)?;
    let consent_error = if request.skipped {
        None
    } else {
        apply_consents(&profile).await.err()
    };
    if let Some(error) = &consent_error {
        tracing::warn!(%error, "onboarding analysis choices not applied to the catalog");
    }
    Ok(CompletedWizard {
        profile: load()?,
        consent_error,
    })
}

#[tauri::command]
pub async fn get_liberation_summary() -> Result<LiberationSummary, String> {
    let profile = load()?;
    Ok(liberation_summary(&profile))
}
