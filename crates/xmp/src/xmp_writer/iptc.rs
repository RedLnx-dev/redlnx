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

//! The IPTC and rights fields of a photo, in the properties the IPTC Photo
//! Metadata Standard gives them in XMP. An edit rewrites the properties it
//! changes and keeps every other byte of the packet.

use std::collections::BTreeMap;

use redlnx_common::{PhotoStyleError, Result, canonical_io::CanonicalWriteGuard};

use super::XmpWriter;
use super::keywords::{FoundProperty, edit_locked, is_xml_text, scan_properties, splice};

/// Values by field key ([`iptc_keys`]). In a read a missing key is a field the
/// packet does not have; in an edit it is one left alone, and an empty value
/// takes the field out.
pub type IptcFields = BTreeMap<String, String>;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
const RIGHTS: &str = "http://ns.adobe.com/xap/1.0/rights/";
pub(super) const CORE: &str = "http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/";
const EXT: &str = "http://iptc.org/std/Iptc4xmpExt/2008-02-29/";
pub(super) const CONTACT: &str = "Iptc4xmpCore:CreatorContactInfo";

/// How a property holds its value.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Text,
    /// One text per language; the default one is read and written.
    Alternatives,
    /// Names in order, `;` between them.
    Sequence,
    /// Names in no order, `,` or `;` between them. In a list a name that holds
    /// a separator is in double quotes.
    Bag,
    /// One field of the creator's contact structure.
    Contact,
}

struct Field {
    key: &'static str,
    /// The property's qualified name; a contact field's name in its structure.
    name: &'static str,
    uri: &'static str,
    form: Form,
}

const fn field(key: &'static str, name: &'static str, uri: &'static str, form: Form) -> Field {
    Field {
        key,
        name,
        uri,
        form,
    }
}

static FIELDS: [Field; 31] = [
    field("title", "dc:title", DC, Form::Alternatives),
    field("headline", "photoshop:Headline", PHOTOSHOP, Form::Text),
    field("caption", "dc:description", DC, Form::Alternatives),
    field(
        "captionWriter",
        "photoshop:CaptionWriter",
        PHOTOSHOP,
        Form::Text,
    ),
    field(
        "altText",
        "Iptc4xmpCore:AltTextAccessibility",
        CORE,
        Form::Alternatives,
    ),
    field(
        "extDescr",
        "Iptc4xmpCore:ExtDescrAccessibility",
        CORE,
        Form::Alternatives,
    ),
    field("event", "Iptc4xmpExt:Event", EXT, Form::Alternatives),
    field("persons", "Iptc4xmpExt:PersonInImage", EXT, Form::Bag),
    field("creator", "dc:creator", DC, Form::Sequence),
    field(
        "creatorTitle",
        "photoshop:AuthorsPosition",
        PHOTOSHOP,
        Form::Text,
    ),
    field("contactAddress", "CiAdrExtadr", CORE, Form::Contact),
    field("contactCity", "CiAdrCity", CORE, Form::Contact),
    field("contactRegion", "CiAdrRegion", CORE, Form::Contact),
    field("contactPostcode", "CiAdrPcode", CORE, Form::Contact),
    field("contactCountry", "CiAdrCtry", CORE, Form::Contact),
    field("contactPhone", "CiTelWork", CORE, Form::Contact),
    field("contactEmail", "CiEmailWork", CORE, Form::Contact),
    field("contactUrl", "CiUrlWork", CORE, Form::Contact),
    field("copyright", "dc:rights", DC, Form::Alternatives),
    field("copyrightStatus", "xmpRights:Marked", RIGHTS, Form::Text),
    field(
        "usageTerms",
        "xmpRights:UsageTerms",
        RIGHTS,
        Form::Alternatives,
    ),
    field("copyrightUrl", "xmpRights:WebStatement", RIGHTS, Form::Text),
    field("credit", "photoshop:Credit", PHOTOSHOP, Form::Text),
    field("source", "photoshop:Source", PHOTOSHOP, Form::Text),
    field(
        "instructions",
        "photoshop:Instructions",
        PHOTOSHOP,
        Form::Text,
    ),
    field(
        "jobId",
        "photoshop:TransmissionReference",
        PHOTOSHOP,
        Form::Text,
    ),
    field("sublocation", "Iptc4xmpCore:Location", CORE, Form::Text),
    field("city", "photoshop:City", PHOTOSHOP, Form::Text),
    field("state", "photoshop:State", PHOTOSHOP, Form::Text),
    field("country", "photoshop:Country", PHOTOSHOP, Form::Text),
    field("countryCode", "Iptc4xmpCore:CountryCode", CORE, Form::Text),
];

/// Every field, by key.
pub fn iptc_keys() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|field| field.key)
}

