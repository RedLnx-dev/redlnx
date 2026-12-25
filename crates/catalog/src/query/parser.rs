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

//! Deterministic lexical facet parser (NO LLM): recognized tokens become
//! facets and leave the text; everything else stays in `residual_text` for
//! the multilingual CLIP tower. Keyword names are the exception: they stay in
//! the text and only set `keyword_boost`. Fixed precedence — numeric/date/flag patterns
//! first, then vocabulary (pairs before singles); a facet already set keeps
//! its first value and later conflicting tokens stay in the residual. The name
//! of a folder or a collection is a word like any other: it stays in the text,
//! and the search offers the folder or the collection beside its results.

use chrono::{DateTime, TimeZone, Utc};
use redlnx_common::media::{RAW_EXTENSIONS, RENDERED_EXTENSIONS};

use super::QueryIr;
use super::vocab::{FacetVocab, VocabCategory};
use crate::store::{FacetFilter, RelativeSpan, SpanUnit};

const FOCAL_TOLERANCE: f32 = 0.5;
const APERTURE_TOLERANCE: f32 = 0.05;

/// Focal-word thresholds: "grandangolo/wide" is ≤ 24mm full-frame,
/// "tele/telephoto" is ≥ 85mm (the conventional portrait-tele boundary).
const WIDE_ANGLE_MAX_MM: f32 = 24.0;
const TELEPHOTO_MIN_MM: f32 = 85.0;

const WIDE_WORDS: [&str; 4] = ["grandangolo", "grandangolare", "wide", "wide-angle"];
const TELE_WORDS: [&str; 4] = ["tele", "teleobiettivo", "telephoto", "teleobiettivi"];

const MONTHS: [(&str, u32); 24] = [
    ("gennaio", 1),
    ("febbraio", 2),
    ("marzo", 3),
    ("aprile", 4),
    ("maggio", 5),
    ("giugno", 6),
    ("luglio", 7),
    ("agosto", 8),
    ("settembre", 9),
    ("ottobre", 10),
    ("novembre", 11),
    ("dicembre", 12),
    ("january", 1),
    ("february", 2),
    ("march", 3),
    ("april", 4),
    ("may", 5),
    ("june", 6),
    ("july", 7),
    ("august", 8),
    ("september", 9),
    ("october", 10),
    ("november", 11),
    ("december", 12),
];

pub fn parse_query(text: &str, vocab: &FacetVocab) -> QueryIr {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let lower: Vec<String> = tokens.iter().map(|token| token.to_lowercase()).collect();
    let mut consumed = vec![false; tokens.len()];
    let mut facets = FacetFilter::default();
    let mut keyword_boost = None;

    parse_typed_iptc(&tokens, &lower, &mut consumed, &mut facets);
    parse_relative_dates(&lower, &mut consumed, &mut facets);
    parse_developed(&lower, &mut consumed, &mut facets);
    parse_patterns(&lower, &mut consumed, &mut facets);
    parse_vocabulary(
        &lower,
        &mut consumed,
        &mut facets,
        &mut keyword_boost,
        vocab,
    );
    parse_filenames(&lower, &mut consumed, &mut facets);

    let residual_text = tokens
        .iter()
        .zip(&consumed)
        .filter(|(_, consumed)| !**consumed)
        .map(|(token, _)| *token)
        .collect::<Vec<_>>()
        .join(" ");
    QueryIr {
        // A word typed with its extension names a file and nothing else.
        name_word: facets.filename.clone().filter(|stem| lower.contains(stem)),
        facets,
        residual_text,
        keyword_boost,
        ..QueryIr::default()
    }
}

