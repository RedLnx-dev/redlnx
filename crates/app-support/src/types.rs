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

#[derive(serde::Serialize, Clone)]
pub struct ProgressUpdate {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub current_file: Option<String>,
    pub status: Option<String>,
    pub style_name: Option<String>,
    pub percentage: f32,
    pub eta_seconds: u64,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct DeepProgressStatus {
    pub stage: String,
    pub provider: Option<String>,
    pub workers: usize,
    pub processed: usize,
    pub total: usize,
    pub throughput_per_second: Option<f64>,
    pub eta_seconds: Option<u64>,
}

#[derive(serde::Serialize, Clone, Default)]
pub struct ProfilingProgressUpdate {
    pub total: usize,
    pub processed: usize,
    pub successful: usize,
    pub failed: usize,
    pub phase: String,
    pub step: Option<String>,
    pub step_elapsed_seconds: Option<u64>,
    pub current_file: Option<String>,
    pub current_raw_path: Option<String>,
    pub percentage: f32,
    /// Running tone-fingerprint preview from the accumulator so far (None until
    /// the first sample); the live training fingerprint binds to it.
    pub adjustment_preview: Option<StyleAdjustmentPreview>,
    /// Deep-pass sub-counters (0 outside the deep phase); the time-remaining
    /// estimate needs them because the fast pass is near instant.
    pub deep_processed: usize,
    pub deep_total: usize,
    pub deep_cached: usize,
    pub deep_selected: usize,
    pub deep_planned: usize,
    pub deep_status: Option<DeepProgressStatus>,
}

/// One photo of a cull analysis: where it stands in its series and why.
#[derive(serde::Serialize)]
pub struct CullPhotoAnalysis {
    pub raw_path: String,
    pub file_name: String,
    #[serde(flatten)]
    pub verdict: redlnx_engine::cull::CullVerdict,
    pub face_status: redlnx_engine::cull::FaceStatus,
    pub faces: u32,
}

#[derive(serde::Serialize)]
pub struct CullBatchAnalysisResult {
    pub total: usize,
    pub series: usize,
    pub rejects: usize,
    /// Frames ranked with a doubt the evidence could not settle.
    pub uncertain: usize,
    pub face_model_loaded: bool,
    pub face_model_status: String,
    /// Photos judged from persisted evidence vs analysed now.
    pub persisted_evidence_used: usize,
    pub analyzed: usize,
    pub items: Vec<CullPhotoAnalysis>,
}

#[derive(serde::Deserialize, Clone)]
pub struct CullRatingUpdate {
    #[serde(alias = "rawPath")]
    pub raw_path: String,
    pub rating: i8,
    pub label: Option<String>,
    #[serde(default, alias = "preserveRating")]
    pub preserve_rating: bool,
    #[serde(default, alias = "preserveLabel")]
    pub preserve_label: bool,
    #[serde(default, alias = "pickStatus")]
    pub pick_status: Option<i8>,
}

/// One saved burst photo for the cull choice log.
#[derive(serde::Deserialize, Clone)]
pub struct CullChoiceInput {
    pub raw_path: String,
    pub burst: String,
    pub suggested_rating: i8,
    pub final_rating: i8,
    #[serde(default)]
    pub final_pick: Option<i8>,
    pub engine_pick: bool,
    pub quality_score: f32,
}

#[derive(serde::Serialize)]
pub struct StyleInfo {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub genre: String,
    pub is_builtin: bool,
    pub is_imported: bool,
    pub can_apply_in_develop: bool,
    pub provenance_label: Option<String>,
    pub confidence: f32,
    pub description: Option<String>,
    pub model_path: String,
    pub model_exists: bool,
    pub pack_id: Option<String>,
    pub pack_name: Option<String>,
    pub is_pack_default: bool,
    #[serde(flatten)]
    pub facts: StyleFacts,
    pub training_info: TrainingInfo,
    pub adjustment_preview: Option<StyleAdjustmentPreview>,
    pub mask_behavior: Option<String>,
    pub mask_reliance_score: Option<f32>,
    pub collection_variant_count: usize,
    /// Substyles in this style's pack: its profiles minus its signature. Every
    /// screen showing "N substyles" reads this number.
    pub pack_substyle_count: usize,
    pub pack_has_signature: bool,
    pub tags: Vec<String>,
    pub shooting_summary: Option<ShootingSignatureSummary>,
    pub dominant_camera_profile: Option<String>,
    pub dominant_film_simulation: Option<String>,
    pub preview_image_path: Option<String>,
    /// ISO 8601 timestamp from `StyleProfile.created_at`, for the UI's
    /// "trained on …" labels.
    pub created_at: String,
    /// The user's correction of the style (Styles → Edit).
    pub photographer_edit: Option<redlnx_common::StyleEdit>,
}

/// What the style list and a style's detail show beside the style's profile;
/// the fields of its pack are the same for every style of the pack. The
/// default is a style that does not learn, one not trained on this machine.
#[derive(serde::Serialize, Default)]
pub struct StyleFacts {
    /// Photos the pack developed at the photographer's own choice
    /// (`Store::style_hand_uses`, the count Auto smart chooses by).
    pub manual_apply_count: i64,
    /// Auto smart can choose the style's pack; never a style that does not
    /// learn.
    pub in_smart_auto: bool,
    /// How the style's pack learns from the photographer's corrections;
    /// `None` for a style that does not learn.
    pub learning: Option<crate::profiling_core::pack::learned::Learning>,
    /// The style's training photos by scene type, the most frequent first.
    pub genre_summary: Vec<SceneShare>,
    pub light_distribution: Option<redlnx_common::LightDistribution>,
    /// The p2-p98 of each lever over the style's training photos, in the
    /// lever's own scale (`AdaptiveRegressionModel::slider_support`).
    pub lever_ranges: std::collections::HashMap<String, redlnx_common::SliderSupport>,
    /// The levers the style sets photo by photo from the photo's measures,
    /// and those whose learned correction follows the photo's light.
    pub adaptive_levers: Vec<String>,
    /// What the pack learned its correction from, over its fit now.
    pub recent: RecentEdits,
    /// The pack's versions, newest first.
    pub versions: Vec<StyleVersionInfo>,
    /// What the pack's fields could not be read from, the catalog's error or
    /// `<path>: <reason>`; the fields it feeds hold their default.
    pub read_errors: Vec<String>,
}

/// One scene type's share of a style's training photos the scene model read.
#[derive(serde::Serialize)]
pub struct SceneShare {
    pub scene: String,
    pub share: f32,
}

/// The photos the pack's correction was learned from and the jobs they
/// belong to, since its fit and its last full reset, with when the
/// correction last changed.
#[derive(serde::Serialize, Default)]
pub struct RecentEdits {
    pub photos: u32,
    pub sets: u32,
    pub updated_at: Option<String>,
}

/// A version of a style's pack (`profiling_core::pack::versions`), as a
/// style's entry in the list and its detail show it.
#[derive(serde::Serialize)]
pub struct StyleVersionInfo {
    pub id: String,
    pub label: crate::profiling_core::pack::versions::Label,
    pub created_at: String,
    /// The style's tone in that version, as `StyleInfo::adjustment_preview`;
    /// `None` when the version does not hold the style.
    pub adjustment_preview: Option<StyleAdjustmentPreview>,
}

#[derive(serde::Serialize)]
pub struct TrainingInfo {
    pub photo_count: usize,
}

#[derive(serde::Serialize)]
pub struct ShootingSignatureSummary {
    pub median_iso: Option<u32>,
    pub median_focal: Option<f32>,
    pub median_aperture: Option<f32>,
    pub wide_pct: f32,
    pub tele_pct: f32,
    pub high_iso_pct: f32,
}

#[derive(serde::Serialize)]
pub struct AppStorageInfo {
    pub app_data_dir: String,
    pub style_library_path: String,
    pub runtime_settings_path: String,
    pub models_dir: String,
    pub logs_dir: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfo {
    pub version: String,
    pub version_label: String,
    pub git_sha: String,
    pub git_branch: String,
    pub build_timestamp: String,
}

/// A save dialog's answer. `dir` is the parent of `path`, resolved here because
/// paths are opaque to the frontend: splitting on a separator in JS breaks on
/// UNC or mixed-separator paths.
#[derive(serde::Serialize)]
pub struct SavePick {
    pub path: String,
    pub dir: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSettings {
    pub device: String,
    #[serde(default = "default_engine_priority")]
    pub engine_priority: Vec<String>,
    pub batch_size: usize,
    pub workers: usize,
    pub hdd_safe: bool,
    pub theme: String,
    /// Desktop icon variant: `dark` (the one built into the bundle), `light`
    /// or `red`. Applied to the windows, the macOS Dock and the app's own
    /// Windows shortcuts.
    #[serde(default = "default_app_icon")]
    pub app_icon: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_true")]
    pub media_watcher_enabled: bool,
    #[serde(default)]
    pub suppressed_media_devices: Vec<String>,
    /// Share of RAM and of GPU memory RedLnx takes, in percent
    /// (`redlnx_common::resource_budget`). Proposed by the onboarding system
    /// check; settings files written before this key read the default.
    #[serde(default = "default_memory_percent")]
    pub memory_percent: u8,
    /// A11y quick panel (interface only, never the photos): high-contrast token
    /// set, webview UI zoom percent, colorblind-safe semantic accents.
    #[serde(default)]
    pub a11y_contrast_high: bool,
    #[serde(default = "default_a11y_scale")]
    pub a11y_ui_scale: u32,
    #[serde(default)]
    pub a11y_colorblind: bool,
    #[serde(default = "default_subject_model")]
    pub subject_model: String,
    /// The library search and index model: `siglip` or `gemma`
    /// (`redlnx_ml::clip::search_model`).
    #[serde(default = "default_embedding_model")]
    pub embedding_model: String,
    /// The people index's recognizer: `r50` (ArcFace R50, downloaded, its
    /// weights for non-commercial use) or `sface` (bundled, Apache-2.0). The
    /// System Check offers R50's download only while it is the choice, and
    /// SFace serves wherever R50 is not installed.
    #[serde(default = "default_face_model")]
    pub face_model: String,
    #[serde(default)]
    pub ai_denoise_model: redlnx_common::AiDenoiseModel,
    /// Settings does not offer `matting_model`, `mask_engine` or
    /// `light_matting_model`; they round-trip from older settings files. Only a
    /// saved `matting_model` is still read, as the installed matting model
    /// the subject prefers (`resolve_matting_model_path`).
    #[serde(default = "default_matting_model")]
    pub matting_model: String,
    #[serde(default = "default_mask_engine")]
    pub mask_engine: String,
    #[serde(default = "default_light_matting_model")]
    pub light_matting_model: String,
    /// Where the per-photo `.redlnx` collateral is written: `beside-photos`
    /// keeps the shoot portable, `app-only` leaves the photo folder untouched.
    /// It decides only where the file goes, never whether it is written.
    #[serde(default = "default_collateral_placement")]
    pub collateral_placement: String,
    #[serde(default)]
    pub trash_moved_originals: bool,
    /// Moves between volumes re-read every copy from the medium, past the OS
    /// cache, before an original is removed. Off: copies are synced, not re-read.
    #[serde(default)]
    pub secure_transfers: bool,
    /// Whether the ingest probe reads the photo's GPS coordinates into the
    /// catalog. Default on: the position is already in the file and never
    /// leaves the machine. Interpreted only in `crate::privacy`.
    #[serde(default = "default_true")]
    pub index_gps: bool,
    /// Whether exported files carry the GPS location, in the EXIF and in the
    /// embedded XMP packet. Default off: an export leaves the machine, so the
    /// location is opt-in. Artist and copyright follow the export's own
    /// metadata switch. Interpreted in `crate::privacy`.
    #[serde(default)]
    pub export_identity_metadata: bool,
    /// Optional online raster tiles disclose the visible map area to the tile
    /// provider. The bundled offline basemap is always available by default.
    #[serde(default)]
    pub allow_online_maps: bool,
    /// The proxy every download goes through (`redlnx_ml::download::set_proxy`);
    /// empty keeps the system's. The login is optional, sent as HTTP Basic.
    #[serde(default)]
    pub proxy_url: String,
    /// The program "Edit in" opens a photo with: its path, picked in a file
    /// dialog and never taken from the interface. Empty until one is picked.
    #[serde(default)]
    pub external_editor: String,
    #[serde(default)]
    pub proxy_username: String,
    #[serde(default)]
    pub proxy_password: String,
}

fn default_a11y_scale() -> u32 {
    100
}

fn default_memory_percent() -> u8 {
    redlnx_common::resource_budget::DEFAULT_PERCENT
}

fn default_subject_model() -> String {
    "auto".to_string()
}

fn default_embedding_model() -> String {
    "siglip".to_string()
}

fn default_face_model() -> String {
    "r50".to_string()
}

fn default_matting_model() -> String {
    "off".to_string()
}

fn default_mask_engine() -> String {
    "auto".to_string()
}

fn default_light_matting_model() -> String {
    "rvm".to_string()
}

fn default_collateral_placement() -> String {
    "beside-photos".to_string()
}

fn default_language() -> String {
    "en".to_string()
}

fn default_app_icon() -> String {
    "dark".to_string()
}

fn default_true() -> bool {
    true
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            device: "auto".to_string(),
            engine_priority: default_engine_priority(),
            batch_size: 32,
            workers: 0,
            hdd_safe: false,
            theme: "carbon".to_string(),
            app_icon: default_app_icon(),
            language: default_language(),
            media_watcher_enabled: true,
            suppressed_media_devices: Vec::new(),
            memory_percent: default_memory_percent(),
            a11y_contrast_high: false,
            a11y_ui_scale: 100,
            a11y_colorblind: false,
            subject_model: default_subject_model(),
            embedding_model: default_embedding_model(),
            face_model: default_face_model(),
            ai_denoise_model: Default::default(),
            matting_model: default_matting_model(),
            mask_engine: default_mask_engine(),
            light_matting_model: default_light_matting_model(),
            collateral_placement: default_collateral_placement(),
            trash_moved_originals: false,
            secure_transfers: false,
            index_gps: true,
            export_identity_metadata: false,
            allow_online_maps: false,
            proxy_url: String::new(),
            external_editor: String::new(),
            proxy_username: String::new(),
            proxy_password: String::new(),
        }
    }
}

impl RuntimeSettings {
    pub fn normalized(mut self) -> Self {
        self.device = match self.device.trim().to_ascii_lowercase().as_str() {
            "auto" | "custom" | "cuda" | "rocm" | "migraphx" | "ncnn-vulkan" | "vulkan" | "cpu"
            | "metal" | "directml" => self.device.trim().to_ascii_lowercase(),
            _ => "auto".to_string(),
        };
        let saved_priority = normalize_engine_priority(self.engine_priority);
        if cfg!(target_os = "macos") {
            // The order is the app's there: a saved one is not used.
            if matches!(self.device.as_str(), "custom" | "ncnn-vulkan") {
                self.device = "auto".to_string();
            }
        } else if self.device == "auto" && saved_priority != default_engine_priority() {
            // `auto` with a non-default order is a user-arranged order saved
            // before `custom` existed: keep it as the user's.
            self.device = "custom".to_string();
        }
        self.engine_priority = match self.device.as_str() {
            "cpu" => vec!["cpu".to_string()],
            "cuda" | "rocm" | "migraphx" | "ncnn-vulkan" | "vulkan" | "directml" | "metal" => {
                normalize_engine_priority(vec![self.device.clone(), "cpu".to_string()])
            }
            "auto" => default_engine_priority(),
            _ => saved_priority,
        };
        self.embedding_model = match self.embedding_model.trim().to_ascii_lowercase().as_str() {
            "siglip" | "gemma" => self.embedding_model.trim().to_ascii_lowercase(),
            _ => default_embedding_model(),
        };
        self.face_model = match self.face_model.trim().to_ascii_lowercase().as_str() {
            "r50" | "sface" => self.face_model.trim().to_ascii_lowercase(),
            _ => default_face_model(),
        };
        self.batch_size = self.batch_size.clamp(1, 128);
        self.workers = self.workers.min(64);
        self.memory_percent = self.memory_percent.clamp(10, 100);
        self.a11y_ui_scale = if [90, 100, 110, 125].contains(&self.a11y_ui_scale) {
            self.a11y_ui_scale
        } else {
            100
        };
        self.theme = if self.theme.trim().is_empty() {
            "carbon".to_string()
        } else {
            self.theme.trim().to_string()
        };
        self.subject_model = match self.subject_model.trim().to_ascii_lowercase().as_str() {
            "auto" | "general" | "lite" => self.subject_model.trim().to_ascii_lowercase(),
            _ => "auto".to_string(),
        };
        self.matting_model = match self.matting_model.trim().to_ascii_lowercase().as_str() {
            "off" | "portrait" | "matting" => self.matting_model.trim().to_ascii_lowercase(),
            _ => "off".to_string(),
        };
        self.mask_engine = match self.mask_engine.trim().to_ascii_lowercase().as_str() {
            "auto" | "quality" | "light" => self.mask_engine.trim().to_ascii_lowercase(),
            _ => default_mask_engine(),
        };
        self.light_matting_model = match self
            .light_matting_model
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "rvm" | "modnet" => self.light_matting_model.trim().to_ascii_lowercase(),
            _ => default_light_matting_model(),
        };
        self.collateral_placement = match self
            .collateral_placement
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "app-only" => "app-only".to_string(),
            _ => default_collateral_placement(),
        };
        self.proxy_url = self.proxy_url.trim().to_string();
        self.proxy_username = self.proxy_username.trim().to_string();
        self.app_icon = match self.app_icon.trim().to_ascii_lowercase().as_str() {
            "light" | "red" => self.app_icon.trim().to_ascii_lowercase(),
            _ => default_app_icon(),
        };
        self.language = match self.language.trim() {
            "en" | "it" | "fr" | "de" | "zh-CN" | "pt-BR" | "es" | "ja" | "ko" | "nl" | "pl"
            | "ru" | "zh-TW" | "sv" | "nb" | "th" | "tr" | "id" | "vi" | "uk" | "hi" | "ar" => {
                self.language.trim().to_string()
            }
            _ => default_language(),
        };
        self.suppressed_media_devices = self
            .suppressed_media_devices
            .into_iter()
            .map(|device_id| device_id.trim().to_string())
            .filter(|device_id| !device_id.is_empty())
            .collect();
        self.suppressed_media_devices.sort();
        self.suppressed_media_devices.dedup();
        self
    }

    pub fn preferred_worker_count(&self) -> usize {
        if self.workers == 0 {
            std::thread::available_parallelism()
                .map(|value| value.get())
                .unwrap_or(4)
                .max(1)
        } else {
            self.workers.max(1)
        }
    }
}