fn scan(
    content: &str,
    wanted: impl Fn(&Field) -> bool,
) -> std::result::Result<super::keywords::PropertyScan, String> {
    scan_properties(content, &|ns, name| {
        let local = name.rsplit(|b| *b == b':').next().unwrap_or(name);
        let known = |qualified: &'static str, uri: &str| {
            let same = match ns {
                quick_xml::name::ResolveResult::Bound(ns) => {
                    ns.as_ref() == uri.as_bytes()
                        && qualified.as_bytes().ends_with(local)
                        && qualified.len() > local.len()
                        && qualified.as_bytes()[qualified.len() - local.len() - 1] == b':'
                }
                _ => false,
            };
            same.then_some(qualified)
        };
        FIELDS
            .iter()
            .filter(|field| wanted(field))
            .find_map(|field| match field.form {
                Form::Contact => known(CONTACT, CORE),
                _ => known(field.name, field.uri),
            })
    })
}

impl Form {
    fn separators(self) -> &'static [char] {
        match self {
            Form::Sequence => &[';'],
            _ => &[';', ','],
        }
    }
}

const DEFAULT_LANGUAGE: &str = "x-default";

fn value_of(form: Form, found: &FoundProperty) -> String {
    let names = |between: &str| {
        let quoted = |name: &str| name.starts_with('"') || name.contains(form.separators());
        if found.items.is_empty() {
            return found.plain.trim().to_string();
        }
        let names = found.items.iter().map(|item| match item.trim() {
            name if quoted(name) => format!("\"{}\"", name.replace('"', "\"\"")),
            name => name.to_string(),
        });
        names.collect::<Vec<_>>().join(between)
    };
    match form {
        Form::Sequence => names("; "),
        Form::Bag => names(", "),
        _ => {
            // Without a default language the first one stands for it.
            let default = found
                .languages
                .iter()
                .position(|language| language.eq_ignore_ascii_case(DEFAULT_LANGUAGE))
                .unwrap_or(0);
            let text = found.items.get(default).unwrap_or(&found.plain);
            text.trim().to_string()
        }
    }
}

/// The names of a list as [`value_of`] writes it.
fn split_names(list: &str, separators: &[char]) -> Vec<String> {
    let mut names = vec![String::new()];
    let mut quoted = false;
    let mut chars = list.chars().peekable();
    while let Some(c) = chars.next() {
        let name = names.last_mut().expect("never empty");
        if c == '"' && quoted && chars.next_if_eq(&'"').is_some() {
            name.push('"');
        } else if c == '"' && (quoted || name.trim().is_empty()) {
            quoted = !quoted;
        } else if !quoted && separators.contains(&c) {
            names.push(String::new());
        } else {
            name.push(c);
        }
    }
    names
        .into_iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect()
}

/// The fields a packet holds.
pub fn read_iptc(content: &str) -> std::result::Result<IptcFields, String> {
    let scan = scan(content, |_| true)?;
    let mut fields = IptcFields::new();
    for found in &scan.found {
        if found.name == CONTACT {
            for (name, value, _) in &found.fields {
                let known = FIELDS
                    .iter()
                    .find(|field| field.form == Form::Contact && field.name == name);
                if let Some(field) = known
                    && !value.trim().is_empty()
                {
                    fields.insert(field.key.into(), value.trim().into());
                }
            }
            continue;
        }
        if let Some(field) = FIELDS.iter().find(|field| field.name == found.name) {
            let value = value_of(field.form, found);
            if !value.is_empty() {
                fields.insert(field.key.into(), value);
            }
        }
    }
    Ok(fields)
}

fn element(name: &str, uri: &str, attributes: &str, body: &str) -> String {
    let prefix = name.split(':').next().unwrap_or_default();
    format!("<{name} xmlns:{prefix}=\"{uri}\"{attributes}>{body}</{name}>")
}

fn array(kind: &str, items: &str) -> String {
    format!("<rdf:{kind} xmlns:rdf=\"{RDF}\">{items}</rdf:{kind}>")
}

fn default_item(value: &str) -> String {
    format!(
        "<rdf:li xmlns:rdf=\"{RDF}\" xml:lang=\"{DEFAULT_LANGUAGE}\">{}</rdf:li>",
        quick_xml::escape::escape(value)
    )
}

fn block(field: &Field, value: &str) -> String {
    let names = || -> String {
        split_names(value, field.form.separators())
            .iter()
            .map(|name| format!("<rdf:li>{}</rdf:li>", quick_xml::escape::escape(name)))
            .collect()
    };
    let body = match field.form {
        Form::Alternatives => array("Alt", &default_item(value)),
        Form::Sequence => array("Seq", &names()),
        Form::Bag => array("Bag", &names()),
        Form::Text | Form::Contact => quick_xml::escape::escape(value).into_owned(),
    };
    element(field.name, field.uri, "", &body)
}

