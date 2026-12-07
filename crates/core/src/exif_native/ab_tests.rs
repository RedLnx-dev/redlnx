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

use super::*;
use std::path::PathBuf;

/// Native reader against kamadak-exif on real files, field by field: same
/// count, same order, same tag names, same display strings with and without
/// unit. Counting fields is not equivalence — `raw_tags` carries the strings,
/// and the vendor fallbacks parse them back into ISO and aperture.
/// Env-gated: the RAW assets are per-box and gitignored.
#[test]
#[ignore = "requires REDLNX_EXIF_AB_PATHS"]
fn native_parser_matches_kamadak_field_by_field() {
    let files = ab_files();
    let mut containers = 0usize;
    let mut fields = 0usize;
    let mut mismatches: Vec<String> = Vec::new();

    for path in &files {
        let bytes = std::fs::read(path).expect("read corpus file");
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut payloads = containers_of(&bytes);
        payloads.push(("container", bytes));
        for (kind, payload) in payloads {
            let reference = if kind == "container" {
                exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&payload))
            } else {
                exif::Reader::new().read_raw(payload.clone())
            };
            let native = if kind == "container" {
                parse_container(&payload)
            } else {
                parse_tiff(&payload)
            };
            match (reference, native) {
                (Ok(reference), Ok(native)) => {
                    containers += 1;
                    fields += native.fields().len();
                    mismatches.extend(
                        compare(&reference, &native)
                            .into_iter()
                            .map(|difference| format!("{name} [{kind}]: {difference}")),
                    );
                }
                (Err(reference), Err(_)) => {
                    let _ = reference;
                    containers += 1;
                }
                (Ok(_), Err(native)) => mismatches.push(format!(
                    "{name} [{kind}]: kamadak parsed, native failed with {native}"
                )),
                (Err(reference), Ok(_)) => mismatches.push(format!(
                    "{name} [{kind}]: kamadak failed with {reference}, native parsed"
                )),
            }
        }
    }

    eprintln!(
        "EXIF_AB summary files={} containers={containers} fields={fields} mismatches={}",
        files.len(),
        mismatches.len()
    );
    assert!(
        mismatches.is_empty(),
        "native/kamadak differences ({} of them, first 40 shown):\n{}",
        mismatches.len(),
        mismatches
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    // A native reader that failed everywhere is caught above, as one
    // "kamadak parsed, native failed" per container; what the run still has to
    // prove is that it compared anything at all.
    assert!(
        containers > 0 && fields > 0,
        "nothing compared: {containers} containers, {fields} fields"
    );
}

fn compare(reference: &exif::Exif, native: &Exif) -> Vec<String> {
    let mut out = Vec::new();
    if reference.little_endian() != native.little_endian() {
        out.push(format!(
            "byte order: native {} vs kamadak {}",
            native.little_endian(),
            reference.little_endian()
        ));
    }
    if reference.fields().len() != native.fields().len() {
        out.push(format!(
            "field count: native {} vs kamadak {}",
            native.fields().len(),
            reference.fields().len()
        ));
        return out;
    }
    for (theirs, ours) in reference.fields().zip(native.fields()) {
        let at = format!("{}#{}", theirs.tag, theirs.ifd_num.index());
        if theirs.ifd_num.index() != ours.ifd_num {
            out.push(format!("{at}: ifd {} vs {}", ours.ifd_num, theirs.ifd_num));
        }
        if theirs.tag.number() != ours.tag.number() {
            out.push(format!(
                "{at}: tag number {:#x} vs {:#x}",
                ours.tag.number(),
                theirs.tag.number()
            ));
        }
        let (their_name, our_name) = (theirs.tag.to_string(), ours.tag.to_string());
        if their_name != our_name {
            out.push(format!("{at}: name {our_name} vs {their_name}"));
        }
        let (their_value, our_value) = (theirs.display_value().to_string(), ours.display_value());
        if their_value != our_value {
            out.push(format!("{at}: value {our_value:?} vs {their_value:?}"));
        }
        let their_unit = theirs.display_value().with_unit(reference).to_string();
        let our_unit = native.display_with_unit(ours);
        if their_unit != our_unit {
            out.push(format!("{at}: with unit {our_unit:?} vs {their_unit:?}"));
        }
    }
    let expected = reference_metadata(reference);
    let actual = crate::exif_normalizer::build_metadata(native, None);
    if expected != actual {
        out.push(format!(
            "normalized metadata: native {actual:?} vs oracle {expected:?}"
        ));
    }
    out
}

