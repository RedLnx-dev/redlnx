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

//! The index of the photos' IPTC fields. The photo's XMP owns them: a row
//! repeats what it holds, for search and exports to read. Only the fields of an
//! imported lrcat, or of a duplicate merged into the photo, live here alone
//! (`in_xmp = false`) until the photo's first edit writes them to its sidecar.

use std::collections::{HashMap, HashSet};

use redlnx_xmp::IptcFields;
use sqlx::{PgConnection, Postgres, QueryBuilder, types::Json};
use uuid::Uuid;

use crate::error::Result;
use crate::path_text::canonical_path_text;
use crate::store::{
    FacetFilter, PHOTO_KINDS_SQL, QUERY_LIMIT_CAP, Store, push_facet_conditions,
    push_stacked_exclusion,
};

/// `job_policy` stage key for the background `.lrcat` compressed-XMP & IPTC pass.
pub const IPTC_BACKFILL_STAGE: &str = "iptc:lrcat_xmp";

/// `ingest_status` stage of a photo whose XMP the index has read. An import
/// reads it as it registers the photo; this marks the ones registered before
/// the index, or from an lrcat.
const IPTC_XMP_STAGE: &str = "iptc:xmp";

/// The fields a free-text search reads, by key. Copyright stays on its own
/// typed filter (`copyright:`) so repeated copyright notices do not drown out
/// semantic results.
const SEARCHED: [&str; 13] = [
    "title",
    "headline",
    "caption",
    "altText",
    "extDescr",
    "creator",
    "persons",
    "event",
    "sublocation",
    "city",
    "state",
    "country",
    "jobId",
];

/// Upper bound on any single indexed token so a space-less string stays small.
const WORD_CHARS: usize = 100;
/// Bounds on the derived `pg_trgm` text columns: full values live losslessly
/// in `fields jsonb`, while indexed text stays bounded even on 100 KB captions.
const SEARCH_TEXT_MAX_CHARS: usize = 4096;
const SHORT_FIELD_MAX_CHARS: usize = 512;
const BATCH_CHUNK: usize = 1000;

/// Control characters PostgreSQL `jsonb`/`text` or XML 1.0 reject (including
/// NUL bytes `\0`).
fn is_invalid_iptc_char(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) || matches!(c, '\u{fffe}' | '\u{ffff}')
}

/// Sanitize IPTC field keys and values before persisting to PostgreSQL `jsonb`
/// or `text`: strips NUL bytes and XML-invalid controls, trims, drops empties.
pub(crate) fn sanitize_fields(fields: &IptcFields) -> IptcFields {
    fields
        .iter()
        .filter_map(|(key, value)| {
            let key = key.replace(is_invalid_iptc_char, "");
            let key = key.trim();
            if key.is_empty() {
                return None;
            }
            let cleaned = value.replace(is_invalid_iptc_char, "");
            let cleaned = cleaned.trim();
            (!cleaned.is_empty()).then(|| (key.to_string(), cleaned.to_string()))
        })
        .collect()
}

/// Word characters for tokenization: letters, digits and Unicode combining
/// marks (so macOS NFD accented sequences stay intact until PostgreSQL
/// normalizes them to NFC).
pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(
            c,
            '\u{0300}'..='\u{036F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{1DC0}'..='\u{1DFF}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{FE20}'..='\u{FE2F}'
        )
}

/// Distinct lowercased word tokens of `text`, preserving first-seen order.
pub(crate) fn query_words(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in text.split(|c: char| !is_word_char(c)) {
        if part.is_empty() {
            continue;
        }
        let word: String = part.to_lowercase().chars().take(WORD_CHARS).collect();
        if !word.is_empty() && seen.insert(word.clone()) {
            out.push(word);
        }
    }
    out
}