/// `content` with `change` made to it ([`IptcFields`]).
fn apply(content: &str, change: &IptcFields) -> std::result::Result<String, String> {
    if let Some(key) = change
        .keys()
        .find(|key| !iptc_keys().any(|known| known == *key))
    {
        return Err(format!("unknown IPTC field: {key}"));
    }
    let scan = scan(content, |field| change.contains_key(field.key))?;
    let mut blocks = String::new();
    let mut edits = Vec::new();
    let mut contact = Vec::new();
    for field in &FIELDS {
        let Some(value) = change.get(field.key).map(|value| value.trim()) else {
            continue;
        };
        if field.form == Form::Contact {
            for found in scan.found.iter().filter(|found| found.name == CONTACT) {
                if found.structure.is_none() {
                    return Err("unsupported scalar creator contact".into());
                }
                for (name, _, span) in &found.fields {
                    if name == field.name {
                        edits.push((span.clone(), String::new()));
                    }
                }
            }
            if !value.is_empty() {
                contact.push((field.name, quick_xml::escape::escape(value)));
            }
            continue;
        }

        let mut written = false;
        for found in scan.found.iter().filter(|found| found.name == field.name) {
            if field.form == Form::Alternatives
                && !value.is_empty()
                && let Some(first) = found.item_spans.first()
            {
                // Add a default without turning the first translation into one.
                for (lang, span) in found.languages.iter().zip(&found.item_spans) {
                    if lang.eq_ignore_ascii_case(DEFAULT_LANGUAGE) {
                        edits.push((span.clone(), String::new()));
                    }
                }
                edits.push((first.start..first.start, default_item(value)));
                written = true;
            } else {
                edits.push((found.span.clone(), String::new()));
            }
        }
        if !written && !value.is_empty() {
            blocks.push_str(&block(field, value));
        }
    }
    if !contact.is_empty() {
        let body = || -> String {
            contact
                .iter()
                .map(|(name, value)| element(&format!("Iptc4xmpCore:{name}"), CORE, "", value))
                .collect()
        };
        if let Some(found) = scan.found.iter().find(|found| found.name == CONTACT) {
            let (start, end, tag, empty) = found.structure.as_ref().ok_or("invalid contact")?;
            if found.compact {
                // The namespace declaration must not shadow a binding used by
                // another field of the structure.
                let mut prefix = "ci".to_string();
                while content.contains(&format!("{prefix}:"))
                    || content.contains(&format!("xmlns:{prefix}"))
                {
                    prefix.push('_');
                }
                let mut attrs = format!(" xmlns:{prefix}=\"{CORE}\"");
                for (name, value) in &contact {
                    attrs.push_str(&format!(" {prefix}:{name}=\"{value}\""));
                }
                let at = start + 1 + tag.len();
                edits.push((at..at, attrs));
            } else if *empty {
                edits.push((end - 2..*end, format!(">{}</{tag}>", body())));
            } else {
                edits.push((*end..*end, body()));
            }
        } else {
            let resource = format!(" xmlns:rdf=\"{RDF}\" rdf:parseType=\"Resource\"");
            blocks.push_str(&element(CONTACT, CORE, &resource, &body()));
        }
    }
    let out = splice(content, scan.description, edits, &blocks)?;
    read_iptc(&out)?;
    Ok(out)
}

/// Apply `change` onto an existing XMP packet (or an empty metadata packet when
/// `content` is `None`) in memory, without touching the filesystem.
pub fn apply_iptc_to_packet(
    content: Option<&str>,
    change: &IptcFields,
) -> std::result::Result<String, String> {
    if !change.values().all(|value| is_xml_text(value)) {
        return Err("an IPTC field contains an invalid XML character".into());
    }
    apply(
        content.unwrap_or(super::keywords::EMPTY_METADATA_PACKET),
        change,
    )
}

impl XmpWriter {
    /// Makes `change` to the locked sidecar, creating it when the photo has
    /// none. No other property is rewritten.
    pub fn write_iptc_locked(
        &self,
        guard: &CanonicalWriteGuard,
        photo: &std::path::Path,
        original: Option<String>,
        change: &IptcFields,
    ) -> Result<()> {
        if !change.values().all(|value| is_xml_text(value)) {
            return Err(PhotoStyleError::XmpParse(
                "an IPTC field contains an invalid XML character".into(),
            ));
        }
        let mut seed = original
            .is_none()
            .then(|| crate::embedded_packet(photo))
            .flatten();
        if let Some(packet) = &mut seed
            && !crate::xmp_load::develop_to_apply(packet, photo)
        {
            let bytes = crate::identity::strip_develop_properties(packet.as_bytes())
                .map_err(PhotoStyleError::XmpParse)?;
            *packet = String::from_utf8(bytes)
                .map_err(|error| PhotoStyleError::XmpParse(error.to_string()))?;
        }
        edit_locked(guard, original, seed, |content| apply(content, change))
    }
}
