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

// Path helpers and runtime-settings persistence live in `redlnx_app::app_paths`
// for the headless bins too; re-exported for `crate::state::…` callers.
pub use redlnx_app::app_paths::{
    default_app_config_dir, default_app_data_dir, default_log_file_path,
    default_runtime_assets_dir, default_runtime_settings_path, default_style_library_path,
    load_runtime_settings, resolve_style_model_path, save_runtime_settings,
};
use redlnx_app::runtime_setup::apply_runtime_settings_environment;
use redlnx_app::types::RuntimeSettings;
use redlnx_common::StyleLibrary;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

pub struct AppState {
    pub style_library: Mutex<StyleLibrary>,
    pub style_library_path: std::path::PathBuf,
    pub runtime_settings: Mutex<RuntimeSettings>,
    pub runtime_settings_path: std::path::PathBuf,
    nr_plan: Mutex<Arc<redlnx_render::nr_execution::NrExecutionPlan>>,
    pub profiling_cancelled: AtomicBool,
    pub profiling_paused: AtomicBool,
    pub profiling_in_progress: AtomicBool,
    /// Manual Edit session slot (one photo open at a time). Holds the decoded
    /// RAW linear frame so slider edits skip the decode; the frontend owns the
    /// adjustments.
    pub manual_edit: crate::tauri_commands::manual_edit::ManualEditState,
    /// The RenderSession actor of the open develop photo, the only path from
    /// the UI to the interactive render. One per photo: `open_render_session`
    /// closes the previous one and swaps it whole.
    pub(crate) render_session: crate::tauri_commands::render_session::RenderSessionSlot,
    /// The webview's single raw frame channel. Registered once by
    /// `subscribe_render_frames` and replaced on a webview reload; every
    /// rendered JPEG leaves through it as a binary envelope.
    pub(crate) frame_sink: crate::tauri_commands::render_frame_channel::FrameSink,
    /// The last edit-state snapshot the client published (`set_render_state`).
    /// Session-side changes that finish out of band (a mask producer binding
    /// rasters) re-publish it so the photo repaints without new input.
    pub(crate) last_develop_state:
        Mutex<Option<crate::tauri_commands::render_session::DevelopEditState>>,
    #[cfg(feature = "gpu")]
    pub native_preview: crate::native_preview_presenter::PresenterOwner,
    /// What the Scopes panel draws, and the newest buckets awaiting it; kept
    /// apart from the photo transport (see `tauri_commands::scope_readout`).
    pub(crate) scopes: crate::tauri_commands::scope_readout::ScopeReadoutState,
    /// Decoded frames of the develop neighbours, produced ahead of a
    /// navigation. Outside the session: the next session claims them at open.
    pub(crate) develop_prefetch: crate::tauri_commands::develop_prefetch::DecodedFrameStore,
    /// Latest-wins identity and serial admission for the non-cancellable RAW
    /// decode that runs before a render session exists.
    pub(crate) develop_navigation: crate::tauri_commands::develop_navigation::DevelopNavigation,
    /// The loaded look prior (the user's extracted style). Global: it applies
    /// across photos, unlike the per-photo session. `None` until the user
    /// loads an `alter_ego.json` via `load_style_look`.
    pub(crate) mood_look: crate::tauri_commands::mood_look::StyleLookState,
    /// Look-pack registry (bundled t3mujin + user packs), scanned at startup
    /// and replaced after a LUT import; looks resolve from each photo's
    /// adjustments. Read through [`AppState::pack_looks`].
    pub(crate) pack_looks: std::sync::RwLock<std::sync::Arc<redlnx_render::PackRegistry>>,
    /// Legacy session slot for imported styles whose cubes are outside the registry.
    pub(crate) active_pack_look: Mutex<Option<crate::tauri_commands::look_packs::ActivePackLook>>,
    /// Which colour tables graded the last settled develop frame, published by
    /// the render that composed them so it describes the frame on screen.
    pub(crate) colour_tables: crate::tauri_commands::colour_tables::ColourTableState,
}