fn default_engine_priority() -> Vec<String> {
    if cfg!(target_os = "macos") {
        // Apple hardware is uniform, so the order is fixed: WebGPU on Metal
        // runs the models, and the sensor denoise leads with CoreML ahead of
        // it (`NrExecutionPlan::resolve`).
        vec!["vulkan".to_string(), "cpu".to_string()]
    } else if cfg!(target_os = "windows") {
        // DirectML before WebGPU: two to three times faster on masks and NR.
        // MIGraphX, AMD's plugin on
        // RDNA 3 and later, ahead of both, as on Linux.
        vec![
            "cuda".to_string(),
            "migraphx".to_string(),
            "ncnn-vulkan".to_string(),
            "directml".to_string(),
            "vulkan".to_string(),
            "cpu".to_string(),
        ]
    } else {
        // MIGraphX before ncnn: X-Trans TreeNet measured 173 vs 343 ms per
        // batch on a Radeon 780M. Its core carries WebGPU behind it. No ROCm:
        // ORT 1.23 dropped it.
        vec![
            "cuda".to_string(),
            "migraphx".to_string(),
            "ncnn-vulkan".to_string(),
            "vulkan".to_string(),
            "cpu".to_string(),
        ]
    }
}

fn normalize_engine_priority(priority: Vec<String>) -> Vec<String> {
    let priority: Vec<String> = priority
        .into_iter()
        .map(|engine| engine.trim().to_ascii_lowercase())
        .filter(|engine| !engine.is_empty())
        .collect();

    if priority.is_empty() {
        return default_engine_priority();
    }

    let mut normalized = Vec::new();
    for engine in priority {
        let supported = matches!(
            engine.as_str(),
            "cuda" | "rocm" | "migraphx" | "ncnn-vulkan" | "vulkan" | "directml" | "metal" | "cpu"
        );
        if supported && engine != "cpu" && !normalized.contains(&engine) {
            normalized.push(engine);
        }
    }

    normalized.push("cpu".to_string());
    normalized
}