/// Space-prefixed, length-capped token string for `pg_trgm` GIN partial-word
/// matching (`LIKE '% term%'`). Leading space anchors even 1- and 2-character
/// word prefixes in `pg_trgm`. Empty when `text` has no words (so partial
/// indexes `WHERE col <> ''` skip empty fields).
fn index_text(text: &str, max_chars: usize) -> String {
    let words = query_words(text);
    if words.is_empty() || max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut chars_used = 0usize;
    for word in words {
        let len = word.chars().count();
        if chars_used == 0 {
            let take = len.min(max_chars.saturating_sub(1));
            if take == 0 {
                break;
            }
            out.push(' ');
            out.extend(word.chars().take(take));
            chars_used = 1 + take;
        } else if chars_used + 1 + len <= max_chars {
            out.push(' ');
            out.push_str(&word);
            chars_used += 1 + len;
        } else {
            break;
        }
    }
    out
}

pub(crate) struct IptcIndexColumns {
    pub search_text: String,
    pub creator: String,
    pub city: String,
    pub caption: String,
    pub copyright: String,
}

pub(crate) fn index_columns(fields: &IptcFields) -> IptcIndexColumns {
    let searched: Vec<&str> = SEARCHED
        .iter()
        .filter_map(|key| fields.get(*key).map(String::as_str))
        .collect();
    IptcIndexColumns {
        search_text: index_text(&searched.join(" "), SEARCH_TEXT_MAX_CHARS),
        creator: fields
            .get("creator")
            .map(|value| index_text(value, SHORT_FIELD_MAX_CHARS))
            .unwrap_or_default(),
        city: fields
            .get("city")
            .map(|value| index_text(value, SHORT_FIELD_MAX_CHARS))
            .unwrap_or_default(),
        caption: fields
            .get("caption")
            .map(|value| index_text(value, SEARCH_TEXT_MAX_CHARS))
            .unwrap_or_default(),
        copyright: fields
            .get("copyright")
            .map(|value| index_text(value, SHORT_FIELD_MAX_CHARS))
            .unwrap_or_default(),
    }
}

fn like_escape(term: &str) -> String {
    term.replace('#', "##")
        .replace('%', "#%")
        .replace('_', "#_")
}

/// Append `pg_trgm`-indexed partial-word predicates on `alias.column` for each
/// token in `terms`. Includes `<> ''` so PostgreSQL matches the partial index.
pub(crate) fn push_iptc_column_terms(
    builder: &mut QueryBuilder<Postgres>,
    alias: &str,
    column: &str,
    terms: &[String],
) {
    builder.push(format!(" AND {alias}.{column} <> ''"));
    for term in terms {
        builder.push(format!(" AND {alias}.{column} LIKE normalize("));
        builder.push_bind(format!("% {}%", like_escape(term)));
        builder.push(", NFC) ESCAPE '#'");
    }
}

/// Append a correlated `EXISTS` predicate on `iptc.<column>` for a typed field
/// filter (`creator:`, `city:`, `caption:`, `copyright:`).
pub(crate) fn push_iptc_field_condition(
    builder: &mut QueryBuilder<Postgres>,
    asset_id_expr: &str,
    column: &str,
    needle: &str,
) {
    let terms = query_words(needle);
    if terms.is_empty() {
        builder.push(" AND FALSE");
        return;
    }
    builder.push(" AND EXISTS (SELECT 1 FROM iptc ipf WHERE ipf.asset_id = ");
    builder.push(asset_id_expr);
    push_iptc_column_terms(builder, "ipf", column, &terms);
    builder.push(")");
}

/// Append an `OR EXISTS` branch on `iptc.search_text` beside a filename lookup
/// for job-identifier words (`QueryIr::name_word`).
pub(crate) fn push_iptc_filename_or(
    builder: &mut QueryBuilder<Postgres>,
    asset_id_expr: &str,
    word: &str,
) -> bool {
    let terms = query_words(word);
    if terms.is_empty() {
        return false;
    }
    builder.push(" OR EXISTS (SELECT 1 FROM iptc ifn WHERE ifn.asset_id = ");
    builder.push(asset_id_expr);
    push_iptc_column_terms(builder, "ifn", "search_text", &terms);
    builder.push(")");
    true
}

