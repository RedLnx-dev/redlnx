// File - matcher.rs - EXIF -> lensfun record (conservative model identity).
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
// Automatic matching requires a meaningful model identity. A tie between
// different lenses is unresolved rather than decided by database order.

use redlnx_common::ExifMetadata;

use super::db::{LensDatabase, LensRecord};

/// Canonicalise a lens/model string for matching: lowercase, fold "f/" to "f",
/// split every non-alphanumeric run AND every letter↔digit boundary into a
/// single space, trim. This is deterministic canonicalisation (not fuzzy
/// matching): "RF24-105mm F4 L" and "RF 24-105mm F4L" both fold to the same
/// token stream `rf 24 105 mm f 4 l`, so the concatenated model spellings modern
/// cameras write line up with the spaced DB `<model>`.
pub(crate) fn normalize(s: &str) -> String {
    let lowered = s.to_lowercase().replace("f/", "f");
    let mut canonical = String::new();
    let mut chars = lowered.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            let mut number = String::from(ch);
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_digit() || *c == '.')
            {
                number.push(chars.next().unwrap());
            }
            match number.parse::<f64>() {
                Ok(value) if value.is_finite() => canonical.push_str(&value.to_string()),
                _ => canonical.push_str(&number),
            }
        } else {
            canonical.push(ch);
        }
    }
    let lowered = canonical;
    let mut out = String::with_capacity(lowered.len());
    let mut prev_space = false;
    let mut prev_kind = CharKind::Other;
    for ch in lowered.chars() {
        let kind = if ch.is_ascii_digit() {
            CharKind::Digit
        } else if ch.is_ascii_alphabetic() {
            CharKind::Letter
        } else {
            CharKind::Other
        };
        if matches!(kind, CharKind::Other) {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            // Insert a boundary between a letter run and a digit run (either way).
            let boundary = matches!(
                (prev_kind, kind),
                (CharKind::Letter, CharKind::Digit) | (CharKind::Digit, CharKind::Letter)
            );
            if boundary && !prev_space {
                out.push(' ');
            }
            out.push(ch);
            prev_space = false;
        }
        prev_kind = kind;
    }
    out.trim().to_string()
}

#[derive(Clone, Copy, PartialEq)]
enum CharKind {
    Digit,
    Letter,
    Other,
}

/// Canonical maker key (alias table for the common EXIF maker spellings).
pub(crate) fn maker_alias(make: &str) -> String {
    let m = make.to_lowercase();
    let table = [
        ("nikon", "nikon"),
        ("sony", "sony"),
        ("canon", "canon"),
        ("fujifilm", "fujifilm"),
        ("fuji", "fujifilm"),
        ("olympus", "olympus"),
        ("om digital", "olympus"),
        ("om-d", "olympus"),
        ("panasonic", "panasonic"),
        ("lumix", "panasonic"),
        ("leica", "leica"),
        ("sigma", "sigma"),
        ("tamron", "tamron"),
        ("rokinon", "samyang"),
        ("bower", "samyang"),
        ("samyang", "samyang"),
    ];
    for (needle, canon) in table {
        if m.contains(needle) {
            return canon.to_string();
        }
    }
    // Fall back to the first whitespace token (handles "PENTAX", etc.).
    m.split_whitespace().next().unwrap_or("").to_string()
}

/// Token set of a normalized string, without the unit marks round its
/// numbers: "27mm f/1.2" and "27/1.2" spell the same focal and aperture. The
/// aperture mark follows the focal; a series letter ("PENTAX-F 50mm") stays.
fn tokens(norm: &str) -> Vec<&str> {
    let all: Vec<&str> = norm.split(' ').filter(|t| !t.is_empty()).collect();
    let numeric = |token: &str| token.starts_with(|c: char| c.is_ascii_digit());
    all.iter()
        .enumerate()
        .filter(|&(index, &token)| {
            let before = index.checked_sub(1).map(|at| all[at]);
            let after = all.get(index + 1).copied();
            match token {
                "mm" => !before.is_some_and(numeric),
                "f" => {
                    !(after.is_some_and(numeric)
                        && before.is_some_and(|mark| mark == "mm" || numeric(mark)))
                }
                // A Sigma line initial beside its word ("Contemporary C").
                "c" | "a" | "s" => !all.iter().any(|word| {
                    ["contemporary", "art", "sports"].contains(word) && word.starts_with(token)
                }),
                _ => true,
            }
        })
        .map(|(_, &token)| token)
        .collect()
}