impl Default for AppState {
    fn default() -> Self {
        let style_library_path = default_style_library_path();
        let runtime_settings_path = default_runtime_settings_path();
        if let Some(parent) = style_library_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Some(parent) = runtime_settings_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let (mut style_library, salvaged) = if style_library_path.exists() {
            load_style_library(&style_library_path)
        } else {
            (StyleLibrary::new(), false)
        };

        // The whole library is rewritten only when its built-ins changed or
        // it was salvaged from a file set aside. Without a catalog the
        // presets live in memory until one is opened.
        if (style_library.upsert_built_in_presets() || salvaged)
            && redlnx_app::catalog_dir::root().is_some()
        {
            let _ = style_library.save(&style_library_path);
        }

        let runtime_settings = load_runtime_settings(&runtime_settings_path);
        let nr_plan = Arc::new(redlnx_app::runtime_setup::build_nr_execution_plan(
            &runtime_settings,
        ));
        apply_runtime_settings_environment(&runtime_settings);
        // The Governor mirrors the settings from boot: jobs take their quota
        // from it instead of reading workers/batch themselves.
        redlnx_app::governor::governor().configure(
            redlnx_app::governor::GovernorSettings::from_runtime(&runtime_settings),
        );

        Self {
            style_library: Mutex::new(style_library),
            style_library_path,
            runtime_settings: Mutex::new(runtime_settings),
            runtime_settings_path,
            nr_plan: Mutex::new(nr_plan),
            profiling_cancelled: AtomicBool::new(false),
            profiling_paused: AtomicBool::new(false),
            profiling_in_progress: AtomicBool::new(false),
            manual_edit: crate::tauri_commands::manual_edit::ManualEditState::default(),
            render_session: Mutex::new(None),
            frame_sink: Default::default(),
            last_develop_state: Mutex::new(None),
            #[cfg(feature = "gpu")]
            native_preview: Default::default(),
            scopes: Default::default(),
            develop_prefetch: Default::default(),
            develop_navigation: Default::default(),
            mood_look: Mutex::new(None),
            pack_looks: std::sync::RwLock::new(crate::tauri_commands::look_packs::load_registry()),
            active_pack_look: Mutex::new(None),
            colour_tables: Default::default(),
        }
    }
}

/// The style library saved at `path`, and whether it was salvaged from a file
/// set aside and must be saved anew. A file that does not read is never saved
/// over: one that does not parse is set aside
/// ([`redlnx_app::app_paths::set_aside_unreadable`]) and its profiles that
/// still read are kept; one that cannot be read, or set aside, stays as it is
/// and the session's library refuses to save over it.
fn load_style_library(path: &std::path::Path) -> (StyleLibrary, bool) {
    let refused = |reason: String| {
        redlnx_app::logging::log_error(format!("style library not loaded: {reason}"));
        redlnx_app::command_support::security_block::record_unreadable(path, None, &reason);
        let mut library = StyleLibrary::new();
        library.refuse_saves(reason);
        (library, false)
    };
    match StyleLibrary::load(&path.to_path_buf()) {
        Ok(library) if !library.is_empty() => (library, false),
        Ok(_) => (StyleLibrary::new(), false),
        Err(redlnx_common::PhotoStyleError::Io(error)) => {
            refused(format!("{}: {error}", path.display()))
        }
        Err(error) => {
            let (library, reason) = match StyleLibrary::salvage(path) {
                Some((library, unread)) => (library, format!("{error}; {unread} styles unread")),
                None => (StyleLibrary::new(), error.to_string()),
            };
            match redlnx_app::app_paths::set_aside_unreadable(path, &reason) {
                Ok(_) => (library, true),
                Err(not_set_aside) => refused(not_set_aside),
            }
        }
    }
}

impl AppState {
    pub fn nr_plan(&self) -> Arc<redlnx_render::nr_execution::NrExecutionPlan> {
        use redlnx_render::nr_execution::AdapterVendor;
        #[cfg(feature = "gpu")]
        let warm = redlnx_render::gpu::probe::adapter_snapshot_warm().is_some();
        #[cfg(not(feature = "gpu"))]
        let warm = false;
        let mut plan = self
            .nr_plan
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if warm && plan.adapter.vendor == AdapterVendor::Unavailable {
            let settings = self
                .runtime_settings
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            *plan = Arc::new(redlnx_app::runtime_setup::build_nr_execution_plan(
                &settings,
            ));
        }
        plan.clone()
    }

    /// The look-pack registry as of now: a LUT import swaps it whole.
    pub(crate) fn pack_looks(&self) -> std::sync::Arc<redlnx_render::PackRegistry> {
        self.pack_looks
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Where the collateral this session writes must land. Read live from the
    /// settings so a change in Settings applies to the very next save.
    pub fn collateral_placement(&self) -> Result<redlnx_catalog::CollateralPlacement, String> {
        let settings = self
            .runtime_settings
            .lock()
            .map_err(|error| error.to_string())?;
        Ok(redlnx_app::collateral::placement(&settings))
    }
}
