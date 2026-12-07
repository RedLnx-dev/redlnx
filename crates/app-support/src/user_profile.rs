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

//! User profile persisted on first launch via the wizard. Drives:
//!   - the "Liberation" counter (time saved by automation)
//!   - AI inference defaults personalized to the photographer's style
//!
//! The file lives at `<app_data_dir>/user_profile.json`. Local-only, never
//! transmitted. The file path is shown to the user in the wizard's final step.

use redlnx_common::DevelopSettings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::app_paths::default_app_data_dir;

const PROFILE_FILE: &str = "user_profile.json";
const SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserProfile {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub wizard_completed: bool,
    #[serde(default)]
    pub wizard_skipped: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,

    /// Photographer genres (free-form ids matching DATASET_LABELS lowercase).
    #[serde(default)]
    pub genres: Vec<String>,

    #[serde(default)]
    pub workload: WorkloadProfile,

    #[serde(default)]
    pub editing_preferences: EditingPreferences,

    #[serde(default)]
    pub onboarding: OnboardingPreferences,

    #[serde(default)]
    pub liberation_counters: LiberationCounters,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingPreferences {
    #[serde(default)]
    pub identity_path: Option<String>,
    #[serde(default)]
    pub ingest_consents: IngestConsents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestConsents {
    #[serde(default = "default_true")]
    pub embedding: bool,
    #[serde(default = "default_true")]
    pub semantic: bool,
    #[serde(default)]
    pub faces: bool,
}

impl Default for IngestConsents {
    fn default() -> Self {
        Self {
            embedding: true,
            semantic: true,
            faces: false,
        }
    }
}

fn default_true() -> bool {
    true
}

/// Photographer self-reported workload. Drives Liberation math.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkloadProfile {
    /// Typical batch size (e.g. wedding = 800 photos, concert = 200).
    #[serde(default)]
    pub photos_per_session: Option<u32>,
    /// Total time the photographer spends manually post-producing that batch.
    #[serde(default)]
    pub minutes_per_session: Option<u32>,
    /// Approximate sessions per week (drives weekly/monthly projection).
    #[serde(default)]
    pub sessions_per_week: Option<u8>,
}

/// 1-5 Likert sliders mapped to AI inference priors. Every field defaults to 3
/// (neutral) so files written with fewer sliders keep loading.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditingPreferences {
    /// 1 = let highlights run, 5 = aggressive recovery
    #[serde(default = "default_three")]
    pub highlight_recovery: u8,
    /// 1 = moody/dark shadows, 5 = lift aggressively
    #[serde(default = "default_three")]
    pub shadow_lift: u8,
    /// 1 = natural, 5 = saturated
    #[serde(default = "default_three")]
    pub saturation_taste: u8,
    /// 1 = neutral skin, 5 = warm skin
    #[serde(default = "default_three")]
    pub skin_tone_warmth: u8,
    /// 1 = flat/low contrast, 5 = high contrast
    #[serde(default = "default_three")]
    pub contrast: u8,
    /// 1 = cool white balance bias, 5 = warm white balance bias
    #[serde(default = "default_three")]
    pub white_balance_bias: u8,
    /// 1 = flat tone curve, 5 = strong S-curve / cinematic
    #[serde(default = "default_three")]
    pub mood: u8,
    /// 1 = soft / low micro-contrast, 5 = crisp / high clarity
    #[serde(default = "default_three")]
    pub clarity: u8,
    /// 1 = light masking (subtle/global), 5 = heavy masking (aggressive
    /// per-region edits). Stored only; nothing reads it yet.
    #[serde(default = "default_three")]
    pub mask_usage: u8,
    /// 1 = a light touch, 5 = the look taken further: how far from neutral
    /// the other sliders carry Auto.
    #[serde(default = "default_three")]
    pub intensity: u8,
}

impl Default for EditingPreferences {
    fn default() -> Self {
        Self {
            highlight_recovery: 3,
            shadow_lift: 3,
            saturation_taste: 3,
            skin_tone_warmth: 3,
            contrast: 3,
            white_balance_bias: 3,
            mood: 3,
            clarity: 3,
            mask_usage: 3,
            intensity: 3,
        }
    }
}

fn default_three() -> u8 {
    3
}

