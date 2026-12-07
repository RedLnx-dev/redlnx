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

//! Ordering and paging of one preflight's candidates.
//!
//! The import grid asks for a window, never the whole list (a card or a home
//! directory can hold tens of thousands of photos). Ordering lives here, not in
//! the frontend, because a page is a slice of the full order.

use std::cmp::Ordering;

use uuid::Uuid;

use super::library_import::{ImportCandidate, PREFLIGHTS, PreflightCache};

const PAGE: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Date,
    Name,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ImportSort {
    key: SortKey,
    descending: bool,
}

impl ImportSort {
    /// `"<key>:<dir>"`, the value the grid's sort select carries. Anything else
    /// is newest-first — the order a card is expected to open in.
    pub(super) fn parse(value: Option<&str>) -> Self {
        let (key, direction) = value
            .and_then(|value| value.split_once(':'))
            .unwrap_or(("date", "desc"));
        let key = match key {
            "name" => SortKey::Name,
            "size" => SortKey::Size,
            _ => SortKey::Date,
        };
        ImportSort {
            key,
            descending: direction != "asc",
        }
    }
}

/// The first page plus how many candidates the cursor can reach in total.
pub(super) fn first_page(
    cache: &mut PreflightCache,
    sort: ImportSort,
) -> (Vec<ImportCandidate>, usize) {
    let page = page_from(cache, sort, 0);
    let available = cache.order.as_ref().map_or(0, |(_, order)| order.len());
    (page, available)
}

#[tauri::command]
pub async fn library_import_page(
    preflight_id: String,
    sort: Option<String>,
    offset: usize,
) -> Result<Vec<ImportCandidate>, String> {
    let id: Uuid = preflight_id
        .parse()
        .map_err(|error| format!("bad preflight id: {error}"))?;
    let sort = ImportSort::parse(sort.as_deref());
    let mut preflights = PREFLIGHTS
        .lock()
        .map_err(|_| "preflight cache unavailable".to_string())?;
    let Some(cache) = preflights.get_mut(&id) else {
        return Ok(Vec::new());
    };
    Ok(page_from(cache, sort, offset))
}

fn page_from(cache: &mut PreflightCache, sort: ImportSort, offset: usize) -> Vec<ImportCandidate> {
    if cache.order.as_ref().is_none_or(|(key, _)| *key != sort) {
        cache.order = Some((sort, order_available(cache, sort)));
    }
    let Some((_, order)) = &cache.order else {
        return Vec::new();
    };
    order
        .iter()
        .skip(offset)
        .take(PAGE)
        .map(|index| cache.items[*index].wire.clone())
        .collect()
}

fn order_available(cache: &PreflightCache, sort: ImportSort) -> Vec<usize> {
    let mut order: Vec<usize> = cache
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.wire.available)
        .map(|(index, _)| index)
        .collect();
    order.sort_by(|left, right| {
        let left = &cache.items[*left].wire;
        let right = &cache.items[*right].wire;
        let ordered = match sort.key {
            SortKey::Date => left.modified_at.cmp(&right.modified_at),
            SortKey::Size => left.bytes.cmp(&right.bytes),
            SortKey::Name => natural_cmp(&left.name, &right.name),
        };
        let ordered = if sort.descending {
            ordered.reverse()
        } else {
            ordered
        };
        ordered
            .then_with(|| natural_cmp(&left.name, &right.name))
            .then_with(|| left.path.cmp(&right.path))
    });
    order
}

/// Natural filename order: case-insensitive, digit runs compared as numbers
/// (`IMG_9` before `IMG_10`).
fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut left = left.chars().peekable();
    let mut right = right.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let ordered = take_number(&mut left).cmp(&take_number(&mut right));
                if ordered != Ordering::Equal {
                    return ordered;
                }
            }
            (Some(a), Some(b)) => {
                left.next();
                right.next();
                let ordered = a
                    .to_lowercase()
                    .cmp(b.to_lowercase())
                    .then_with(|| a.cmp(&b));
                if ordered != Ordering::Equal {
                    return ordered;
                }
            }
        }
    }
}

/// The digit run at the cursor, as (digit count, digits) without leading
/// zeros: comparable as a number without parsing, whatever its length.
fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> (usize, String) {
    let mut digits = String::new();
    while chars.peek().is_some_and(char::is_ascii_digit) {
        digits.push(chars.next().unwrap_or_default());
    }
    let trimmed = digits.trim_start_matches('0');
    (trimmed.len(), trimmed.to_string())
}
