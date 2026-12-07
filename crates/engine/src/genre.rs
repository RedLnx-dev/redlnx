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

use redlnx_common::PhotoGenre;
use redlnx_ml::scene_multiaxis::prediction_from_flat;
use std::collections::HashMap;
use std::path::Path;

pub fn parse_genre(raw_genre: Option<&str>) -> Option<PhotoGenre> {
    raw_genre.and_then(|value| match normalize_genre_text(value).as_str() {
        "concert" | "live" | "music" | "musica" | "concerto" => Some(PhotoGenre::Concert),
        "wedding" | "matrimonio" | "mariage" | "hochzeit" | "boda" | "casamento" => {
            Some(PhotoGenre::Wedding)
        }
        "event" | "events" | "evento" | "eventi" | "corporate" | "conference" => {
            Some(PhotoGenre::Event)
        }
        "landscape" | "travel" | "paesaggio" | "paysage" | "landschaft" | "paisaje" | "nature"
        | "natura" => Some(PhotoGenre::Landscape),
        "architecture" | "architectural" | "interior" | "interiors" | "architettura" => {
            Some(PhotoGenre::Architecture)
        }
        "street" | "documentary" | "reportage" | "documentario" => Some(PhotoGenre::Street),
        "portrait" | "portraiture" | "ritratto" | "glamour" | "people" | "persone" => {
            Some(PhotoGenre::Portrait)
        }
        "sports" | "sport" => Some(PhotoGenre::Sports),
        "wildlife" | "animal" | "animals" | "bird" | "birds" => Some(PhotoGenre::Wildlife),
        "macro" | "product" | "prodotto" => Some(PhotoGenre::Macro),
        "stilllife" | "still life" | "natura morta" | "stilleven" => Some(PhotoGenre::StillLife),
        "astro" | "astrophotography" | "night" | "notte" => Some(PhotoGenre::Astrophotography),
        "food" | "cibo" | "food photography" => Some(PhotoGenre::Food),
        "general" => Some(PhotoGenre::General),
        _ => None,
    })
}

pub fn detect_genre_from_paths<'a, I>(paths: I) -> PhotoGenre
where
    I: Iterator<Item = &'a Path>,
{
    let texts: Vec<String> = paths
        .map(|path| path.to_string_lossy().to_string())
        .collect();
    detect_genre_from_texts(texts.iter().map(|text| text.as_str()))
}

/// The genre of a value of the scene model's `event` axis, where
/// [`PhotoGenre`] has one: social, business and ritual events are `Event`, a
/// staged performance a `Concert` as the scene projection reads it,
/// reportage `Street`. `none` and a value without a genre give `None`.
pub fn genre_for_event(event: &str) -> Option<PhotoGenre> {
    match event {
        "wedding" => Some(PhotoGenre::Wedding),
        "concert" | "performing-arts" => Some(PhotoGenre::Concert),
        "sport" => Some(PhotoGenre::Sports),
        "party" | "family-celebration" | "business" | "ritual-ceremony" | "fashion-show" => {
            Some(PhotoGenre::Event)
        }
        "photojournalism" => Some(PhotoGenre::Street),
        _ => None,
    }
}

/// The genre the scene model's `event` axis gives a set of photos, each given
/// as its `ImageFeatures::axis_scores`: the genre ([`genre_for_event`]) of
/// the top event of at least half of the photos the model read. `None` when
/// no single genre holds half of them.
pub fn genre_from_events<'a>(
    photos: impl IntoIterator<Item = &'a [(String, String, f32)]>,
) -> Option<PhotoGenre> {
    let mut votes: HashMap<PhotoGenre, usize> = HashMap::new();
    let mut read = 0usize;
    for axis_scores in photos.into_iter().filter(|scores| !scores.is_empty()) {
        read += 1;
        if let Some(genre) = prediction_from_flat(axis_scores)
            .event
            .as_deref()
            .and_then(genre_for_event)
        {
            *votes.entry(genre).or_default() += 1;
        }
    }
    let mut held = votes.into_iter().filter(|(_, count)| 2 * count >= read);
    match (held.next(), held.next()) {
        (Some((genre, _)), None) => Some(genre),
        _ => None,
    }
}