/// One engine's four distinct facts: what is on disk, what is staged, which
/// core this process loaded, and whether that core registered the provider.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineRuntimeStatus {
    /// Engine id as the saved order speaks it (`cuda`, `vulkan`, `directml`,
    /// `rocm`, `migraphx`, `metal`, `cpu`).
    pub engine: String,
    /// A complete runtime for this engine is active on disk.
    pub installed: bool,
    /// A complete runtime is staged and takes effect at the next start.
    pub pending_restart: bool,
    /// The runtime RedLnx installed for this engine lost files: Repair, or the
    /// engine's setup, installs it again.
    pub damaged: bool,
    /// The core this process loaded is this engine's.
    pub loaded_core: bool,
    /// `unknown` before the probe, `registered` once the loaded core accepted
    /// the provider, `rejected` once it refused.
    pub probe_state: String,
    /// Why the loaded core refused. The wrong flavour and a missing dependency
    /// are the same badge and opposite fixes.
    pub reject_reason: Option<String>,
    /// Consumers whose committed session runs on this provider. Empty means no
    /// model has run on it — never that it is unavailable.
    pub observed_consumers: Vec<String>,
    /// What installing this engine's runtime downloads, where it is pinned.
    pub download_bytes: Option<u64>,
}

/// One committed session's provider, as the registry recorded it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUse {
    pub consumer: String,
    pub provider: String,
}