/// Convert typed oracle fields without reparsing their bytes; raw_tags remain
/// formatted by the oracle, independently of the production formatter.
fn reference_metadata(reference: &exif::Exif) -> redlnx_common::ExifMetadata {
    use exif::Value as Oracle;
    let fields: Vec<_> = reference
        .fields()
        .map(|field| {
            let context = match field.tag.context() {
                exif::Context::Tiff => Context::Tiff,
                exif::Context::Exif => Context::Exif,
                exif::Context::Gps => Context::Gps,
                exif::Context::Interop => Context::Interop,
                _ => panic!("unsupported EXIF oracle context"),
            };
            let value = match &field.value {
                Oracle::Byte(v) => Value::Byte(v.clone()),
                Oracle::Ascii(v) => Value::Ascii(v.clone()),
                Oracle::Short(v) => Value::Short(v.clone()),
                Oracle::Long(v) => Value::Long(v.clone()),
                Oracle::Rational(v) => Value::Rational(
                    v.iter()
                        .map(|r| value::Rational {
                            num: r.num,
                            denom: r.denom,
                        })
                        .collect(),
                ),
                Oracle::SByte(v) => Value::SByte(v.clone()),
                Oracle::Undefined(v, offset) => Value::Undefined(v.clone(), *offset),
                Oracle::SShort(v) => Value::SShort(v.clone()),
                Oracle::SLong(v) => Value::SLong(v.clone()),
                Oracle::SRational(v) => Value::SRational(
                    v.iter()
                        .map(|r| value::SRational {
                            num: r.num,
                            denom: r.denom,
                        })
                        .collect(),
                ),
                Oracle::Float(v) => Value::Float(v.clone()),
                Oracle::Double(v) => Value::Double(v.clone()),
                Oracle::Unknown(kind, count, offset) => Value::Unknown(*kind, *count, *offset),
            };
            Field {
                tag: Tag(context, field.tag.number()),
                ifd_num: field.ifd_num.index(),
                value,
            }
        })
        .collect();
    let index = fields
        .iter()
        .enumerate()
        .map(|(at, field)| ((field.ifd_num, field.tag), at))
        .collect();
    let oracle = Exif {
        fields,
        index,
        little_endian: reference.little_endian(),
    };
    let mut metadata = crate::exif_normalizer::build_metadata(&oracle, None);
    metadata.raw_tags = reference
        .fields()
        .filter_map(|field| {
            let value = field.display_value().with_unit(reference).to_string();
            (value.len() < 512).then(|| (field.tag.to_string(), value))
        })
        .collect();
    metadata
}

/// Every TIFF payload the extraction chain would hand a parser: the container
/// itself, and each embedded `FFD8 FFE1 … Exif` window that link 3 scans for.
fn containers_of(bytes: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut out: Vec<(&'static str, Vec<u8>)> = Vec::new();
    if is_tiff(bytes) {
        out.push(("tiff", bytes.to_vec()));
    }
    let mut at = 0usize;
    while at + 12 <= bytes.len() {
        if bytes[at] == 0xFF
            && bytes[at + 1] == 0xD8
            && bytes[at + 2] == 0xFF
            && bytes[at + 3] == 0xE1
            && &bytes[at + 6..at + 12] == b"Exif\x00\x00"
        {
            let end = (at + 80 * 1024).min(bytes.len());
            let window = &bytes[at..end];
            if let Ok(payload) = jpeg::exif_payload(window) {
                out.push(("app1", payload));
            }
            at = end;
        } else {
            at += 1;
        }
    }
    out
}

fn ab_files() -> Vec<PathBuf> {
    let roots = std::env::var_os("REDLNX_EXIF_AB_PATHS")
        .map(|value| std::env::split_paths(&value).collect::<Vec<_>>())
        .filter(|paths| !paths.is_empty())
        .expect("REDLNX_EXIF_AB_PATHS must contain RAW files or directories");
    let mut files: Vec<PathBuf> = Vec::new();
    for root in roots {
        if root.is_dir() {
            files.extend(
                std::fs::read_dir(&root)
                    .expect("read AB directory")
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.is_file()),
            );
        } else {
            files.push(root);
        }
    }
    files.retain(|path| {
        path.extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                crate::files::is_raw_extension(&extension.to_ascii_lowercase())
                    || matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "jpg" | "jpeg" | "tif" | "tiff" | "png" | "webp" | "heic" | "heif" | "avif"
                    )
            })
    });
    files.sort();
    assert!(!files.is_empty(), "no RAW files in the AB paths");
    files
}
