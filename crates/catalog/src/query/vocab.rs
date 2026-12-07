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

//! Data-driven facet vocabulary from live catalog names and metadata.
//! The parser matches tokens against these values; a maker, camera or lens
//! the metadata spells several ways is one entry (`aliases`). Caching is the
//! caller's concern.

use std::collections::HashSet;

use super::aliases::{lens_key, make_label, model_label};
use crate::error::Result;
use crate::store::{FacetFilter, Store};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VocabCategory {
    Make,
    Model,
    Lens,
    Keyword,
}

/// The three facets a photo's metadata spells in more than one way.
const CAMERA_FACETS: [VocabCategory; 3] = [
    VocabCategory::Make,
    VocabCategory::Model,
    VocabCategory::Lens,
];

impl VocabCategory {
    /// The `metadata` column of a camera facet.
    fn column(self) -> Option<&'static str> {
        match self {
            Self::Make => Some("make"),
            Self::Model => Some("model"),
            Self::Lens => Some("lens"),
            Self::Keyword => None,
        }
    }

    /// What every spelling of one entry shares; `None` for a value that names
    /// nothing (a lens placeholder).
    fn key(self, value: &str) -> Option<String> {
        match self {
            Self::Make => Some(make_label(value).to_lowercase()),
            Self::Model => Some(model_label(value).to_lowercase()),
            Self::Lens => lens_key(value),
            Self::Keyword => Some(value.to_lowercase()),
        }
    }

    /// The name an entry is listed under, from its most used spelling.
    fn label(self, spelling: &str) -> String {
        match self {
            Self::Make => make_label(spelling),
            Self::Model => model_label(spelling),
            Self::Lens | Self::Keyword => spelling.trim().to_string(),
        }
    }

    fn value(self, facets: &FacetFilter) -> Option<&String> {
        match self {
            Self::Make => facets.make.as_ref(),
            Self::Model => facets.model.as_ref(),
            Self::Lens => facets.lens.as_ref(),
            Self::Keyword => None,
        }
    }

    fn spellings(self, facets: &mut FacetFilter) -> Option<&mut Vec<String>> {
        match self {
            Self::Make => Some(&mut facets.make_spellings),
            Self::Model => Some(&mut facets.model_spellings),
            Self::Lens => Some(&mut facets.lens_spellings),
            Self::Keyword => None,
        }
    }

    fn named_in(self, facets: &FacetFilter) -> bool {
        self.value(facets).is_some()
            || facets
                .any
                .iter()
                .chain(&facets.none)
                .any(|group| self.named_in(group))
    }
}

/// The stored spellings of `value`'s entry among `stored`; the value alone
/// when the catalog holds none, which then matches nothing.
fn spellings_of(category: VocabCategory, value: &str, stored: &[String]) -> Vec<String> {
    let Some(key) = category.key(value) else {
        return vec![value.to_string()];
    };
    let spellings: Vec<String> = stored
        .iter()
        .filter(|spelling| category.key(spelling).as_deref() == Some(key.as_str()))
        .cloned()
        .collect();
    if spellings.is_empty() {
        vec![value.to_string()]
    } else {
        spellings
    }
}

fn fill_spellings(facets: &mut FacetFilter, stored: &[Option<Vec<String>>; 3]) {
    for (category, stored) in CAMERA_FACETS.into_iter().zip(stored) {
        if let (Some(value), Some(stored)) = (category.value(facets).cloned(), stored)
            && let Some(spellings) = category.spellings(facets)
        {
            *spellings = spellings_of(category, &value, stored);
        }
    }
    for group in facets.any.iter_mut().chain(&mut facets.none) {
        fill_spellings(group, stored);
    }
}

impl Store {
    /// Names every stored spelling of the maker, camera and lens a query
    /// filters on, so one entry of the filter finds the photos written with
    /// any of them. Reads the catalog only for the facets the query sets.
    pub(crate) async fn resolve_camera_spellings(&self, facets: &mut FacetFilter) -> Result<()> {
        let mut stored: [Option<Vec<String>>; 3] = [None, None, None];
        for (slot, category) in stored.iter_mut().zip(CAMERA_FACETS) {
            if category.named_in(facets)
                && let Some(column) = category.column()
            {
                *slot = Some(distinct_metadata_values(self, column).await?);
            }
        }
        fill_spellings(facets, &stored);
        Ok(())
    }
}

#[derive(Debug, Clone, Default)]
pub struct FacetVocab {
    makes: Vec<String>,
    models: Vec<String>,
    lenses: Vec<String>,
    keywords: HashSet<String>,
}

/// One unique resolution: the category plus the exact stored value to filter
/// on (equality SQL keeps the metadata index usable).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VocabMatch {
    pub category: VocabCategory,
    pub value: String,
}