/// Typed IPTC field filters (`creator:rossi`, `city:roma`, `caption:...`,
/// `copyright:...`, with optional double-quoted multi-word values). Runs before
/// date/filename/vocabulary rules so values like `copyright:2026` or
/// `caption:dscf0001` stay in their named field.
fn parse_typed_iptc(
    tokens: &[&str],
    lower: &[String],
    consumed: &mut [bool],
    facets: &mut FacetFilter,
) {
    const PREFIXES: &[(&str, &str)] = &[
        ("creator:", "creator"),
        ("autore:", "creator"),
        ("city:", "city"),
        ("citta:", "city"),
        ("città:", "city"),
        ("caption:", "caption"),
        ("didascalia:", "caption"),
        ("copyright:", "copyright"),
    ];
    let mut index = 0;
    while index < tokens.len() {
        if consumed[index] {
            index += 1;
            continue;
        }
        let lower_token = lower[index].as_str();
        let Some((prefix, field)) = PREFIXES
            .iter()
            .find(|(prefix, _)| lower_token.starts_with(prefix))
            .copied()
        else {
            index += 1;
            continue;
        };
        let slot = match field {
            "creator" => &mut facets.creator,
            "city" => &mut facets.city,
            "caption" => &mut facets.caption,
            "copyright" => &mut facets.copyright,
            _ => unreachable!(),
        };
        if slot.is_some() {
            index += 1;
            continue;
        }
        // Split on the prefix's char count so Unicode prefixes (`città:`) work
        // even if case folding altered byte offsets.
        let rest_raw: String = tokens[index].chars().skip(prefix.chars().count()).collect();
        let (value, end_index) = if let Some(after_quote) = rest_raw.strip_prefix('"') {
            if let Some(closed) = after_quote.strip_suffix('"') {
                (closed.trim().to_string(), index)
            } else {
                let mut parts = vec![after_quote.to_string()];
                let mut end = index;
                while end + 1 < tokens.len() && !consumed[end + 1] {
                    end += 1;
                    let next = tokens[end];
                    if let Some(closed) = next.strip_suffix('"') {
                        parts.push(closed.to_string());
                        break;
                    }
                    parts.push(next.to_string());
                }
                (parts.join(" ").trim().to_string(), end)
            }
        } else {
            (rest_raw.trim().to_string(), index)
        };
        if !crate::iptc::query_words(&value).is_empty() {
            *slot = Some(value);
            for slot_consumed in &mut consumed[index..=end_index] {
                *slot_consumed = true;
            }
            index = end_index + 1;
        } else {
            index += 1;
        }
    }
}

const LAST_WORDS: [&str; 8] = [
    "ultimi",
    "ultime",
    "ultimo",
    "ultima",
    "nell'ultimo",
    "nell'ultima",
    "last",
    "past",
];
/// Words that only introduce a relative date ("negli ultimi 30 giorni", "in
/// the last week"); they leave the text with it.
const RELATIVE_FILLERS: [&str; 5] = ["negli", "nelle", "in", "the", "within"];

fn span_unit(token: &str) -> Option<SpanUnit> {
    match token {
        "giorni" | "giorno" | "days" | "day" => Some(SpanUnit::Days),
        "settimane" | "settimana" | "weeks" | "week" => Some(SpanUnit::Weeks),
        "mesi" | "mese" | "months" | "month" => Some(SpanUnit::Months),
        "anni" | "anno" | "years" | "year" => Some(SpanUnit::Years),
        _ => None,
    }
}

/// "ultimi 30 giorni", "ultima settimana", "last 2 years": a span counted
/// back from now, so a saved query keeps meaning "recent".
fn parse_relative_dates(lower: &[String], consumed: &mut [bool], facets: &mut FacetFilter) {
    for index in 0..lower.len() {
        if facets.captured_within.is_some() || !LAST_WORDS.contains(&lower[index].as_str()) {
            continue;
        }
        let next = lower.get(index + 1).map(String::as_str);
        let (amount, unit_index) = match next.and_then(|token| token.parse::<i32>().ok()) {
            Some(amount) if (1..=10_000).contains(&amount) => (amount, index + 2),
            Some(_) => continue,
            None => (1, index + 1),
        };
        let Some(unit) = lower.get(unit_index).and_then(|token| span_unit(token)) else {
            continue;
        };
        facets.captured_within = Some(RelativeSpan { amount, unit });
        for slot in &mut consumed[index..=unit_index] {
            *slot = true;
        }
        let mut before = index;
        while before > 0 && RELATIVE_FILLERS.contains(&lower[before - 1].as_str()) {
            before -= 1;
            consumed[before] = true;
        }
    }
}

const DEVELOPED_WORDS: [&str; 6] = [
    "sviluppate",
    "sviluppati",
    "sviluppata",
    "sviluppato",
    "developed",
    "edited",
];