/// Scene→genre support matrix, keyed by scene *name* (the wire-pinned
/// `SceneLabel` string). Covers the scenes a producer emits, including the
/// heuristic-only ones (Night/HDR/Panorama/Monochrome).
pub fn scene_supports_genre(scene: &str, genre: PhotoGenre) -> bool {
    matches!(
        (scene, genre),
        ("Portrait", PhotoGenre::Portrait)
            | ("Portrait", PhotoGenre::Wedding)
            | ("Landscape", PhotoGenre::Landscape)
            | ("Landscape", PhotoGenre::Wildlife)
            | ("Forest", PhotoGenre::Landscape)
            | ("Forest", PhotoGenre::Wildlife)
            | ("Water", PhotoGenre::Landscape)
            | ("Panorama", PhotoGenre::Landscape)
            | ("Panorama", PhotoGenre::Architecture)
            | ("Street", PhotoGenre::Street)
            | ("Urban", PhotoGenre::Street)
            | ("Urban", PhotoGenre::Architecture)
            | ("Night", PhotoGenre::Astrophotography)
            | ("Night", PhotoGenre::Concert)
            | ("Indoor", PhotoGenre::Event)
            | ("Indoor", PhotoGenre::Wedding)
            | ("Indoor", PhotoGenre::Architecture)
            | ("Ceremony", PhotoGenre::Wedding)
            | ("Ceremony", PhotoGenre::Event)
            | ("Concert", PhotoGenre::Concert)
            | ("Concert", PhotoGenre::Event)
            | ("Food", PhotoGenre::Food)
            | ("Sports", PhotoGenre::Sports)
            | ("Architecture", PhotoGenre::Architecture)
            | ("Wildlife", PhotoGenre::Wildlife)
            | ("HDR", PhotoGenre::Landscape)
    )
}

pub fn detect_genre_from_texts<'a, I>(texts: I) -> PhotoGenre
where
    I: Iterator<Item = &'a str>,
{
    let mut scores: HashMap<PhotoGenre, u32> = HashMap::new();
    for text in texts {
        for (genre, score) in genre_score_for_text(text) {
            *scores.entry(genre).or_insert(0) += score;
        }
    }

    scores
        .into_iter()
        .max_by_key(|(_, score)| *score)
        .map(|(genre, _)| genre)
        .unwrap_or(PhotoGenre::General)
}

