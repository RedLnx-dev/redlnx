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

//! Family persistence: everything or nothing.
//!
//! Order is the contract. Evidence is written before the library, because a
//! crash between the two may leave unreferenced (and deduplicable) evidence,
//! but must never leave a library promising samples that were never stored.
//! The caller writes the family's evidence with
//! `evidence_store::update_evidence_file` before it takes the library lock,
//! so the archive rewrite never holds that lock, and passes the record count in.
//! The library is then written in one save, so no reader observes a pack with
//! a signature and no substyles.

use std::path::Path;

use redlnx_common::{StyleLibrary, StyleProfile};

use crate::logging::log_info;

use super::{PackFamily, PackMember, PackMemberRole, versions};

pub struct PackCommitPaths<'a> {
    pub style_library_path: &'a Path,
}

pub struct PackCommitOutcome {
    pub evidence_records: usize,
    pub activated: uuid::Uuid,
}

/// Commit `family` into `library` and save it. A commit that fails leaves
/// `library` as it was, so no later save of the library writes it.
pub fn commit_pack_family(
    family: &mut PackFamily,
    library: &mut StyleLibrary,
    paths: PackCommitPaths<'_>,
    evidence_records: usize,
) -> Result<PackCommitOutcome, String> {
    let before = library.clone();
    commit(family, library, paths, evidence_records).inspect_err(|_| *library = before)
}

fn commit(
    family: &mut PackFamily,
    library: &mut StyleLibrary,
    paths: PackCommitPaths<'_>,
    evidence_records: usize,
) -> Result<PackCommitOutcome, String> {
    let pack_id = family
        .signature
        .profile
        .pack_id
        .clone()
        .ok_or_else(|| "pack family has no pack id".to_string())?;

    let existing: Vec<Existing> = library
        .all_profiles()
        .into_iter()
        .filter(|profile| profile.pack_id.as_deref() == Some(pack_id.as_str()))
        .map(|profile| Existing {
            id: profile.id,
            is_default: profile.is_pack_default,
            source_id: profile.pack_source_id.clone(),
            name: profile.name.clone(),
        })
        .collect();

    let previous_signature = existing
        .iter()
        .find(|member| member.is_default)
        .map(|member| member.id);
    // A refit fits again a pack that is there: one deleted since its samples
    // were read is not brought back.
    if family.refit && previous_signature.is_none() {
        return Err("the pack is no longer in the style library".to_string());
    }
    let keep = if family.refit {
        Keep::Run
    } else {
        Keep::Identity
    };
    inherit(
        library,
        previous_signature,
        &mut family.signature.profile,
        keep,
    );
    family.signature.profile.is_pack_default = true;
    family.signature.profile.pack_source_id = None;

    let mut replaced: Vec<uuid::Uuid> = previous_signature.into_iter().collect();
    let refit = family.refit;
    family.substyles.retain_mut(|member| {
        let previous = existing
            .iter()
            .find(|style| style.is_replaced_by(member))
            .map(|style| style.id);
        // A refit adds no style: a member deleted since its samples were read
        // stays deleted.
        if refit && previous.is_none() {
            return false;
        }
        inherit(library, previous, &mut member.profile, keep);
        member.profile.is_pack_default = false;
        member.profile.pack_source_id = member.source_id.clone();
        replaced.extend(previous);
        true
    });

    for id in &replaced {
        library.remove_profile(*id);
    }
    // Exactly one default survives in a pack: any straggler from an older run
    // loses the flag rather than competing with the signature.
    for style in &existing {
        if replaced.contains(&style.id) {
            continue;
        }
        if let Some(profile) = library.get_profile_mut(style.id) {
            profile.is_pack_default = false;
        }
    }

    library.add_profile(family.signature.profile.clone());
    for member in &family.substyles {
        library.add_profile(member.profile.clone());
    }
    // A refit leaves the active style where the user put it. A training is
    // kept as a version before the library is written, so a library never
    // holds a training its versions lack.
    if !family.refit {
        library
            .set_active(family.signature.profile.id)
            .map_err(|error| format!("Failed to activate the pack signature: {error}"))?;
        versions::keep(
            paths.style_library_path,
            library,
            &pack_id,
            versions::Label::Training,
        )?;
    }
    library
        .save(paths.style_library_path)
        .map_err(|error| format!("Failed to save style library: {error}"))?;

    log_info(format!(
        "pack committed pack_id={} signature={} substyles={} evidence_records={}",
        pack_id,
        family.signature.profile.id,
        family.substyles.len(),
        evidence_records,
    ));

    Ok(PackCommitOutcome {
        evidence_records,
        activated: family.signature.profile.id,
    })
}

/// A style of the pack as the library holds it, to tell which one a fitted
/// member takes the place of.
struct Existing {
    id: uuid::Uuid,
    is_default: bool,
    source_id: Option<String>,
    name: String,
}

impl Existing {
    /// A collection replaces the style of its source id. The black-and-white
    /// look carries none: it replaces the style named as the pack names its
    /// look, so a variant, which has no source id either, is never taken for
    /// it.
    fn is_replaced_by(&self, member: &PackMember) -> bool {
        !self.is_default
            && match member.role {
                PackMemberRole::Signature => false,
                PackMemberRole::Collection => {
                    member.source_id.is_some() && self.source_id == member.source_id
                }
                PackMemberRole::BlackWhite => {
                    self.source_id.is_none() && self.name == member.profile.name
                }
            }
    }
}

/// How much of the style it replaces a fitted profile keeps.
#[derive(Clone, Copy, PartialEq)]
enum Keep {
    /// Its identity, not minted again: a cover the user chose belongs to the
    /// style, not to the run that last fitted it.
    Identity,
    /// And what the user named and adjusted on it, and what its training run
    /// measured: a refit reads the stored samples again, and no photo.
    Run,
}

fn inherit(
    library: &StyleLibrary,
    previous: Option<uuid::Uuid>,
    profile: &mut StyleProfile,
    keep: Keep,
) {
    let Some(previous) = previous.and_then(|id| library.get_profile(id)) else {
        return;
    };
    profile.id = previous.id;
    profile.created_at = previous.created_at.clone();
    profile.preview_image = previous.preview_image.clone();
    if keep == Keep::Identity {
        return;
    }
    profile.name = previous.name.clone();
    profile.description = previous.description.clone();
    profile.genre = previous.genre;
    profile.photographer_edit = previous.photographer_edit.clone();
    profile.learning_locked = previous.learning_locked;
    profile.smart_auto_off = previous.smart_auto_off;
    profile.training_info = previous.training_info.clone();
    profile.confidence = previous.confidence;
    profile.last_used = previous.last_used.clone();
}