/// Everything the panel needs, assembled in the backend from the disk
/// inventory, the loaded core, the probe verdicts and the consumer registry.
/// The UI renders it without re-deriving anything.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub requested_device: String,
    /// The saved order, CPU last.
    pub configured_order: Vec<String>,
    /// What the loaded core can offer, plus CPU; a process cannot switch to a
    /// core it did not load.
    pub session_fallback_chain: Vec<String>,
    /// macOS: the engines the sensor denoise tries, in order, by engine id.
    /// It leads with another engine than the other models there.
    #[cfg(target_os = "macos")]
    pub denoise_chain: Vec<String>,
    /// macOS: the engines every other model tries, in order, by engine id.
    #[cfg(target_os = "macos")]
    pub models_chain: Vec<String>,
    pub engines: Vec<EngineRuntimeStatus>,
    pub provider_registry: Vec<ProviderUse>,
    pub core_path: Option<String>,
    pub core_flavour: Option<String>,
    /// The engine worth installing on this machine, from the real adapter and
    /// the inventory. `None` while the adapter is unknown.
    pub recommended_install: Option<String>,
    pub scene_model_ready: bool,
    pub scene_model_path: Option<String>,
    pub notes: Vec<String>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccelerationSetupResult {
    pub runtime_dir: String,
    pub downloaded_runtime: bool,
    /// Files the install extracted, whatever the flavour: the same field
    /// answers for CUDA, ROCm, Vulkan and DirectML.
    pub staged_files: usize,
    pub selected_device: String,
    pub notes: Vec<String>,
}