/// "sviluppate" / "con sviluppo" → some develop saved; "non sviluppate",
/// "senza sviluppo", "undeveloped" → none.
fn parse_developed(lower: &[String], consumed: &mut [bool], facets: &mut FacetFilter) {
    for index in 0..lower.len() {
        if facets.developed.is_some() || consumed[index] {
            continue;
        }
        let token = lower[index].as_str();
        let previous = index.checked_sub(1).map(|before| lower[before].as_str());
        let (developed, from) = if DEVELOPED_WORDS.contains(&token) {
            match previous {
                Some("non" | "not") => (false, index - 1),
                _ => (true, index),
            }
        } else if matches!(token, "sviluppo" | "develop" | "edits") {
            match previous {
                Some("con" | "with") => (true, index - 1),
                Some("senza" | "without" | "no") => (false, index - 1),
                _ => continue,
            }
        } else if matches!(token, "undeveloped" | "unedited") {
            (false, index)
        } else {
            continue;
        };
        facets.developed = Some(developed);
        for slot in &mut consumed[from..=index] {
            *slot = true;
        }
    }
}

fn parse_patterns(lower: &[String], consumed: &mut [bool], facets: &mut FacetFilter) {
    for index in 0..lower.len() {
        if consumed[index] {
            continue;
        }
        let token = lower[index].as_str();

        if let Some(focal) = parse_focal(token) {
            if facets.focal_min.is_none() && facets.focal_max.is_none() {
                facets.focal_min = Some(focal - FOCAL_TOLERANCE);
                facets.focal_max = Some(focal + FOCAL_TOLERANCE);
                consumed[index] = true;
            }
            continue;
        }
        if WIDE_WORDS.contains(&token) {
            if facets.focal_min.is_none() && facets.focal_max.is_none() {
                facets.focal_max = Some(WIDE_ANGLE_MAX_MM);
                consumed[index] = true;
            }
            continue;
        }
        if TELE_WORDS.contains(&token) {
            if facets.focal_min.is_none() && facets.focal_max.is_none() {
                facets.focal_min = Some(TELEPHOTO_MIN_MM);
                consumed[index] = true;
            }
            continue;
        }
        if token == "iso" {
            let next = lower.get(index + 1).map(String::as_str);
            if let Some(iso) = next.and_then(|next| next.parse::<i32>().ok()) {
                if facets.iso_min.is_none() && facets.iso_max.is_none() {
                    facets.iso_min = Some(iso);
                    facets.iso_max = Some(iso);
                    consumed[index] = true;
                    consumed[index + 1] = true;
                }
                continue;
            }
        }
        if let Some(rest) = token.strip_prefix("iso")
            && apply_iso(rest, facets)
        {
            consumed[index] = true;
            continue;
        }
        if let Some(aperture) = parse_aperture(token) {
            if facets.aperture_min.is_none() && facets.aperture_max.is_none() {
                facets.aperture_min = Some(aperture - APERTURE_TOLERANCE);
                facets.aperture_max = Some(aperture + APERTURE_TOLERANCE);
                consumed[index] = true;
            }
            continue;
        }
        if let Some((min, max, count)) = parse_rating(lower, index) {
            if facets.rating_min.is_none() && facets.rating_max.is_none() {
                facets.rating_min = min;
                facets.rating_max = max;
                for slot in &mut consumed[index..index + count] {
                    *slot = true;
                }
            }
            continue;
        }
        if matches!(token, "pick" | "scelte") {
            if facets.pick.is_none() {
                facets.pick = Some(true);
                consumed[index] = true;
            }
            continue;
        }
        if matches!(token, "reject" | "rejected" | "scartate") {
            if facets.reject.is_none() {
                facets.reject = Some(true);
                consumed[index] = true;
            }
            continue;
        }
        if parse_dates(lower, consumed, facets, index) {
            continue;
        }
    }
}

/// Date forms: month-name adjacent to a year (either order) → that month;
/// `YYYY-MM` → that month; bare `YYYY` → that year. A month name WITHOUT a
/// year is ambiguous (which year?) and stays in the residual.
fn parse_dates(
    lower: &[String],
    consumed: &mut [bool],
    facets: &mut FacetFilter,
    index: usize,
) -> bool {
    if facets.capture_from.is_some() || facets.capture_to.is_some() {
        return false;
    }
    let token = lower[index].as_str();

    if let Some(month) = month_number(token) {
        for neighbor in [index.checked_sub(1), index.checked_add(1)]
            .into_iter()
            .flatten()
        {
            if neighbor < lower.len()
                && !consumed[neighbor]
                && let Some(year) = parse_year(&lower[neighbor])
                && let Some((from, to)) = month_range(year, month)
            {
                facets.capture_from = Some(from);
                facets.capture_to = Some(to);
                consumed[index] = true;
                consumed[neighbor] = true;
                return true;
            }
        }
        return false;
    }
    if let Some((year, month)) = parse_year_month(token) {
        if let Some((from, to)) = month_range(year, month) {
            facets.capture_from = Some(from);
            facets.capture_to = Some(to);
            consumed[index] = true;
            return true;
        }
        return false;
    }
    if let Some(year) = parse_year(token) {
        // Only claim the year if no adjacent month name will claim it later.
        let adjacent_month = [index.checked_sub(1), index.checked_add(1)]
            .into_iter()
            .flatten()
            .any(|neighbor| {
                neighbor < lower.len()
                    && !consumed[neighbor]
                    && month_number(&lower[neighbor]).is_some()
            });
        if adjacent_month {
            return false;
        }
        if let (Some(from), Some(to)) = (
            Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single(),
            Utc.with_ymd_and_hms(year + 1, 1, 1, 0, 0, 0).single(),
        ) {
            facets.capture_from = Some(from);
            facets.capture_to = Some(to);
            consumed[index] = true;
            return true;
        }
    }
    false
}