/// The fields the catalog holds of a photo.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredIptc {
    pub fields: IptcFields,
    /// The photo's XMP holds them; `false` until an edit writes them there.
    pub in_xmp: bool,
}

/// One imported `.lrcat` source whose background IPTC pass has pending work.
#[derive(Debug, Clone)]
pub struct IptcBackfillSource {
    pub id: Uuid,
    pub label: String,
    pub path: String,
    pub cursor: i64,
}

/// Live progress snapshot of the background `.lrcat` IPTC pass.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IptcBackfillProgress {
    pub phase: String,
    pub sources_done: usize,
    pub sources_total: usize,
    pub scanned: usize,
    pub updated: usize,
    pub deferred: usize,
}

macro_rules! insert_iptc {
    ($on_conflict:literal) => {
        concat!(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             VALUES ($1, $2, normalize($3, NFC), normalize($4, NFC), normalize($5, NFC), \
                     normalize($6, NFC), normalize($7, NFC), true) \
             ON CONFLICT (asset_id) DO ",
            $on_conflict
        )
    };
}

/// Index `fields`, read from the photo's XMP, in place of what was stored.
pub(crate) async fn index(
    conn: &mut PgConnection,
    asset_id: Uuid,
    fields: &IptcFields,
) -> Result<()> {
    const REPLACE: &str = insert_iptc!(
        "UPDATE \
         SET fields = EXCLUDED.fields, search_text = EXCLUDED.search_text, \
             creator = EXCLUDED.creator, city = EXCLUDED.city, \
             caption = EXCLUDED.caption, copyright = EXCLUDED.copyright, \
             in_xmp = true"
    );
    insert(conn, REPLACE, asset_id, fields).await
}

async fn insert(
    conn: &mut PgConnection,
    statement: &'static str,
    asset_id: Uuid,
    fields: &IptcFields,
) -> Result<()> {
    let clean = sanitize_fields(fields);
    let cols = index_columns(&clean);
    sqlx::query(statement)
        .bind(asset_id)
        .bind(Json(&clean))
        .bind(&cols.search_text)
        .bind(&cols.creator)
        .bind(&cols.city)
        .bind(&cols.caption)
        .bind(&cols.copyright)
        .execute(conn)
        .await?;
    Ok(())
}