pub use redlnx_common::StyleAdjustmentPreview;

#[derive(serde::Serialize, Clone)]
pub struct MaskPatternInfo {
    pub mask_type: String,
    pub usage_pct: f32,
    pub adjustments: serde_json::Value,
    pub enabled: bool,
}

#[derive(serde::Serialize, Clone)]
pub struct StyleProfilingResult {
    pub style_id: String,
    pub style_name: String,
    pub total_xmp_files: usize,
    pub parsed_xmp_files: usize,
    pub failed_xmp_files: usize,
    pub confidence: f32,
    pub detected_genre: String,
    pub dominant_camera_profile: String,
    pub dominant_film_simulation: Option<String>,
    pub processing_time_seconds: f64,
    pub training_mode: String,
    pub fast_samples: usize,
    pub deep_samples: usize,
    pub deep_successful: usize,
    pub deep_failed: usize,
    pub deep_attempted: usize,
    /// Per-photo profiling-cache hits (decode + features + scene inference
    /// reused from `<app_data>/dataset_cache/profiling/`) and misses (computed
    /// fresh + written). `hits + misses` ≈ deep candidates when the cache is on;
    /// both stay 0 with the cache off.
    pub deep_cache_hits: usize,
    pub deep_cache_misses: usize,
    pub deep_exif_attempted: usize,
    pub deep_exif_with_any_data: usize,
    pub deep_exif_with_shooting_data: usize,
    pub deep_exif_missing_all: usize,
    pub deep_exif_via_kamadak: usize,
    pub deep_exif_via_rawler: usize,
    pub deep_exif_any_coverage_pct: f32,
    pub deep_exif_shooting_coverage_pct: f32,
    pub remapped_derived_sources: usize,
    pub skipped_derived_sources: usize,
    pub skipped_ai_sources: usize,
    pub skipped_duplicate_sources: usize,
    pub training_health_score: f32,
    pub records_with_raw_path: usize,
    pub records_with_camera_make: usize,
    pub records_with_camera_model: usize,
    pub records_with_non_default_camera_profile: usize,
    pub records_with_film_simulation: usize,
    pub records_with_any_masks: usize,
    pub records_with_semantic_masks: usize,
    pub mask_usage_rate: f32,
    pub semantic_mask_usage_rate: f32,
    pub mask_reliance_score: f32,
    pub style_behavior: String,
    pub records_with_shooting_metadata: usize,
    pub shooting_signature: redlnx_common::ShootingPreferenceSignature,
    pub model_path: String,
    pub model_exists: bool,
    pub adjustment_preview: StyleAdjustmentPreview,
    pub suggested_preview_candidates: Vec<PreviewCandidate>,
    pub mask_patterns: Vec<MaskPatternInfo>,
    /// The profile's own tags, shown by the end-of-training recap as is.
    pub tags: Vec<String>,
    /// Edit provenance: what the training saw and what it excluded.
    pub provenance: redlnx_common::ProvenanceSummary,
    pub errors: Vec<String>,
}

