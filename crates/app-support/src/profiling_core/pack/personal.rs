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

//! The invisible style: the photographer's imprint over every trained style,
//! for the jobs none of them covers.
//!
//! One profile, fitted like any style over the stored samples of every pack,
//! but for the light offsets, which it does not fit: the automatic develop
//! decides the light on top of it. It lives in one file beside the style
//! library and never enters the library: the style list leaves it out, and
//! the Styles page shows it as the Personal Base, with the photographer's
//! edit, which every refresh keeps. The same file names the packs it was
//! fitted from, the styles trained on this machine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use redlnx_common::{PhotoGenre, STYLE_FIT_VERSION, StyleEdit, StyleLibrary, StyleProfile};
use serde::{Deserialize, Serialize};

use super::super::{evidence_store, service};
use super::views::{self, ViewFitInputs};

/// Pack id of the invisible style, in a plan and in the journal.
pub const PERSONAL_PACK_ID: &str = "personal";

const PERSONAL_FILE_NAME: &str = "personal-style.json";

fn personal_path(style_library_path: &Path) -> PathBuf {
    style_library_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(PERSONAL_FILE_NAME)
}

/// What a refresh stores.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stored {
    /// [`STYLE_FIT_VERSION`] of the fit that refreshed it; zero when no
    /// refresh stored anything.
    pub fit_version: u32,
    /// The invisible style; `None` when none could be fitted.
    pub profile: Option<StyleProfile>,
    /// The packs with samples in the evidence archive, which the invisible
    /// style is fitted from: the photographer's own styles. A style imported
    /// from another photographer has no sample here.
    pub own_packs: Vec<String>,
}

/// What the last refresh stored; the empty record when none ran.
pub fn stored(style_library_path: &Path) -> Result<Stored, String> {
    let path = personal_path(style_library_path);
    if !path.exists() {
        return Ok(Stored::default());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// The stored invisible style; `None` when none was fitted.
pub fn load(style_library_path: &Path) -> Result<Option<StyleProfile>, String> {
    Ok(stored(style_library_path)?.profile)
}

/// The decode dimension the invisible style applies at: the one of the
/// library's style trained on the most photos. `None` when the library holds
/// no trained style.
pub fn trained_dimension(library: &StyleLibrary) -> Option<u32> {
    library
        .all_profiles()
        .into_iter()
        .filter(|profile| profile.is_pack_default)
        .filter_map(|profile| profile.adaptive_model.as_ref())
        .max_by_key(|model| model.training_samples)
        .map(|model| model.feature_max_dimension)
}

/// One refresh at a time, from reading the library and the archive to writing
/// the file: the last one written read them last.
static REFRESH: Mutex<()> = Mutex::new(());

/// Refit the invisible style over the evidence archive and store it with the
/// packs the archive holds samples of, replacing what is there but the
/// photographer's edit of the style stored. Without a trained style in
/// `library` ([`trained_dimension`] is `None`) or without enough samples for
/// a fit, the style stored is "none". Returns whether a style is stored.
pub fn refresh(library: &Mutex<StyleLibrary>, style_library_path: &Path) -> Result<bool, String> {
    let _one = REFRESH.lock().unwrap_or_else(PoisonError::into_inner);
    let dimension = trained_dimension(&*library.lock().map_err(|e| e.to_string())?);
    let alter_ego_dir = style_library_path.parent().unwrap_or(Path::new("."));
    let records =
        evidence_store::evidence_records_if_present(&evidence_store::evidence_path(alter_ego_dir))?;
    let samples = evidence_store::active_pack_samples(&records, None);
    let own_packs: BTreeSet<String> = samples
        .iter()
        .filter_map(|record| record.pack_id.clone())
        .collect();
    let mut profile = dimension.and_then(|dimension| fit(&records, own_packs.len(), dimension));
    match stored(style_library_path) {
        Ok(previous) => {
            if let (Some(profile), Some(previous)) = (profile.as_mut(), previous.profile) {
                profile.photographer_edit = previous.photographer_edit;
            }
        }
        // A record that cannot be read is set aside, with the edit it held,
        // before a new one is written in its place.
        Err(error) => {
            crate::app_paths::set_aside_unreadable(&personal_path(style_library_path), &error)?;
        }
    }
    let stored = Stored {
        fit_version: STYLE_FIT_VERSION,
        profile,
        own_packs: own_packs.into_iter().collect(),
    };
    write(style_library_path, &stored)?;
    Ok(stored.profile.is_some())
}

/// Save the photographer's `edit` on the stored invisible style, `None`
/// restoring it as fitted; the style, `None` when none is stored.
pub fn set_edit(
    style_library_path: &Path,
    edit: Option<StyleEdit>,
) -> Result<Option<StyleProfile>, String> {
    let _one = REFRESH.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stored = stored(style_library_path)?;
    let Some(profile) = stored.profile.as_mut() else {
        return Ok(None);
    };
    profile.photographer_edit = edit;
    write(style_library_path, &stored)?;
    Ok(stored.profile)
}

fn write(style_library_path: &Path, stored: &Stored) -> Result<(), String> {
    let path = personal_path(style_library_path);
    redlnx_common::canonical_io::atomic_write_json(&path, stored)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn fit(
    records: &[evidence_store::EvidenceRecord],
    packs: usize,
    dimension: u32,
) -> Option<StyleProfile> {
    let corpus = views::stored_pack_corpus(records, None);
    let mut inputs = ViewFitInputs::default();
    let samples = inputs.extend_from_samples(corpus.iter().map(|stored| &stored.sample));
    // No light row, no light fit: the automatic develop decides the light on
    // top of this style.
    for sample in &mut inputs.regression_samples {
        sample.light = None;
    }
    let record_views: Vec<service::RecordView<'_>> = inputs
        .adjustments
        .iter()
        .map(|adjustments| service::RecordView {
            has_raw_path: true,
            adjustments,
        })
        .collect();
    let (profile, _) = service::fit_and_assemble(service::FitAssembleInputs {
        texts: service::SourceTexts {
            label: PERSONAL_PACK_ID,
            base_model_deep: "stored-samples",
            base_model_fast: "stored-samples",
            description_default: "Imprint over every trained style".to_string(),
            leading_specialties: Vec::new(),
            trailing_specialties: Vec::new(),
        },
        style_name: "Personal".to_string(),
        detected_genre: PhotoGenre::General,
        description: None,
        creator: None,
        pack_id: Some(PERSONAL_PACK_ID.to_string()),
        pack_name: None,
        is_pack_default: Some(true),
        run_deep_pass: true,
        union_source_count: packs,
        reused_model: None,
        profile_raw_dimension: dimension,
        total_fast: samples,
        successful: samples,
        failed: 0,
        records: record_views,
        accumulator: inputs.accumulator,
        regression_samples: inputs.regression_samples,
        profile_signatures: inputs.profile_signatures,
        preview_candidate_paths: Vec::new(),
        provenance_summary: Default::default(),
        source_selection_stats: Default::default(),
        deep: service::DeepRunCounters::default(),
        deep_exif_stats: inputs.deep_exif_stats,
        errors: Vec::new(),
        start: std::time::Instant::now(),
    });
    profile.adaptive_model.is_some().then_some(profile)
}