pub fn genre_score_for_text(text: &str) -> HashMap<PhotoGenre, u32> {
    let tokens = genre_tokens(text);
    if tokens.is_empty() {
        return HashMap::new();
    }

    let normalized_text = format!(" {} ", tokens.join(" "));
    let mut scores: HashMap<PhotoGenre, u32> = HashMap::new();

    let keywords: &[(PhotoGenre, &[(&str, u32)])] = &[
        (
            PhotoGenre::Concert,
            &[
                ("concert", 4),
                ("concerto", 4),
                ("concerti", 4),
                ("konzert", 4),
                ("concierto", 4),
                ("show", 2),
                ("live", 3),
                ("music", 3),
                ("musica", 3),
                ("musik", 3),
                ("musique", 3),
                ("gig", 3),
                ("stage", 2),
                ("palco", 2),
                ("festival", 2),
                ("band", 2),
                ("dj", 2),
                ("teatro", 1),
                ("theatre", 1),
            ],
        ),
        (
            PhotoGenre::Wedding,
            &[
                ("wedding", 5),
                ("weddings", 5),
                ("matrimonio", 5),
                ("matrimoni", 5),
                ("mariage", 5),
                ("hochzeit", 5),
                ("boda", 5),
                ("bodas", 5),
                ("casamento", 5),
                ("bruiloft", 5),
                ("slub", 5),
                ("sposi", 4),
                ("sposa", 4),
                ("sposo", 4),
                ("bride", 4),
                ("groom", 4),
                ("mariee", 4),
                ("novia", 4),
                ("novio", 4),
                ("noiva", 4),
                ("noivo", 4),
                ("ceremony", 3),
                ("cerimonia", 3),
                ("ceremonie", 3),
                ("reception", 2),
                ("ricevimento", 2),
                ("bouquet", 2),
                ("engagement", 2),
                ("fidanzamento", 2),
                ("elopement", 3),
            ],
        ),
        (
            PhotoGenre::Event,
            &[
                ("event", 4),
                ("events", 4),
                ("evento", 4),
                ("eventi", 4),
                ("evenement", 4),
                ("veranstaltung", 4),
                ("wydarzenie", 4),
                ("corporate", 4),
                ("azienda", 3),
                ("aziendale", 4),
                ("entreprise", 3),
                ("empresa", 3),
                ("conference", 3),
                ("conferenza", 3),
                ("congresso", 3),
                ("congress", 3),
                ("meeting", 3),
                ("party", 2),
                ("festa", 2),
                ("gala", 3),
                ("premiazione", 3),
                ("awards", 3),
                ("pr", 2),
                ("press", 2),
                ("launch", 2),
            ],
        ),
        (
            PhotoGenre::Landscape,
            &[
                ("landscape", 5),
                ("landscapes", 5),
                ("paesaggio", 5),
                ("paesaggi", 5),
                ("paysage", 5),
                ("landschaft", 5),
                ("paisaje", 5),
                ("paisagem", 5),
                ("landschap", 5),
                ("krajobraz", 5),
                ("travel", 3),
                ("viaggio", 3),
                ("voyage", 3),
                ("reise", 3),
                ("viaje", 3),
                ("nature", 3),
                ("natura", 3),
                ("natur", 3),
                ("mountain", 3),
                ("mountains", 3),
                ("montagna", 3),
                ("montagne", 3),
                ("montana", 3),
                ("mare", 2),
                ("sea", 2),
                ("ocean", 2),
                ("forest", 2),
                ("bosco", 2),
                ("foresta", 2),
                ("sunset", 2),
                ("sunrise", 2),
                ("tramonto", 2),
                ("alba", 2),
                ("panorama", 3),
                ("outdoor", 1),
            ],
        ),
        (
            PhotoGenre::Architecture,
            &[
                ("architecture", 5),
                ("architectural", 5),
                ("architettura", 5),
                ("arquitectura", 5),
                ("architektur", 5),
                ("architectuur", 5),
                ("interior", 4),
                ("interiors", 4),
                ("interni", 4),
                ("interieur", 4),
                ("interiores", 4),
                ("building", 3),
                ("buildings", 3),
                ("edificio", 3),
                ("edifici", 3),
                ("facade", 3),
                ("facciata", 3),
                ("facciate", 3),
                ("hotel", 2),
                ("real estate", 4),
                ("immobiliare", 4),
                ("design", 2),
            ],
        ),
        (
            PhotoGenre::Portrait,
            &[
                ("portrait", 5),
                ("portraits", 5),
                ("portraiture", 5),
                ("ritratto", 5),
                ("ritratti", 5),
                ("retrato", 5),
                ("retratos", 5),
                ("portrat", 5),
                ("portret", 5),
                ("headshot", 4),
                ("headshots", 4),
                ("beauty", 4),
                ("glamour", 5),
                ("fashion", 3),
                ("moda", 3),
                ("model", 3),
                ("modella", 4),
                ("modello", 4),
                ("modelo", 4),
                ("studio", 3),
                ("family", 3),
                ("famiglia", 3),
                ("familia", 3),
                ("familie", 3),
                ("people", 3),
                ("persone", 3),
                ("personas", 3),
                ("gens", 2),
                ("bambini", 2),
                ("kids", 2),
            ],
        ),
        (
            PhotoGenre::Street,
            &[
                ("street", 5),
                ("strada", 5),
                ("rue", 4),
                ("calle", 4),
                ("straat", 4),
                ("documentary", 5),
                ("documentario", 5),
                ("documental", 5),
                ("dokumentation", 5),
                ("reportage", 5),
                ("reportaz", 5),
                ("photojournalism", 5),
                ("fotogiornalismo", 5),
                ("journalism", 4),
                ("journalisme", 4),
                ("urban", 3),
                ("urbano", 3),
                ("urbain", 3),
                ("city", 2),
                ("citta", 2),
                ("ville", 2),
                ("stadt", 2),
                ("ciudad", 2),
                ("candid", 2),
                ("candidi", 2),
                ("everyday", 2),
            ],
        ),
        (
            PhotoGenre::Sports,
            &[
                ("sport", 5),
                ("sports", 5),
                ("calcio", 4),
                ("football", 4),
                ("soccer", 4),
                ("basket", 4),
                ("basketball", 4),
                ("match", 3),
                ("gara", 3),
                ("race", 3),
                ("racing", 3),
                ("corsa", 3),
                ("motorsport", 4),
                ("tennis", 4),
                ("volley", 4),
                ("surf", 4),
                ("ski", 4),
                ("athletics", 4),
                ("atletica", 4),
            ],
        ),
        (
            PhotoGenre::Wildlife,
            &[
                ("wildlife", 5),
                ("fauna", 5),
                ("animali", 4),
                ("animal", 4),
                ("animals", 4),
                ("animaux", 4),
                ("tier", 3),
                ("tiere", 4),
                ("bird", 4),
                ("birds", 4),
                ("uccelli", 4),
                ("oiseau", 4),
                ("oiseaux", 4),
                ("aves", 4),
                ("safari", 4),
                ("zoo", 3),
                ("natura selvaggia", 5),
                ("wild", 2),
            ],
        ),
        (
            PhotoGenre::Macro,
            &[
                ("macro", 5),
                ("macrofotografia", 5),
                ("product", 4),
                ("products", 4),
                ("prodotto", 4),
                ("prodotti", 4),
                ("produit", 4),
                ("producto", 4),
                ("produto", 4),
                ("closeup", 4),
                ("close up", 4),
                ("dettaglio", 3),
                ("details", 3),
                ("jewelry", 4),
                ("gioielli", 4),
                ("packshot", 4),
                ("ecommerce", 3),
            ],
        ),
        (
            PhotoGenre::StillLife,
            &[
                ("still life", 5),
                ("stilllife", 5),
                ("natura morta", 5),
                ("nature morte", 5),
                ("bodegon", 5),
                ("stilleben", 5),
                ("stilleven", 5),
                ("martwa natura", 5),
                ("tabletop", 4),
                ("arrangement", 3),
                ("object", 3),
                ("oggetto", 3),
                ("objet", 3),
                ("objeto", 3),
                ("composition", 3),
                ("composizione", 3),
                ("set design", 3),
            ],
        ),
        (
            PhotoGenre::Astrophotography,
            &[
                ("astro", 5),
                ("astrophotography", 5),
                ("astrofotografia", 5),
                ("night", 3),
                ("notte", 3),
                ("nuit", 3),
                ("nacht", 3),
                ("noche", 3),
                ("noite", 3),
                ("milkyway", 5),
                ("milky way", 5),
                ("via lattea", 5),
                ("stars", 4),
                ("stelle", 4),
                ("etoiles", 4),
                ("estrellas", 4),
                ("aurora", 4),
            ],
        ),
        (
            PhotoGenre::Food,
            &[
                ("food", 5),
                ("cibo", 5),
                ("food photography", 5),
                ("restaurant", 4),
                ("ristorante", 4),
                ("restaurante", 4),
                ("dish", 3),
                ("piatto", 3),
                ("plat", 3),
                ("prato", 3),
                ("recipe", 3),
                ("ricetta", 3),
                ("cuisine", 4),
                ("cucina", 4),
                ("chef", 3),
                ("menu", 2),
            ],
        ),
    ];

    for (genre, terms) in keywords {
        for (term, weight) in *terms {
            if genre_term_matches(&normalized_text, &tokens, term) {
                *scores.entry(*genre).or_insert(0) += *weight;
            }
        }
    }

    scores
}