impl FacetVocab {
    pub fn new(
        makes: Vec<String>,
        models: Vec<String>,
        lenses: Vec<String>,
        keywords: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            makes,
            models,
            lenses,
            keywords: keywords
                .into_iter()
                .map(|keyword| keyword.to_lowercase())
                .collect(),
        }
    }

    pub async fn load(store: &Store) -> Result<Self> {
        Ok(Self::new(
            distinct_metadata_values(store, "make").await?,
            distinct_metadata_values(store, "model").await?,
            distinct_metadata_values(store, "lens").await?,
            distinct_keywords(store).await?,
        ))
    }

    /// Resolve a lowercase phrase: `Some(match)` only when it hits exactly one
    /// category and exactly one entry inside it, by the name the entry is
    /// listed under or by any of its stored spellings; any other outcome (no
    /// hit, two categories, two entries) is `None` and the token stays in the
    /// residual. A maker's name is the maker: writers repeat it in front of
    /// its cameras and lenses ("NIKON D750"), which does not make it ambiguous.
    pub(crate) fn resolve(&self, phrase: &str) -> Option<VocabMatch> {
        let mut unique: Option<VocabMatch> = None;
        for (category, values) in [
            (VocabCategory::Make, &self.makes),
            (VocabCategory::Model, &self.models),
            (VocabCategory::Lens, &self.lenses),
        ] {
            let entries = entries(category, values);
            let mut hits = entries.iter().filter(|(key, label)| {
                word_boundary_match(&label.to_lowercase(), phrase)
                    || values.iter().any(|value| {
                        category.key(value).as_deref() == Some(key.as_str())
                            && word_boundary_match(&value.to_lowercase(), phrase)
                    })
            });
            if let Some((_, label)) = hits.next() {
                if hits.next().is_some() || unique.is_some() {
                    return None;
                }
                unique = Some(VocabMatch {
                    category,
                    value: label.clone(),
                });
                if category == VocabCategory::Make {
                    break;
                }
            }
        }
        if self.keywords.contains(phrase) {
            if unique.is_some() {
                return None;
            }
            unique = Some(VocabMatch {
                category: VocabCategory::Keyword,
                value: phrase.to_string(),
            });
        }
        unique
    }

    /// The lists of the filter-composition UI: one name per maker, camera and
    /// lens, sorted, whatever the spellings the metadata holds.
    pub fn makes(&self) -> Vec<String> {
        listed(VocabCategory::Make, &self.makes)
    }

    pub fn models(&self) -> Vec<String> {
        listed(VocabCategory::Model, &self.models)
    }

    pub fn lenses(&self) -> Vec<String> {
        listed(VocabCategory::Lens, &self.lenses)
    }

    pub fn keywords_sorted(&self) -> Vec<String> {
        let mut keywords: Vec<String> = self.keywords.iter().cloned().collect();
        keywords.sort();
        keywords
    }
}

/// The entries of a category as (shared key, listed name): one per key, named
/// from the first spelling that has it. `values` come most used first, so a
/// lens is listed under the spelling most of its photos carry.
fn entries(category: VocabCategory, values: &[String]) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for value in values {
        let Some(key) = category.key(value) else {
            continue;
        };
        if !entries.iter().any(|(seen, _)| *seen == key) {
            entries.push((key, category.label(value)));
        }
    }
    entries
}

fn listed(category: VocabCategory, values: &[String]) -> Vec<String> {
    let mut labels: Vec<String> = entries(category, values)
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    labels.sort_by_key(|label| label.to_lowercase());
    labels
}

/// `phrase` occurs in `value_lower` with non-alphanumeric (or edge) chars on
/// both sides — "nikon" matches "nikon corporation" but not "nikonos".
fn word_boundary_match(value_lower: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    let mut search_from = 0;
    while let Some(offset) = value_lower[search_from..].find(phrase) {
        let start = search_from + offset;
        let end = start + phrase.len();
        let boundary_before = start == 0
            || !value_lower[..start]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let boundary_after = end == value_lower.len()
            || !value_lower[end..]
                .chars()
                .next()
                .is_some_and(char::is_alphanumeric);
        if boundary_before && boundary_after {
            return true;
        }
        search_from = end;
    }
    false
}

/// The distinct values of a metadata column, most used first.
async fn distinct_metadata_values(store: &Store, column: &str) -> Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {column} FROM metadata WHERE {column} IS NOT NULL \
         GROUP BY {column} ORDER BY COUNT(*) DESC, {column}",
    )))
    .fetch_all(&store.pool)
    .await?;
    Ok(rows.into_iter().map(|(value,)| value).collect())
}

async fn distinct_keywords(store: &Store) -> Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT LOWER(name) FROM keyword")
        .fetch_all(&store.pool)
        .await?;
    Ok(rows.into_iter().map(|(value,)| value).collect())
}