/// Lensfun sometimes appends a parenthesized manufacturer part number to an
/// otherwise complete model. It is safe to omit that code from the EXIF name;
/// it is not safe to omit descriptive tokens such as AF, IS, or G2. Preserve
/// short generation markers (G2/II) and words in parentheses (manual/macro).
fn without_part_number(model: &str) -> String {
    if let Some((prefix, suffix)) = model.rsplit_once(" (")
        && let Some(code) = suffix.strip_suffix(')')
        && code.len() >= 3
        && code.chars().all(|c| c.is_ascii_alphanumeric())
        && code.chars().any(|c| c.is_ascii_digit())
        && code.chars().any(|c| c.is_ascii_alphabetic())
    {
        return prefix.to_owned();
    }
    model.to_owned()
}

/// A record covering several versions or mounts of one lens lists them after
/// its name ("… OSS I/II", "… f/2.8 Z/E"). The lens writes none of them, or
/// its own: the names it can go by, without the list and with each entry.
fn covered_names(model: &str) -> Vec<String> {
    let Some((name, list)) = model.rsplit_once(' ') else {
        return Vec::new();
    };
    let entries: Vec<&str> = list.split('/').collect();
    if entries.len() < 2
        || entries
            .iter()
            .any(|entry| entry.is_empty() || !entry.chars().all(|c| c.is_ascii_alphabetic()))
    {
        return Vec::new();
    }
    std::iter::once(name.to_owned())
        .chain(entries.iter().map(|entry| format!("{name} {entry}")))
        .collect()
}

pub(crate) fn model_identity(model: &str, maker: &str) -> String {
    let normalized = normalize(model);
    let prefix = normalize(maker);
    let identity = normalized
        .strip_prefix(&format!("{prefix} "))
        .or_else(|| normalized.strip_prefix(&format!("{} ", normalize(&maker_alias(maker)))))
        .unwrap_or(&normalized);
    if maker_alias(maker) == "samyang" {
        for brand in ["rokinon ", "bower ", "samyang "] {
            if let Some(rest) = identity.strip_prefix(brand) {
                return rest.to_owned();
            }
        }
    }
    identity.to_owned()
}

pub(crate) fn camera_for<'a>(
    db: &'a LensDatabase,
    exif: &ExifMetadata,
) -> Option<&'a super::db::CameraRecord> {
    let make = exif.make.as_deref()?;
    let model = exif.model.as_deref()?;
    db.cameras.iter().find(|camera| {
        maker_alias(&camera.maker) == maker_alias(make)
            && model_identity(&camera.model, &camera.maker) == model_identity(model, make)
    })
}

pub(crate) fn image_crop(db: &LensDatabase, exif: &ExifMetadata) -> Option<f64> {
    camera_for(db, exif)
        .map(|camera| camera.crop)
        .filter(|crop| crop.is_finite() && *crop > 0.0)
}

/// Lensfun permits calibration from the same or a larger sensor (4% tolerance).
/// Choose the nearest such sensor instead of extrapolating APS-C data to full frame.
pub(crate) fn calibration_for<'a>(
    db: &'a LensDatabase,
    identity: &LensRecord,
    crop: Option<f64>,
    usable: impl Fn(&LensRecord) -> bool,
) -> Option<&'a LensRecord> {
    let candidates = db
        .records
        .iter()
        .filter(|r| r.maker == identity.maker && r.model == identity.model && usable(r));
    if let Some(crop) = crop {
        candidates
            .filter(|r| crop / r.crop >= 0.96)
            .min_by(|a, b| (crop / a.crop).total_cmp(&(crop / b.crop)))
    } else {
        // Without camera geometry, avoid arbitrarily selecting a sensor variant.
        let mut candidates = candidates;
        let first = candidates.next()?;
        if candidates.any(|r| r.crop != first.crop || r.aspect != first.aspect) {
            None
        } else {
            Some(first)
        }
    }
}

pub fn match_lens<'a>(db: &'a LensDatabase, exif: &ExifMetadata) -> Option<&'a LensRecord> {
    let lens = exif.lens.as_deref()?.trim();
    // A bracketed generation ("… IF-ED [II]") is one the lens ID cannot rule
    // out: the name with and without it must reach the same record.
    if let Some((before, rest)) = lens.split_once('[')
        && let Some((generation, after)) = rest.split_once(']')
        && !generation.is_empty()
        && generation.chars().all(|c| matches!(c, 'I' | 'V' | 'X'))
    {
        let with = match_name(db, exif, &format!("{before}{generation}{after}"))?;
        let without = match_name(db, exif, &format!("{before}{after}"))?;
        return same_correction(db, with, without).then_some(with);
    }
    match_name(db, exif, lens)
}