/// Cumulative counters updated as RedLnx processes batches. Never sent anywhere.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiberationCounters {
    /// Photos a style batch wrote the develop of; a photo whose develop an
    /// earlier batch wrote is not counted again.
    #[serde(default)]
    pub photos_processed_total: u64,
    /// Total seconds RedLnx itself spent on those photos (real wall time).
    #[serde(default)]
    pub redlnx_processing_seconds: u64,
    /// First time the counter was incremented (ISO 8601).
    #[serde(default)]
    pub first_processed_at: Option<String>,
    /// Last increment time (ISO 8601).
    #[serde(default)]
    pub last_processed_at: Option<String>,
}

pub fn profile_path() -> PathBuf {
    default_app_data_dir().join(PROFILE_FILE)
}

pub fn load() -> Result<UserProfile, String> {
    load_from(&profile_path())
}

fn load_from(path: &std::path::Path) -> Result<UserProfile, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid user profile {}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(UserProfile::default()),
        Err(error) => Err(format!(
            "Cannot read user profile {}: {error}",
            path.display()
        )),
    }
}

pub fn save(profile: &UserProfile) -> Result<(), String> {
    let path = profile_path();
    save_to(&path, profile)
}

fn save_to(path: &std::path::Path, profile: &UserProfile) -> Result<(), String> {
    let _guard = redlnx_common::canonical_io::lock_canonical_path(path)
        .map_err(|error| error.to_string())?;
    let current = load_from(path)?;
    if current.updated_at != profile.updated_at {
        return Err("User profile changed; reload before saving".to_string());
    }
    save_locked(path, profile)
}

fn save_locked(path: &std::path::Path, profile: &UserProfile) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create app data dir for user_profile.json: {e}"))?;
    }
    let mut profile = profile.clone();
    profile.schema_version = SCHEMA_VERSION;
    let now = chrono::Utc::now().to_rfc3339();
    if profile.created_at.is_none() {
        profile.created_at = Some(now.clone());
    }
    profile.updated_at = Some(now);
    let payload = serde_json::to_vec_pretty(&profile)
        .map_err(|e| format!("Failed to serialize user profile: {e}"))?;
    redlnx_common::canonical_io::atomic_write_canonical(path, &payload)
        .map_err(|e| format!("Failed to write user profile: {e}"))?;
    Ok(())
}

/// Compute Liberation summary from the current profile + counters. Pure math,
/// no IO. Returned to the UI for the dedicated section.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiberationSummary {
    /// Time the photographer would have spent manually (in seconds).
    pub manual_seconds_estimate: u64,
    /// Time RedLnx actually spent (in seconds).
    pub redlnx_seconds: u64,
    /// Net savings in seconds (clamped to >= 0).
    pub seconds_saved: u64,
    /// Same in human friendly buckets.
    pub days_saved: f64,
    pub hours_saved: f64,
    pub minutes_saved: f64,
    /// Photos processed total (echoed for UI).
    pub photos_processed_total: u64,
    /// Manual-rate baseline derived from user input (seconds per photo).
    pub manual_seconds_per_photo: f64,
}

pub fn liberation_summary(profile: &UserProfile) -> LiberationSummary {
    let counters = &profile.liberation_counters;
    let workload = &profile.workload;
    let manual_per_photo = match (workload.photos_per_session, workload.minutes_per_session) {
        (Some(p), Some(m)) if p > 0 && m > 0 => (m as f64 * 60.0) / (p as f64),
        // Conservative default: 1 minute/photo if the user didn't tell us
        // (a 0-minute answer is an unset field, not a zero-cost workflow).
        _ => 60.0,
    };
    let manual_total = (manual_per_photo * counters.photos_processed_total as f64).round() as u64;
    let redlnx_total = counters.redlnx_processing_seconds;
    let saved = manual_total.saturating_sub(redlnx_total);
    let saved_f = saved as f64;
    LiberationSummary {
        manual_seconds_estimate: manual_total,
        redlnx_seconds: redlnx_total,
        seconds_saved: saved,
        days_saved: saved_f / 86_400.0,
        hours_saved: saved_f / 3_600.0,
        minutes_saved: saved_f / 60.0,
        photos_processed_total: counters.photos_processed_total,
        manual_seconds_per_photo: manual_per_photo,
    }
}

/// What one step of `intensity` adds to or takes from every amount of the
/// taste: a tenth, so the look at either end is a fifth nearer or further.
const INTENSITY_STEP: f32 = 0.1;

fn likert_step(value: u8) -> i32 {
    // Likert 1..=5 -> centered offset -2..=+2.
    (value.clamp(1, 5) as i32) - 3
}