/// Bulk upsert rows with `in_xmp = false`, refusing to overwrite any row where
/// `iptc.in_xmp` is already true. Caller must pass distinct `asset_id`s.
pub(crate) async fn upsert_batch_if_not_xmp(
    conn: &mut PgConnection,
    rows: &[(Uuid, IptcFields)],
) -> Result<u64> {
    let mut written = 0u64;
    for chunk in rows.chunks(BATCH_CHUNK) {
        let mut ids = Vec::with_capacity(chunk.len());
        let mut jsons = Vec::with_capacity(chunk.len());
        let mut search_texts = Vec::with_capacity(chunk.len());
        let mut creators = Vec::with_capacity(chunk.len());
        let mut cities = Vec::with_capacity(chunk.len());
        let mut captions = Vec::with_capacity(chunk.len());
        let mut copyrights = Vec::with_capacity(chunk.len());
        for (asset_id, fields) in chunk {
            let clean = sanitize_fields(fields);
            let cols = index_columns(&clean);
            ids.push(*asset_id);
            jsons.push(serde_json::to_value(&clean)?);
            search_texts.push(cols.search_text);
            creators.push(cols.creator);
            cities.push(cols.city);
            captions.push(cols.caption);
            copyrights.push(cols.copyright);
        }
        written += sqlx::query(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             SELECT v.asset_id, v.fields, \
                    normalize(v.search_text, NFC), normalize(v.creator, NFC), \
                    normalize(v.city, NFC), normalize(v.caption, NFC), \
                    normalize(v.copyright, NFC), false \
             FROM unnest($1::uuid[], $2::jsonb[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[]) \
                  AS v(asset_id, fields, search_text, creator, city, caption, copyright) \
             ON CONFLICT (asset_id) DO UPDATE SET \
                 fields = EXCLUDED.fields, \
                 search_text = EXCLUDED.search_text, \
                 creator = EXCLUDED.creator, \
                 city = EXCLUDED.city, \
                 caption = EXCLUDED.caption, \
                 copyright = EXCLUDED.copyright \
             WHERE NOT iptc.in_xmp",
        )
        .bind(&ids)
        .bind(&jsons)
        .bind(&search_texts)
        .bind(&creators)
        .bind(&cities)
        .bind(&captions)
        .bind(&copyrights)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    }
    Ok(written)
}

/// Bulk upsert rows with an explicit `in_xmp` per row (used by sync and undo).
/// Caller must pass distinct `asset_id`s.
pub(crate) async fn upsert_batch_exact(
    conn: &mut PgConnection,
    rows: &[(Uuid, IptcFields, bool)],
) -> Result<u64> {
    let mut written = 0u64;
    for chunk in rows.chunks(BATCH_CHUNK) {
        let mut ids = Vec::with_capacity(chunk.len());
        let mut jsons = Vec::with_capacity(chunk.len());
        let mut search_texts = Vec::with_capacity(chunk.len());
        let mut creators = Vec::with_capacity(chunk.len());
        let mut cities = Vec::with_capacity(chunk.len());
        let mut captions = Vec::with_capacity(chunk.len());
        let mut copyrights = Vec::with_capacity(chunk.len());
        let mut flags = Vec::with_capacity(chunk.len());
        for (asset_id, fields, in_xmp) in chunk {
            let clean = sanitize_fields(fields);
            let cols = index_columns(&clean);
            ids.push(*asset_id);
            jsons.push(serde_json::to_value(&clean)?);
            search_texts.push(cols.search_text);
            creators.push(cols.creator);
            cities.push(cols.city);
            captions.push(cols.caption);
            copyrights.push(cols.copyright);
            flags.push(*in_xmp);
        }
        written += sqlx::query(
            "INSERT INTO iptc (asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             SELECT v.asset_id, v.fields, \
                    normalize(v.search_text, NFC), normalize(v.creator, NFC), \
                    normalize(v.city, NFC), normalize(v.caption, NFC), \
                    normalize(v.copyright, NFC), v.in_xmp \
             FROM unnest($1::uuid[], $2::jsonb[], $3::text[], $4::text[], $5::text[], $6::text[], $7::text[], $8::boolean[]) \
                  AS v(asset_id, fields, search_text, creator, city, caption, copyright, in_xmp) \
             ON CONFLICT (asset_id) DO UPDATE SET \
                 fields = EXCLUDED.fields, \
                 search_text = EXCLUDED.search_text, \
                 creator = EXCLUDED.creator, \
                 city = EXCLUDED.city, \
                 caption = EXCLUDED.caption, \
                 copyright = EXCLUDED.copyright, \
                 in_xmp = EXCLUDED.in_xmp",
        )
        .bind(&ids)
        .bind(&jsons)
        .bind(&search_texts)
        .bind(&creators)
        .bind(&cities)
        .bind(&captions)
        .bind(&copyrights)
        .bind(&flags)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    }
    Ok(written)
}

impl Store {
    /// What the catalog holds of each of `asset_ids`. A photo it holds nothing
    /// of is absent from the map.
    pub async fn stored_iptc(&self, asset_ids: &[Uuid]) -> Result<HashMap<Uuid, StoredIptc>> {
        if asset_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut out = HashMap::new();
        for chunk in asset_ids.chunks(50_000) {
            let rows: Vec<(Uuid, Json<IptcFields>, bool)> = sqlx::query_as(
                "SELECT asset_id, fields, in_xmp FROM iptc WHERE asset_id = ANY($1)",
            )
            .bind(chunk)
            .fetch_all(&self.pool)
            .await?;
            out.extend(
                rows.into_iter().map(|(asset_id, Json(fields), in_xmp)| {
                    (asset_id, StoredIptc { fields, in_xmp })
                }),
            );
        }
        Ok(out)
    }

    /// Catalog-only IPTC fields (`in_xmp = false`) for every requested path, in
    /// one batch query for an export run. Keyed by the caller's path strings.
    pub async fn catalog_only_iptc_for_paths(
        &self,
        paths: &[String],
    ) -> Result<HashMap<String, IptcFields>> {
        if paths.is_empty() {
            return Ok(HashMap::new());
        }
        let canonical: Vec<String> = paths.iter().map(|path| canonical_path_text(path)).collect();
        let rows: Vec<(String, Json<IptcFields>)> = sqlx::query_as(
            "SELECT f.path, i.fields \
             FROM file f \
             JOIN iptc i ON i.asset_id = f.asset_id \
             WHERE f.path = ANY($1) AND NOT i.in_xmp AND i.fields <> '{}'::jsonb",
        )
        .bind(&canonical)
        .fetch_all(&self.pool)
        .await?;
        let by_canonical: HashMap<String, IptcFields> = rows
            .into_iter()
            .map(|(path, Json(fields))| (path, fields))
            .collect();
        let mut resolved = HashMap::with_capacity(by_canonical.len());
        let mut unmatched_non_ascii = Vec::new();
        for (requested, canon) in paths.iter().zip(&canonical) {
            if let Some(fields) = by_canonical.get(canon) {
                resolved.insert(requested.clone(), fields.clone());
            } else if !canon.is_ascii() {
                unmatched_non_ascii.push((requested, canon));
            }
        }
        // Secondary NFC fallback only for non-ASCII paths that missed exact
        // match (e.g. macOS NFD stored path looked up with NFC spelling).
        if !unmatched_non_ascii.is_empty() {
            let needles: Vec<String> = unmatched_non_ascii
                .iter()
                .map(|(_, canon)| (*canon).clone())
                .collect();
            let nfc_rows: Vec<(String, Json<IptcFields>)> = sqlx::query_as(
                "SELECT u.requested, i.fields \
                 FROM unnest($1::text[]) AS u(requested) \
                 JOIN file f ON normalize(f.path, NFC) = normalize(u.requested, NFC) \
                 JOIN iptc i ON i.asset_id = f.asset_id \
                 WHERE NOT i.in_xmp AND i.fields <> '{}'::jsonb",
            )
            .bind(&needles)
            .fetch_all(&self.pool)
            .await?;
            let by_canon: HashMap<String, IptcFields> = nfc_rows
                .into_iter()
                .map(|(canon, Json(fields))| (canon, fields))
                .collect();
            for (requested, canon) in unmatched_non_ascii {
                if let Some(fields) = by_canon.get(canon) {
                    resolved.insert(requested.clone(), fields.clone());
                }
            }
        }
        Ok(resolved)
    }

    /// Index what the photo's XMP holds. The caller holds the sidecar's lock,
    /// so that no slower read lands over a newer write.
    pub async fn index_iptc(&self, asset_id: Uuid, fields: &IptcFields) -> Result<()> {
        let mut conn = self.pool.acquire().await?;
        index(&mut conn, asset_id, fields).await
    }

    /// Whether a photo waits for its XMP to be read into the index.
    pub async fn has_unread_iptc(&self) -> Result<bool> {
        Ok(!self.unread_iptc(Uuid::nil(), 1).await?.is_empty())
    }

    /// The next `limit` photos after `after`, with their paths, whose XMP the
    /// index has not read.
    pub async fn unread_iptc(&self, after: Uuid, limit: i64) -> Result<Vec<(Uuid, String)>> {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT a.id, f.path FROM asset a JOIN file f ON f.id = a.primary_file_id \
             WHERE f.kind IN ",
        );
        builder
            .push(PHOTO_KINDS_SQL)
            .push(" AND a.id > ")
            .push_bind(after)
            .push(
                " AND NOT EXISTS (SELECT 1 FROM iptc i WHERE i.asset_id = a.id) \
                 AND NOT EXISTS (SELECT 1 FROM ingest_status s \
                                 WHERE s.asset_id = a.id AND s.stage = ",
            )
            .push_bind(IPTC_XMP_STAGE)
            .push(") ORDER BY a.id LIMIT ")
            .push_bind(limit);
        Ok(builder.build_query_as().fetch_all(&self.pool).await?)
    }

    /// Records what the XMP of each photo of `read` holds. A row written in the
    /// meantime, by an edit or an import, stays as it is.
    pub async fn index_unread_iptc(&self, read: &[(Uuid, IptcFields)]) -> Result<()> {
        const KEEP: &str = insert_iptc!("NOTHING");
        let mut tx = self.pool.begin().await?;
        for (asset_id, fields) in read.iter().filter(|(_, fields)| !fields.is_empty()) {
            insert(&mut tx, KEEP, *asset_id, fields).await?;
        }
        let ids: Vec<Uuid> = read.iter().map(|(asset_id, _)| *asset_id).collect();
        sqlx::query(
            "INSERT INTO ingest_status (asset_id, stage, state) \
             SELECT id, $2, 'done' FROM unnest($1::uuid[]) AS read(id) \
             ON CONFLICT (asset_id, stage) DO NOTHING",
        )
        .bind(&ids)
        .bind(IPTC_XMP_STAGE)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// The newest photos in `facets` whose indexed IPTC fields hold every
    /// partial word of `text`, through `iptc_search_trgm_idx` and bounded at
    /// `QUERY_LIMIT_CAP`. Empty text or an empty `iptc` table returns at once.
    pub(crate) async fn iptc_matches_in_scope(
        &self,
        facets: &FacetFilter,
        text: &str,
    ) -> Result<Vec<Uuid>> {
        let terms = query_words(text);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
            "SELECT a.id FROM iptc ip \
             JOIN asset a ON a.id = ip.asset_id \
             JOIN file f ON f.id = a.primary_file_id \
             LEFT JOIN metadata m ON m.asset_id = a.id",
        );
        if facets.needs_flags() {
            builder.push(" LEFT JOIN ratings_flags rf ON rf.asset_id = a.id");
        }
        builder.push(" WHERE f.kind IN ").push(PHOTO_KINDS_SQL);
        push_iptc_column_terms(&mut builder, "ip", "search_text", &terms);
        push_facet_conditions(&mut builder, facets, "a.id");
        push_stacked_exclusion(&mut builder, facets, "a.id", None);
        builder
            .push(" ORDER BY a.capture_ts DESC NULLS LAST, a.id DESC LIMIT ")
            .push_bind(QUERY_LIMIT_CAP);
        let rows: Vec<(Uuid,)> = builder.build_query_as().fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// The photos a text search finds by their IPTC fields, newest first:
    /// `facets.iptc_matches` under the other facets. They need no embedding.
    pub async fn iptc_page(
        &self,
        facets: &FacetFilter,
        limit: i64,
        asset_ids: Option<&[Uuid]>,
    ) -> Result<Vec<Uuid>> {
        let mut matches = facets.iptc_matches.clone();
        if let Some(asset_ids) = asset_ids {
            let shown: HashSet<&Uuid> = asset_ids.iter().collect();
            matches.retain(|id| shown.contains(id));
        }
        self.relational_query_page_for_assets(facets, limit, 0, None, &matches)
            .await
    }

    /// Cheap O(1) check whether any imported `.lrcat` source has pending
    /// background IPTC / compressed-XMP extraction work.
    pub async fn has_pending_lrcat_iptc(&self) -> Result<bool> {
        let (pending,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM catalog_source WHERE NOT iptc_xmp_done)")
                .fetch_one(&self.pool)
                .await?;
        Ok(pending)
    }

    /// Imported `.lrcat` sources that still have pending IPTC backfill work.
    pub async fn pending_lrcat_iptc_sources(&self) -> Result<Vec<IptcBackfillSource>> {
        let rows: Vec<(Uuid, String, String, i64)> = sqlx::query_as(
            "SELECT id, label, normalized_path, iptc_xmp_cursor \
             FROM catalog_source WHERE NOT iptc_xmp_done ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(id, label, path, cursor)| IptcBackfillSource {
                id,
                label,
                path,
                cursor,
            })
            .collect())
    }

    /// Next keyset page of master `(external_image_id, asset_id)` links for
    /// `source_id`, served directly by the primary key `(source_id, external_image_id)`.
    pub async fn next_lrcat_iptc_batch(
        &self,
        source_id: Uuid,
        after_external_id: i64,
        limit: i64,
    ) -> Result<Vec<(i64, Uuid)>> {
        Ok(sqlx::query_as(
            "SELECT cas.external_image_id, cas.asset_id \
             FROM catalog_asset_source cas \
             LEFT JOIN variant v ON v.id = cas.variant_id \
             WHERE cas.source_id = $1 \
               AND cas.external_image_id > $2 \
               AND v.kind IS DISTINCT FROM 'virtual_copy' \
             ORDER BY cas.external_image_id \
             LIMIT $3",
        )
        .bind(source_id)
        .bind(after_external_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    /// Merge one background-extracted batch into `iptc` and advance the
    /// source's resumable cursor in one transaction. Never overwrites rows
    /// owned by XMP (`in_xmp = true`) or keys already present in an existing
    /// catalog row.
    pub async fn apply_lrcat_iptc_batch(
        &self,
        source_id: Uuid,
        incoming: &[(Uuid, IptcFields)],
        new_cursor: i64,
        done: bool,
    ) -> Result<usize> {
        // Deduplicate by asset_id so one statement never upserts a key twice.
        let mut by_asset: HashMap<Uuid, IptcFields> = HashMap::with_capacity(incoming.len());
        for (asset_id, fields) in incoming {
            let clean = sanitize_fields(fields);
            if clean.is_empty() {
                continue;
            }
            by_asset
                .entry(*asset_id)
                .and_modify(|existing| {
                    for (k, v) in &clean {
                        existing.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                })
                .or_insert(clean);
        }

        let mut tx = self.pool.begin().await?;
        let mut updated = 0usize;
        if !by_asset.is_empty() {
            let ids: Vec<Uuid> = by_asset.keys().copied().collect();
            let existing: Vec<(Uuid, Json<IptcFields>, bool)> = sqlx::query_as(
                "SELECT asset_id, fields, in_xmp FROM iptc WHERE asset_id = ANY($1) FOR UPDATE",
            )
            .bind(&ids)
            .fetch_all(&mut *tx)
            .await?;
            let existing_map: HashMap<Uuid, (IptcFields, bool)> = existing
                .into_iter()
                .map(|(id, Json(fields), in_xmp)| (id, (fields, in_xmp)))
                .collect();

            let mut to_write = Vec::with_capacity(by_asset.len());
            for (asset_id, mut incoming_fields) in by_asset {
                match existing_map.get(&asset_id) {
                    Some((_, true)) => {
                        // Edited in RedLnx or already read from XMP: leave untouched.
                    }
                    Some((held, false)) => {
                        // Fill only missing keys; existing catalog fields win.
                        for (key, value) in held {
                            incoming_fields.insert(key.clone(), value.clone());
                        }
                        if incoming_fields != *held {
                            to_write.push((asset_id, incoming_fields));
                        }
                    }
                    None => {
                        to_write.push((asset_id, incoming_fields));
                    }
                }
            }
            if !to_write.is_empty() {
                updated = upsert_batch_if_not_xmp(&mut tx, &to_write).await? as usize;
            }
        }
        sqlx::query(
            "UPDATE catalog_source SET iptc_xmp_cursor = GREATEST(iptc_xmp_cursor, $2), \
             iptc_xmp_done = $3 WHERE id = $1",
        )
        .bind(source_id)
        .bind(new_cursor)
        .bind(done)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(updated)
    }
}