fn parse_vocabulary(
    lower: &[String],
    consumed: &mut [bool],
    facets: &mut FacetFilter,
    keyword_boost: &mut Option<String>,
    vocab: &FacetVocab,
) {
    for index in 0..lower.len() {
        if consumed[index] || lower[index].len() < 2 {
            continue;
        }
        if index + 1 < lower.len() && !consumed[index + 1] {
            let pair = format!("{} {}", lower[index], lower[index + 1]);
            if let Some(hit) = vocab.resolve(&pair)
                && apply_vocab_match(facets, keyword_boost, hit.category, hit.value)
            {
                consumed[index] = true;
                consumed[index + 1] = true;
                continue;
            }
        }
        if let Some(hit) = vocab.resolve(&lower[index])
            && apply_vocab_match(facets, keyword_boost, hit.category, hit.value)
        {
            consumed[index] = true;
        }
    }
}

/// A file-like token becomes a filename lookup (ILIKE on the basename stem)
/// and never reaches the semantic tower. File-like = a known photo extension,
/// or an alphanumeric stem
/// mixing letters and ≥ 2 digits (`DSCF0001`, `DSC_1234`), or a number of ≥ 3
/// digits the date/rating patterns left unclaimed (`2345` → `DSC_2345.NEF`).
fn parse_filenames(lower: &[String], consumed: &mut [bool], facets: &mut FacetFilter) {
    for index in 0..lower.len() {
        if facets.filename.is_some() {
            return;
        }
        // The number of an `iso 800` left as text is not a file number.
        let follows_iso = index > 0 && lower[index - 1] == "iso";
        if consumed[index] || (follows_iso && lower[index].parse::<i32>().is_ok()) {
            continue;
        }
        if let Some(stem) = filename_stem(&lower[index]) {
            facets.filename = Some(stem);
            consumed[index] = true;
        }
    }
}

/// The lookup stem of a file-like token (lowercase, extension stripped), or
/// `None` when the token does not look like a filename.
fn filename_stem(token: &str) -> Option<String> {
    let (stem, extension) = match token.rsplit_once('.') {
        Some((stem, extension)) => (stem, Some(extension)),
        None => (token, None),
    };
    if stem.is_empty()
        || !stem
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    if let Some(extension) = extension {
        // Every extension the catalog imports marks the token as a file.
        return (RAW_EXTENSIONS.contains(&extension) || RENDERED_EXTENSIONS.contains(&extension))
            .then(|| stem.to_string());
    }
    // A second focal length, ISO, aperture or date finds its filter taken: it stays text.
    if is_measure(stem) {
        return None;
    }
    let letters = stem.chars().filter(|c| c.is_alphabetic()).count();
    let digits = stem.chars().filter(|c| c.is_ascii_digit()).count();
    ((letters >= 1 && digits >= 2) || (letters == 0 && digits >= 3)).then(|| stem.to_string())
}

/// `true` when the token became a facet and leaves the text. A keyword name
/// never does: it is only recorded as the boost and the token stays in the
/// residual, because a subject word is also a semantic query.
fn apply_vocab_match(
    facets: &mut FacetFilter,
    keyword_boost: &mut Option<String>,
    category: VocabCategory,
    value: String,
) -> bool {
    let slot = match category {
        VocabCategory::Make => &mut facets.make,
        VocabCategory::Model => &mut facets.model,
        VocabCategory::Lens => &mut facets.lens,
        VocabCategory::Keyword => {
            keyword_boost.get_or_insert(value);
            return false;
        }
    };
    if slot.is_some() {
        return false;
    }
    *slot = Some(value);
    true
}

