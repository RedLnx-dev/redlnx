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

//! Refit from the archive alone.
//!
//! A style keeps the generation of the fit that made it
//! ([`STYLE_FIT_VERSION`]). When the fit changes, the packs trained on this
//! machine are fitted again over the samples the evidence archive holds for
//! them, with the fit the training uses and no photo read. The family is the
//! one the library has: the signature over every stored sample of the pack,
//! each collection over the samples of its collection id, the black-and-white
//! look by the pack's own rule. The commit keeps what the photographer did to
//! each style and what its training run measured. A pack the archive holds no
//! sample of stays as it is, and so does a variant: it is a copy of a style,
//! with no samples of its own. So does a pack the photographer put back to
//! an older version: the archive still holds the samples of the newer one,
//! and a fit over them would undo that choice.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use redlnx_common::{AdaptiveRegressionModel, STYLE_FIT_VERSION, StyleLibrary, StyleProfile};

use crate::logging::log_error;

use super::super::{evidence_store, sample_dump::DumpedSample, service};
use super::driver::{FitSource, ViewSpec, fit_view};
use super::views::{self, ViewFitInputs};
use super::{
    PackCommitPaths, PackCounters, PackFamily, PackMemberRole, commit_pack_family, personal,
    versions,
};

/// The packs of the library with a signature an older fit made, which can be
/// fitted again: a pack back on an older version is left out
/// ([`versions::is_restored`]). Versions that cannot be read tell nothing of
/// the pack, which is then fitted like the others. They are read outside the
/// library lock.
fn stale_packs(
    library: &Mutex<StyleLibrary>,
    style_library_path: &Path,
) -> Result<Vec<String>, String> {
    let mut packs: Vec<(String, _)> = library
        .lock()
        .map_err(|e| e.to_string())?
        .all_profiles()
        .into_iter()
        .filter(|profile| profile.is_pack_default && profile.fit_version < STYLE_FIT_VERSION)
        .filter_map(|profile| {
            Some((
                profile.pack_id.clone()?,
                versions::signature_fitted_at([profile]),
            ))
        })
        .collect();
    packs.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
    packs.dedup_by(|(a, _), (b, _)| a == b);
    Ok(packs
        .into_iter()
        .filter(|(pack_id, fitted_at)| {
            match versions::is_restored(style_library_path, pack_id, *fitted_at) {
                Ok(restored) => !restored,
                Err(error) => {
                    log_error(format!("versions of pack {pack_id} not read: {error}"));
                    true
                }
            }
        })
        .map(|(pack_id, _)| pack_id)
        .collect())
}

/// Whether [`refit_stale`] has work: a pack trained on this machine was
/// fitted by an older fit, or the invisible style's record is not of this
/// fit (a record that cannot be read is set aside and written again by the
/// refresh). Reads
/// the library and that record, never the archive.
pub fn due(library: &Mutex<StyleLibrary>, style_library_path: &Path) -> Result<bool, String> {
    Ok(match personal::stored(style_library_path) {
        Ok(record) if record.fit_version >= STYLE_FIT_VERSION => {
            stale_packs(library, style_library_path)?
                .iter()
                .any(|pack_id| record.own_packs.contains(pack_id))
        }
        _ => true,
    })
}

/// Refit every pack an older fit made, each fitted and committed on its own,
/// the packs with the fewest stored samples first. Then refresh the invisible
/// style through [`personal::refresh`], which reads the archive again: a
/// pack deleted during the refit stays out of it. Returns how many packs were
/// refitted. The caller holds the run exclusivity of a training: the archive
/// and the packs must not change under the fit.
pub fn refit_stale(
    library: &Mutex<StyleLibrary>,
    style_library_path: &Path,
) -> Result<usize, String> {
    let alter_ego_dir = style_library_path.parent().unwrap_or(Path::new("."));
    let records =
        evidence_store::evidence_records_if_present(&evidence_store::evidence_path(alter_ego_dir))?;
    let mut packs = stale_packs(library, style_library_path)?;
    packs.sort_by_key(|pack_id| evidence_store::active_pack_samples(&records, Some(pack_id)).len());
    let mut refitted = 0;
    for pack_id in &packs {
        let styles: Vec<StyleProfile> = library
            .lock()
            .map_err(|e| e.to_string())?
            .all_profiles()
            .into_iter()
            .filter(|style| style.pack_id.as_deref() == Some(pack_id.as_str()))
            .cloned()
            .collect();
        let Some(mut family) = refit_family(pack_id, &styles, &records) else {
            continue;
        };
        let mut library = library.lock().map_err(|e| e.to_string())?;
        let paths = PackCommitPaths { style_library_path };
        match commit_pack_family(&mut family, &mut library, paths, records.len()) {
            Ok(_) => refitted += 1,
            Err(error) => log_error(format!("pack {pack_id} not refitted: {error}")),
        }
    }
    if let Err(error) = personal::refresh(library, style_library_path) {
        log_error(format!("invisible style not refreshed: {error}"));
    }
    Ok(refitted)
}

/// The black-and-white look of a pack: the style with no collection id named
/// as the pack names its look. A variant has no collection id either.
fn is_black_white_look(style: &StyleProfile) -> bool {
    !style.is_pack_default
        && style.pack_source_id.is_none()
        && style
            .pack_name
            .as_deref()
            .is_some_and(|pack_name| style.name == views::black_white_profile_name(pack_name))
}