fn genre_term_matches(normalized_text: &str, tokens: &[String], term: &str) -> bool {
    if term.contains(' ') {
        return normalized_text.contains(&format!(" {term} "));
    }

    tokens.iter().any(|token| token == term)
}

fn genre_tokens(text: &str) -> Vec<String> {
    normalize_genre_text(text)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn normalize_genre_text(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len());
    let mut last_was_space = true;

    for ch in text.chars() {
        if ch.is_ascii() {
            push_normalized_char(ch, &mut normalized, &mut last_was_space);
        } else {
            for folded_char in fold_latin_char(ch).chars() {
                push_normalized_char(folded_char, &mut normalized, &mut last_was_space);
            }
        }
    }

    normalized.trim().to_string()
}

fn push_normalized_char(ch: char, normalized: &mut String, last_was_space: &mut bool) {
    let next = if ch.is_ascii_alphanumeric() {
        ch.to_ascii_lowercase()
    } else {
        ' '
    };

    if next == ' ' {
        if !*last_was_space {
            normalized.push(' ');
            *last_was_space = true;
        }
    } else {
        normalized.push(next);
        *last_was_space = false;
    }
}

fn fold_latin_char(ch: char) -> &'static str {
    match ch {
        '\u{00e0}' | '\u{00e1}' | '\u{00e2}' | '\u{00e3}' | '\u{00e4}' | '\u{00e5}'
        | '\u{0101}' | '\u{0103}' | '\u{0105}' | '\u{00c0}' | '\u{00c1}' | '\u{00c2}'
        | '\u{00c3}' | '\u{00c4}' | '\u{00c5}' | '\u{0100}' | '\u{0102}' | '\u{0104}' => "a",
        '\u{00e6}' | '\u{00c6}' => "ae",
        '\u{00e7}' | '\u{0107}' | '\u{010d}' | '\u{00c7}' | '\u{0106}' | '\u{010c}' => "c",
        '\u{010f}' | '\u{010e}' => "d",
        '\u{00e8}' | '\u{00e9}' | '\u{00ea}' | '\u{00eb}' | '\u{0113}' | '\u{0119}'
        | '\u{011b}' | '\u{00c8}' | '\u{00c9}' | '\u{00ca}' | '\u{00cb}' | '\u{0112}'
        | '\u{0118}' | '\u{011a}' => "e",
        '\u{00ec}' | '\u{00ed}' | '\u{00ee}' | '\u{00ef}' | '\u{012b}' | '\u{00cc}'
        | '\u{00cd}' | '\u{00ce}' | '\u{00cf}' | '\u{012a}' => "i",
        '\u{0142}' | '\u{0141}' => "l",
        '\u{00f1}' | '\u{0144}' | '\u{00d1}' | '\u{0143}' => "n",
        '\u{00f2}' | '\u{00f3}' | '\u{00f4}' | '\u{00f5}' | '\u{00f6}' | '\u{00f8}'
        | '\u{014d}' | '\u{00d2}' | '\u{00d3}' | '\u{00d4}' | '\u{00d5}' | '\u{00d6}'
        | '\u{00d8}' | '\u{014c}' => "o",
        '\u{0153}' | '\u{0152}' => "oe",
        '\u{0159}' | '\u{0158}' => "r",
        '\u{015b}' | '\u{0161}' | '\u{015a}' | '\u{0160}' => "s",
        '\u{00df}' => "ss",
        '\u{0165}' | '\u{0164}' => "t",
        '\u{00f9}' | '\u{00fa}' | '\u{00fb}' | '\u{00fc}' | '\u{016b}' | '\u{00d9}'
        | '\u{00da}' | '\u{00db}' | '\u{00dc}' | '\u{016a}' => "u",
        '\u{00fd}' | '\u{00ff}' | '\u{00dd}' | '\u{0178}' => "y",
        '\u{017a}' | '\u{017c}' | '\u{017e}' | '\u{0179}' | '\u{017b}' | '\u{017d}' => "z",
        _ => " ",
    }
}