#[derive(serde::Serialize, Clone)]
pub struct PreviewCandidate {
    pub raw_path: String,
    pub score: f32,
    pub reason: String,
}

/// One trained member of a pack family — the signature or a collection.
/// `source_id` is the stable id the request declared, so a later join can
/// address exactly this collection instead of matching on a display name.
#[derive(serde::Serialize, Clone)]
pub struct PackStyleOutcome {
    /// What this member is: `source_id` cannot tell the signature from the
    /// black-and-white look, since neither carries one.
    pub role: crate::profiling_core::pack::PackMemberRole,
    pub source_id: Option<String>,
    pub member_count: usize,
    pub result: StyleProfilingResult,
}

/// What one pack transaction produced. `unique_deep_executed` counts the
/// identities that reached the extractor, not the sum over views.
#[derive(serde::Serialize, Clone)]
pub struct PackTrainingResult {
    pub pack_id: String,
    pub pack_name: String,
    pub signature: PackStyleOutcome,
    pub substyles: Vec<PackStyleOutcome>,
    pub unique_fast: usize,
    pub unique_deep_planned: usize,
    pub unique_deep_executed: usize,
    pub deep_cache_hits: usize,
    pub deep_cache_misses: usize,
    pub joined_existing_pack: bool,
    pub reused_evidence_samples: usize,
    pub materialize_seconds: f64,
    pub extract_seconds: f64,
    pub fit_seconds: f64,
    pub persist_seconds: f64,
}

