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

//! Unified query IR: the one
//! object produced by the search bar, the filter panel and smart collections.
//! Facets restrict, the semantic residual orders; empty residual → the
//! relational-only executor (`Store::relational_query_page`), never the embedding
//! table. Persisted as jsonb, so the contract is frozen: additive fields only,
//! never renamed (`ir_version` bumps on breaking evolution).

mod aliases;
mod parser;
mod vocab;

pub use parser::parse_query;
pub use vocab::FacetVocab;

use crate::store::FacetFilter;

pub const DEFAULT_QUERY_LIMIT: i64 = 60;

/// Result ordering for the file block of a search. Not part
/// of the persisted `QueryIr`: a saved smart collection must not inherit a
/// transient view ordering, so the sort travels as a separate execution
/// parameter next to `limit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    Date,
    Name,
    Rating,
    Random,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortDir {
    Asc,
    #[default]
    Desc,
}

/// `seed` drives the deterministic random order (`Random` key): the same seed
/// yields the same permutation, so grow-on-scroll pagination stays stable
/// inside one shuffle; a re-shuffle is an explicit new seed from the UI.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SortSpec {
    pub key: SortKey,
    #[serde(default)]
    pub dir: SortDir,
    #[serde(default)]
    pub seed: i64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct QueryIr {
    pub ir_version: u32,
    pub facets: FacetFilter,
    pub residual_text: String,
    /// A bare word that names an existing keyword. Unlike `facets.keyword`
    /// (an exclusive filter, set only explicitly) it does not restrict: the
    /// word stays in `residual_text` and photos tagged with it are merged
    /// ahead of the semantic hits. Additive field, absent in older IRs.
    pub keyword_boost: Option<String>,
    /// The word of the typed text `facets.filename` was read from. A job
    /// identifier reads like a file name, so the photos whose IPTC fields hold
    /// the word are found beside the files it names. Persisted on saved smart
    /// collections so job-ID searches keep matching IPTC after reload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_word: Option<String>,
    pub limit: i64,
}

impl Default for QueryIr {
    fn default() -> Self {
        Self {
            ir_version: 1,
            facets: FacetFilter::default(),
            residual_text: String::new(),
            keyword_boost: None,
            name_word: None,
            limit: DEFAULT_QUERY_LIMIT,
        }
    }
}

impl QueryIr {
    /// Empty residual → relational path (capture_ts order, no embedding join).
    pub fn is_relational_only(&self) -> bool {
        self.residual_text.trim().is_empty()
    }

    /// Overlay explicitly-set facets (filter panel) over the parsed ones:
    /// an explicit `Some` always wins over the parser.
    pub fn merge_explicit(&mut self, explicit: &FacetFilter) {
        if explicit.keyword.is_some() {
            self.keyword_boost = None;
        }
        if explicit.filename.is_some() {
            self.name_word = None;
        }
        let parsed = &mut self.facets;
        macro_rules! overlay {
            ($($field:ident),+ $(,)?) => {$(
                if explicit.$field.is_some() {
                    parsed.$field = explicit.$field.clone();
                }
            )+};
        }
        overlay!(
            make,
            model,
            lens,
            focal_min,
            focal_max,
            iso_min,
            iso_max,
            aperture_min,
            aperture_max,
            capture_from,
            capture_to,
            pick,
            reject,
            color_label,
            keyword,
            person_id,
            collection_id,
            collection_exact,
            folder,
            folder_exact,
            filename,
            creator,
            city,
            caption,
            copyright,
            missing,
            source_id,
            captured_within,
            developed,
            located,
            workspace_id,
        );
        // Any explicit rating bound replaces the whole parsed rating range so
        // an explicit `<= 2` never collides with a parsed `>= 4`.
        if explicit.rating_min.is_some() || explicit.rating_max.is_some() {
            parsed.rating_min = explicit.rating_min;
            parsed.rating_max = explicit.rating_max;
        }
        if !explicit.any.is_empty() {
            parsed.any = explicit.any.clone();
        }
        if !explicit.none.is_empty() {
            parsed.none = explicit.none.clone();
        }
    }
}