fn parse_focal(token: &str) -> Option<f32> {
    let value = token.strip_suffix("mm")?;
    let focal: f32 = value.parse().ok()?;
    (focal > 0.0 && focal < 10_000.0).then_some(focal)
}

/// A focal length, an ISO, an aperture, a year or a year with a month written as
/// one word: `50mm`, `iso800`, `f11`, `2024`, `2024-03`.
fn is_measure(word: &str) -> bool {
    parse_focal(word).is_some()
        || parse_aperture(word).is_some()
        || parse_year(word).is_some()
        || parse_year_month(word).is_some()
        || word
            .strip_prefix("iso")
            .is_some_and(|value| value.parse::<i32>().is_ok())
}

fn apply_iso(rest: &str, facets: &mut FacetFilter) -> bool {
    let (bound, value) = if let Some(value) = rest.strip_prefix('>') {
        ("min", value)
    } else if let Some(value) = rest.strip_prefix('<') {
        ("max", value)
    } else {
        ("exact", rest)
    };
    let Ok(iso) = value.parse::<i32>() else {
        return false;
    };
    match bound {
        "min" if facets.iso_min.is_none() => facets.iso_min = Some(iso),
        "max" if facets.iso_max.is_none() => facets.iso_max = Some(iso),
        "exact" if facets.iso_min.is_none() && facets.iso_max.is_none() => {
            facets.iso_min = Some(iso);
            facets.iso_max = Some(iso);
        }
        _ => return false,
    }
    true
}

fn parse_aperture(token: &str) -> Option<f32> {
    let value = token
        .strip_prefix("f/")
        .or_else(|| token.strip_prefix('f'))?;
    let aperture: f32 = value.parse().ok()?;
    (0.5..=128.0).contains(&aperture).then_some(aperture)
}

fn parse_rating(lower: &[String], index: usize) -> Option<(Option<i32>, Option<i32>, usize)> {
    const RATING_WORDS: [&str; 4] = ["stelle", "stella", "stars", "star"];
    let token = lower[index].as_str();
    let (op, digits, word_index, count) =
        if matches!(token, ">=" | "≥" | "<=" | "≤" | "=" | ">" | "<") {
            (token, lower.get(index + 1)?.as_str(), index + 2, 3)
        } else if let Some((op, rest)) = [">=", "≥", "<=", "≤", "=", ">", "<"]
            .into_iter()
            .find_map(|prefix| token.strip_prefix(prefix).map(|rest| (prefix, rest)))
        {
            (op, rest, index + 1, 2)
        } else {
            ("", token, index + 1, 2)
        };
    let word = lower.get(word_index)?.as_str();
    if !RATING_WORDS.contains(&word) {
        return None;
    }
    let rating: i32 = digits.parse().ok()?;
    match op {
        "" if (1..=5).contains(&rating) => Some((Some(rating), None, count)),
        ">=" | "≥" if (0..=5).contains(&rating) => Some((Some(rating), None, count)),
        "=" if (0..=5).contains(&rating) => Some((Some(rating), Some(rating), count)),
        "<=" | "≤" if (0..=5).contains(&rating) => Some((None, Some(rating), count)),
        ">" if (0..5).contains(&rating) => Some((Some(rating + 1), None, count)),
        "<" if (1..=5).contains(&rating) => Some((None, Some(rating - 1), count)),
        _ => None,
    }
}

fn parse_year(token: &str) -> Option<i32> {
    if token.len() != 4 {
        return None;
    }
    let year: i32 = token.parse().ok()?;
    (1900..=2100).contains(&year).then_some(year)
}

fn parse_year_month(token: &str) -> Option<(i32, u32)> {
    let (year, month) = token.split_once('-')?;
    let year = parse_year(year)?;
    let month: u32 = month.parse().ok()?;
    (1..=12).contains(&month).then_some((year, month))
}

fn month_number(token: &str) -> Option<u32> {
    MONTHS
        .iter()
        .find(|(name, _)| *name == token)
        .map(|(_, number)| *number)
}

fn month_range(year: i32, month: u32) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let from = Utc.with_ymd_and_hms(year, month, 1, 0, 0, 0).single()?;
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let to = Utc
        .with_ymd_and_hms(next_year, next_month, 1, 0, 0, 0)
        .single()?;
    Some((from, to))
}