/// The photos `style` was fitted on, drawn from the pack's stored corpus as
/// [`refit_family`] draws its views: the samples of its collection id for a
/// collection, the mono samples for the black-and-white look, every sample of
/// the pack for its signature and for a variant, which has none of its own.
/// Each photo once, in archive order; none for a style outside a pack.
pub fn trained_photos(
    records: &[evidence_store::EvidenceRecord],
    style: &StyleProfile,
) -> Vec<String> {
    let Some(pack_id) = style.pack_id.as_deref() else {
        return Vec::new();
    };
    let black_white = is_black_white_look(style);
    let mut seen = HashSet::new();
    views::stored_pack_corpus(records, Some(pack_id))
        .into_iter()
        .filter(|stored| match style.pack_source_id.as_ref() {
            Some(source_id) => stored.collection_source_ids.contains(source_id),
            None if black_white => views::is_mono(&stored.sample.adjustments),
            None => true,
        })
        .map(|stored| stored.sample.raw_path)
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// The family of one pack as the library has it (`styles`), fitted again over
/// the pack's stored samples. `None` when the archive holds none of them.
fn refit_family(
    pack_id: &str,
    styles: &[StyleProfile],
    records: &[evidence_store::EvidenceRecord],
) -> Option<PackFamily> {
    let stored = views::stored_pack_corpus(records, Some(pack_id));
    let previous_signature = styles.iter().find(|style| style.is_pack_default)?;
    if stored.is_empty() {
        return None;
    }
    // The decode dimension the stored samples were extracted at is the one
    // the pack's models carry; zero, the model's own "not recorded", when the
    // pack has no model.
    let dimension = styles
        .iter()
        .filter_map(|style| style.adaptive_model.as_ref())
        .map(|model| model.feature_max_dimension)
        .max()
        .unwrap_or(0);
    let started = std::time::Instant::now();
    // The words and the figures of the run are the previous style's: the
    // commit keeps them, and what is passed here only labels the log.
    let source =
        |previous: &StyleProfile, reused_model: Option<AdaptiveRegressionModel>| FitSource {
            texts: service::SourceTexts {
                label: "refit",
                base_model_deep: "stored-samples",
                base_model_fast: "stored-samples",
                description_default: String::new(),
                leading_specialties: Vec::new(),
                trailing_specialties: Vec::new(),
            },
            detected_genre: previous.genre,
            description: previous.description.clone(),
            creator: previous.creator.clone(),
            pack_id: pack_id.to_string(),
            pack_name: previous.pack_name.clone(),
            run_deep_pass: true,
            profile_raw_dimension: dimension,
            selection_stats: Default::default(),
            deep: Default::default(),
            provenance_summary: Default::default(),
            started,
            reused_model,
        };
    // A view over stored samples: `members` index the stored corpus.
    let view = |role: PackMemberRole, previous: &StyleProfile, members: Vec<usize>| ViewSpec {
        role,
        source_id: previous.pack_source_id.clone(),
        name: previous.name.clone(),
        genre: None,
        members,
        union_source_count: 1,
    };
    let inputs_of = |view: &ViewSpec| {
        let mut inputs = ViewFitInputs::default();
        inputs.extend_from_samples(view.members.iter().map(|index| &stored[*index].sample));
        inputs
    };

    let signature_view = view(
        PackMemberRole::Signature,
        previous_signature,
        (0..stored.len()).collect(),
    );
    let signature = fit_view(
        &signature_view,
        inputs_of(&signature_view),
        source(previous_signature, None),
    );

    let mut substyles = Vec::new();
    for previous in styles {
        let Some(source_id) = previous.pack_source_id.as_ref() else {
            continue;
        };
        let members: Vec<usize> = (0..stored.len())
            .filter(|index| stored[*index].collection_source_ids.contains(source_id))
            .collect();
        if members.is_empty() {
            continue;
        }
        let collection = view(PackMemberRole::Collection, previous, members);
        // A collection over exactly the signature's samples has its fit.
        let reused_model = signature_view
            .fits_like(&collection)
            .then(|| signature.profile.adaptive_model.clone())
            .flatten();
        substyles.push(fit_view(
            &collection,
            inputs_of(&collection),
            source(previous, reused_model),
        ));
    }
    if let Some(previous) = styles.iter().find(|style| is_black_white_look(style)) {
        let population: Vec<DumpedSample> =
            stored.iter().map(|sample| sample.sample.clone()).collect();
        let material = views::BlackWhiteMaterial {
            mono_view: &[],
            signature: &[],
            carried: &population,
        };
        if let Some(mono) = views::finalize_black_white(material) {
            let members = (0..stored.len())
                .filter(|index| views::is_mono(&stored[*index].sample.adjustments))
                .collect();
            let look = view(PackMemberRole::BlackWhite, previous, members);
            substyles.push(fit_view(&look, mono, source(previous, None)));
        }
    }

    Some(PackFamily {
        refit: true,
        signature,
        substyles,
        evidence: Vec::new(),
        provenance_summary: Default::default(),
        counters: PackCounters::default(),
    })
}
