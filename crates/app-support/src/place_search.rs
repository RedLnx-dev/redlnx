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

//! Place names for the map, searched offline in the GeoNames index bundled with
//! the app (CC BY 4.0, see NOTICE).
//!
//! The index is read per search and dropped after: a search runs on Enter, and
//! the place list would otherwise hold tens of MB for the whole session.

use flate2::read::GzDecoder;
use serde::Serialize;
use std::io::{BufRead, BufReader};

static INDEX: &[u8] = include_bytes!("../assets/places.tsv.gz");
const MAX_RESULTS: usize = 8;
const MAX_QUERY_CHARS: usize = 200;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// The places whose name (local, ASCII or another language's) matches `query`:
/// exact names first, then names starting with it, then names containing it,
/// each group most populated first. "Name, region" narrows by region or country.
pub fn search(query: &str) -> Result<Vec<Place>, String> {
    let query = query.trim();
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err("place search text is too long".into());
    }
    let mut parts = query.splitn(2, ',');
    let name = parts.next().unwrap_or("").trim().to_lowercase();
    let region = parts.next().unwrap_or("").trim().to_lowercase();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    // Ranked buckets: exact, prefix, substring. The index is ordered by
    // population, so each bucket fills with the larger places first.
    let mut buckets: [Vec<Place>; 3] = Default::default();
    for line in BufReader::new(GzDecoder::new(INDEX)).lines() {
        let line = line.map_err(|error| format!("place index unreadable: {error}"))?;
        let fields: Vec<&str> = line.split('\t').collect();
        let [place_name, ascii, others, latitude, longitude, where_] = fields[..] else {
            continue;
        };
        if !region.is_empty() && !where_.to_lowercase().contains(&region) {
            continue;
        }
        let Some(best) = std::iter::once(place_name)
            .chain(std::iter::once(ascii))
            .chain(others.split('|').filter(|other| !other.is_empty()))
            .filter_map(|candidate| rank(&candidate.to_lowercase(), &name))
            .min()
        else {
            continue;
        };
        if buckets[best].len() >= MAX_RESULTS {
            continue;
        }
        let (Ok(latitude), Ok(longitude)) = (latitude.parse(), longitude.parse()) else {
            continue;
        };
        buckets[best].push(Place {
            label: if where_.is_empty() {
                place_name.to_string()
            } else {
                format!("{place_name}, {where_}")
            },
            latitude,
            longitude,
        });
        if buckets[0].len() >= MAX_RESULTS {
            break;
        }
    }
    Ok(buckets.into_iter().flatten().take(MAX_RESULTS).collect())
}

fn rank(candidate: &str, query: &str) -> Option<usize> {
    if candidate == query {
        Some(0)
    } else if candidate.starts_with(query) {
        Some(1)
    } else if candidate.contains(query) {
        Some(2)
    } else {
        None
    }
}