/// The training state the backend owns, shared by the push event and the
/// read-only query. `stage_percentage` is `None` while a stage has no
/// denominator: the UI renders indeterminate, not the previous stage's number.
#[derive(serde::Serialize, Clone, Default)]
pub struct TrainingSnapshot {
    pub run_id: u64,
    pub status: String,
    pub phase: String,
    pub step: Option<String>,
    /// How long the current step has been running, measured by the backend.
    /// Stands in for a percentage when there is no denominator, and tells a
    /// stalled run from a slow one even for a surface mounted late.
    pub step_elapsed_seconds: Option<u64>,
    pub stage_processed: usize,
    pub stage_total: usize,
    pub stage_percentage: Option<f32>,
    pub current_file: Option<String>,
    pub current_raw_path: Option<String>,
    pub current_substyle: Option<String>,
    pub fit_index: usize,
    pub fit_total: usize,
    pub deep_processed: usize,
    pub deep_total: usize,
    pub deep_cached: usize,
    pub deep_selected: usize,
    pub deep_planned: usize,
    pub provider: Option<String>,
    pub workers: usize,
    pub throughput_per_second: Option<f64>,
    pub eta_seconds: Option<u64>,
    /// The look of the photos the deep pass has completed so far.
    pub adjustment_preview: Option<StyleAdjustmentPreview>,
    /// Scene labels of the same photos with their counts, most frequent first.
    pub deep_scenes: Vec<(String, usize)>,
    /// What the signature's fit learned once it ends: its photos and whether
    /// it fitted the light and the white-balance offsets.
    pub learned_photos: usize,
    pub learned_light: bool,
    pub learned_white: bool,
    /// Photos of the B&W profile's fit; 0 without one.
    pub learned_black_white: usize,
    pub error: Option<String>,
    pub result: Option<PackTrainingResult>,
    pub updated_at: i64,
}

#[derive(serde::Serialize)]
pub struct StyleExportBundle {
    pub format_version: u32,
    pub exported_at: String,
    pub style: redlnx_common::StyleProfile,
    pub model_file: Option<String>,
}

#[derive(serde::Serialize)]
pub struct StyleExportResult {
    pub output_path: String,
    pub model_copied: bool,
    pub model_source_path: Option<String>,
    pub model_export_path: Option<String>,
}