/// Whether two records correct alike: the same record, or records whose every
/// sensor variant carries the same calibrations. Either answer then applies the
/// same correction, so the tie between them decides nothing.
fn same_correction(db: &LensDatabase, a: &LensRecord, b: &LensRecord) -> bool {
    let variants = |rec: &LensRecord| -> Vec<&LensRecord> {
        db.records
            .iter()
            .filter(|r| r.maker == rec.maker && r.model == rec.model)
            .collect()
    };
    let (a, b) = (variants(a), variants(b));
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| {
            x.crop == y.crop
                && x.aspect == y.aspect
                && x.distortion == y.distortion
                && x.tca == y.tca
                && x.vignetting == y.vignetting
        })
}

/// A record covering one lens on several mounts writes its part number before
/// the mount list ("… B070 Z/RF/X/E"); the lens writes that part number with
/// its own mount letter ("B070X"). Those codes, normalized.
fn part_numbers_with_mount(model: &str) -> Vec<String> {
    let Some((name, list)) = model.rsplit_once(' ') else {
        return Vec::new();
    };
    let part = name.rsplit(' ').next().unwrap_or_default();
    let is_part = part.len() == 4
        && part.starts_with(|c: char| c.is_ascii_uppercase())
        && part[1..].chars().all(|c| c.is_ascii_digit());
    if !is_part || covered_names(model).is_empty() {
        return Vec::new();
    }
    list.split('/')
        .map(|mount| normalize(&format!("{part}{mount}")))
        .collect()
}

fn match_name<'a>(db: &'a LensDatabase, exif: &ExifMetadata, lens: &str) -> Option<&'a LensRecord> {
    let maker = exif.lens_make.as_deref().filter(|m| !m.trim().is_empty());
    let camera = camera_for(db, exif);
    let mut best: Option<(&LensRecord, u32)> = None;
    let mut ambiguous = false;
    for rec in &db.records {
        if let Some(maker) = maker
            && maker_alias(maker) != maker_alias(&rec.maker)
        {
            continue;
        }
        if camera.is_none() && maker.is_none() {
            // Known camera makers are not interchangeable without an explicit lens make.
            // Third-party makers remain eligible on every body.
            let key = maker_alias(&rec.maker);
            if [
                "canon",
                "nikon",
                "sony",
                "fujifilm",
                "olympus",
                "panasonic",
                "pentax",
                "leica",
            ]
            .contains(&key.as_str())
                && exif.make.as_deref().is_some_and(|m| maker_alias(m) != key)
            {
                continue;
            }
        }
        let observed = model_identity(lens, &rec.maker);
        let expected = model_identity(&rec.model, &rec.maker);
        // The names short of the full model that still say which lens it is,
        // and the name the record is listed under.
        let shorter: Vec<String> = std::iter::once(without_part_number(&rec.model))
            .chain(covered_names(&rec.model))
            .chain(std::iter::once(rec.name.clone()))
            .map(|name| model_identity(&name, &rec.maker))
            .collect();
        let mut observed_tokens = tokens(&observed);
        observed_tokens.sort_unstable();
        let exact = observed == expected;
        // Exact EXIF identity also supports adapted glass. Mount compatibility
        // constrains incomplete names only, when EXIF supplies no lens maker.
        if !exact
            && maker.is_none()
            && camera
                .is_some_and(|camera| !rec.mounts.iter().any(|mount| camera.mounts.contains(mount)))
        {
            continue;
        }
        if observed.is_empty() || observed == normalize(&rec.maker) {
            continue;
        }
        let score = if exact {
            3
        } else if shorter.contains(&observed) {
            2
        } else if shorter.iter().any(|name| {
            let mut expected_tokens = tokens(name);
            expected_tokens.sort_unstable();
            observed_tokens == expected_tokens
        }) || part_numbers_with_mount(&rec.model)
            .iter()
            .any(|code| format!(" {observed} ").contains(&format!(" {code} ")))
        {
            1
        } else {
            // A missing model token cannot be inferred from focal/aperture
            // alone: even a unique DB hit could be another generation.
            continue;
        };
        match best {
            None => {
                best = Some((rec, score));
                ambiguous = false;
            }
            Some((_, old)) if score > old => {
                best = Some((rec, score));
                ambiguous = false;
            }
            Some((other, old))
                if score == old
                    && (maker_alias(&rec.maker) != maker_alias(&other.maker)
                        || if score == 3 {
                            expected != model_identity(&other.model, &other.maker)
                        } else {
                            rec.model != other.model
                        })
                    && !same_correction(db, rec, other) =>
            {
                ambiguous = true
            }
            _ => {}
        }
    }
    if ambiguous {
        None
    } else {
        best.map(|(rec, _)| rec)
    }
}