/// Translate the wizard's Likert sliders (`1..=5`, neutral `3`) into the
/// cold-start [`redlnx_engine::auto_develop::AutoTaste`] layered into Develop
/// Auto when no trained style owns the photo. `intensity` carries every
/// amount a little nearer to neutral or further from it; the highlight and
/// shadow biases are whole steps and stay where their sliders put them.
/// `mask_usage` stays stored only until Auto supports local masks.
pub fn editing_preferences_to_auto_taste(
    prefs: &EditingPreferences,
) -> redlnx_engine::auto_develop::AutoTaste {
    let hi = likert_step(prefs.highlight_recovery);
    let sh = likert_step(prefs.shadow_lift);
    let contrast = likert_step(prefs.contrast);
    let mood = likert_step(prefs.mood);
    let wb = likert_step(prefs.white_balance_bias);
    let sat = likert_step(prefs.saturation_taste);
    let clarity = likert_step(prefs.clarity);
    let open_axis = (sh - mood) as f32 * 0.5;
    let gain = 1.0 + likert_step(prefs.intensity) as f32 * INTENSITY_STEP;
    let carried = |amount: i32| (amount as f32 * gain).round() as i32;

    redlnx_engine::auto_develop::AutoTaste {
        contrast: carried(contrast * 8),
        blacks: carried(mood * -4),
        whites: carried(mood * 4),
        vibrance: carried(sat * 10),
        clarity: carried(clarity * 6),
        texture: carried(clarity * 4),
        white_mired: wb as f32 * 7.0 * gain,
        band_ev: open_axis * 0.10 * gain,
        highlight_bias: hi as i8,
        shadow_bias: sh as i8,
    }
}

/// Translate the wizard's Likert sliders (1-5, neutral = 3) into a static
/// baseline `DevelopSettings` matching [`editing_preferences_to_auto_taste`].
pub fn editing_preferences_to_baseline(prefs: &EditingPreferences) -> DevelopSettings {
    let taste = editing_preferences_to_auto_taste(prefs);
    let mut adj = DevelopSettings::user_defaults();

    // Highlights: negative recovers; Shadows: positive lifts.
    adj.highlights = taste.highlight_bias as i32 * -10;
    adj.shadows = taste.shadow_bias as i32 * 10;
    adj.contrast = taste.contrast;
    adj.blacks = taste.blacks;
    adj.whites = taste.whites;
    adj.vibrance = taste.vibrance;
    adj.clarity = taste.clarity;
    adj.texture = taste.texture;

    adj
}

/// Increment the counters after a successful batch. Best-effort: errors are
/// logged, never propagated.
pub fn record_processed_batch(photos: u64, seconds: u64) {
    if let Err(error) = record_processed_batch_at(&profile_path(), photos, seconds) {
        tracing::warn!("Failed to persist Liberation counters: {error}");
    }
}

/// [`record_processed_batch`] off the caller's thread: the profile write is a
/// few ms of file IO and must never sit on a render, export or async worker.
pub fn record_processed_batch_detached(photos: u64, seconds: u64) {
    if photos == 0 && seconds == 0 {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("liberation-counters".into())
        .spawn(move || record_processed_batch(photos, seconds));
    if let Err(error) = spawned {
        tracing::warn!("Failed to spawn Liberation counters writer: {error}");
    }
}

/// Whole seconds from a millisecond duration, rounded to nearest.
pub fn seconds_from_millis(millis: u128) -> u64 {
    u64::try_from(millis.saturating_add(500) / 1000).unwrap_or(u64::MAX)
}

fn record_processed_batch_at(
    path: &std::path::Path,
    photos: u64,
    seconds: u64,
) -> Result<(), String> {
    let _guard = redlnx_common::canonical_io::lock_canonical_path(path)
        .map_err(|error| error.to_string())?;
    let mut profile = load_from(path)?;
    let now = chrono::Utc::now().to_rfc3339();
    profile.liberation_counters.photos_processed_total = profile
        .liberation_counters
        .photos_processed_total
        .saturating_add(photos);
    profile.liberation_counters.redlnx_processing_seconds = profile
        .liberation_counters
        .redlnx_processing_seconds
        .saturating_add(seconds);
    if profile.liberation_counters.first_processed_at.is_none() {
        profile.liberation_counters.first_processed_at = Some(now.clone());
    }
    profile.liberation_counters.last_processed_at = Some(now);
    save_locked(path, &profile)
}
