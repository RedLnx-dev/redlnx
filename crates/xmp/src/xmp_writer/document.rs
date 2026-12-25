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

//! Low-level XMP document edit primitives: sequence blocks, self-closing tags, description attrs.

use super::format::*;

pub(crate) fn build_self_closing_tag(tag_name: &str, attrs: &[(&str, String)]) -> String {
    let joined = attrs
        .iter()
        .map(|(key, value)| format!(r#"{key}="{}""#, escape_xml_attr(value)))
        .collect::<Vec<_>>()
        .join("\n     ");
    format!("<{tag_name}\n     {joined}/>")
}

pub(crate) fn upsert_self_closing_tag(
    content: &str,
    tag_name: &str,
    attrs: &[(&str, String)],
) -> String {
    let open_tag = format!("<{tag_name}");
    let replacement = build_self_closing_tag(tag_name, attrs);

    if let Some(start) = content.find(&open_tag)
        && let Some(end_rel) = content[start..].find("/>")
    {
        let end = start + end_rel + 2;
        let mut out = content.to_string();
        out.replace_range(start..end, &replacement);
        return out;
    }

    if let Some(insert_pos) = description_close_tag_position(content) {
        let mut out = content.to_string();
        out.insert_str(insert_pos, &format!("\n    {}\n", replacement));
        return out;
    }

    content.to_string()
}

pub(crate) fn build_sequence_block(tag_name: &str, values: &[String]) -> String {
    build_prefixed_sequence_block(&format!("crs:{tag_name}"), values)
}

pub(crate) fn build_prefixed_sequence_block(tag_name: &str, values: &[String]) -> String {
    let items = values
        .iter()
        .map(|value| format!("      <rdf:li>{}</rdf:li>", escape_xml_text(value)))
        .collect::<Vec<_>>()
        .join("\n");
    format!("<{tag_name}>\n     <rdf:Seq>\n{items}\n     </rdf:Seq>\n    </{tag_name}>")
}

pub(crate) fn replace_sequence_block(content: &str, tag_name: &str, values: &[String]) -> String {
    let open_tag = format!("<crs:{tag_name}>");
    let close_tag = format!("</crs:{tag_name}>");
    let replacement = if values.is_empty() {
        String::new()
    } else {
        build_sequence_block(tag_name, values)
    };

    if let Some(start) = content.find(&open_tag)
        && let Some(end_rel) = content[start..].find(&close_tag)
    {
        let end = start + end_rel + close_tag.len();
        let mut out = content.to_string();
        out.replace_range(start..end, &replacement);
        return out;
    }

    if replacement.is_empty() {
        return content.to_string();
    }

    if let Some(insert_pos) = description_close_tag_position(content) {
        let mut out = content.to_string();
        out.insert_str(insert_pos, &format!("\n    {}\n", replacement));
        return out;
    }

    content.to_string()
}

pub(crate) fn replace_prefixed_sequence_block(
    content: &str,
    tag_name: &str,
    values: &[String],
) -> String {
    let open_tag = format!("<{tag_name}>");
    let close_tag = format!("</{tag_name}>");
    let replacement = if values.is_empty() {
        String::new()
    } else {
        build_prefixed_sequence_block(tag_name, values)
    };

    if let Some(start) = content.find(&open_tag)
        && let Some(end_rel) = content[start..].find(&close_tag)
    {
        let end = start + end_rel + close_tag.len();
        let mut out = content.to_string();
        out.replace_range(start..end, &replacement);
        return out;
    }
    if replacement.is_empty() {
        return content.to_string();
    }
    if let Some(insert_pos) = description_close_tag_position(content) {
        let mut out = content.to_string();
        out.insert_str(insert_pos, &format!("\n    {replacement}\n"));
        return out;
    }
    content.to_string()
}

pub(crate) fn set_description_attr(content: &str, key: &str, value: &str) -> String {
    let Some((start, end)) = description_open_tag_bounds(content) else {
        return content.to_string();
    };

    let attr_prefix = format!("{key}=\"");
    let head = &content[start..end];
    let escaped = escape_xml_attr(value);

    if let Some(rel_pos) = head.find(&attr_prefix) {
        let value_start = start + rel_pos + attr_prefix.len();
        if let Some(end_rel) = content[value_start..].find('"') {
            let value_end = value_start + end_rel;
            let mut out = content.to_string();
            out.replace_range(value_start..value_end, &escaped);
            return out;
        }
    }

    // A self-closing description takes the attribute before its `/>`.
    let insert_at = if content[..end].ends_with('/') {
        end - 1
    } else {
        end
    };
    let mut out = content.to_string();
    out.insert_str(insert_at, &format!("\n    {key}=\"{escaped}\""));
    out
}

/// Sets the simple property `key` as an attribute of the first
/// `rdf:Description`, its one form in the file: the element form under any
/// description, the attribute on a later description and a single-quoted
/// attribute are dropped first. Readers take the first value they meet, other
/// applications may take another, so two forms of one property disagree.
pub(crate) fn set_simple_property(content: &str, key: &str, value: &str) -> String {
    set_description_attr(&drop_other_property_forms(content, key), key, value)
}

/// Removes the simple property `key` in every form [`set_simple_property`]
/// knows: the attribute of the first `rdf:Description` and all the others.
pub(crate) fn remove_simple_property(content: &str, key: &str) -> String {
    remove_description_attr(&drop_other_property_forms(content, key), key)
}

fn drop_other_property_forms(content: &str, key: &str) -> String {
    use quick_xml::{Reader, events::Event};

    let mark = super::keywords::byte_order_mark(content);
    let mut reader = Reader::from_str(content);
    reader.config_mut().check_end_names = false;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    // Each open element: whether it is a description, and where it starts
    // when it is a `key` element directly under one.
    let mut stack: Vec<(bool, Option<usize>)> = Vec::new();
    let mut descriptions = 0usize;
    loop {
        let start = mark + reader.buffer_position() as usize;
        let event = reader.read_event();
        let end = mark + reader.buffer_position() as usize;
        let (tag, empty) = match &event {
            Ok(Event::Start(tag)) => (tag, false),
            Ok(Event::Empty(tag)) => (tag, true),
            Ok(Event::End(_)) => {
                if let Some((_, Some(from))) = stack.pop() {
                    ranges.push((from, end));
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let name = tag.name();
        let is_description = name.as_ref() == b"rdf:Description";
        if is_description {
            descriptions += 1;
            let quotes: &[char] = if descriptions == 1 {
                &['\'']
            } else {
                &['"', '\'']
            };
            ranges.extend(attribute_ranges(&content[start..end], start, key, quotes));
        }
        let property = stack.last().is_some_and(|(description, _)| *description)
            && name.as_ref() == key.as_bytes();
        match (property, empty) {
            (true, true) => ranges.push((start, end)),
            (_, false) => stack.push((is_description, property.then_some(start))),
            (false, true) => {}
        }
    }
    let mut out = content.to_string();
    ranges.sort_unstable();
    for (start, end) in ranges.into_iter().rev() {
        // The indentation and line break before the removed text go with it.
        let start = out[..start].trim_end().len();
        out.replace_range(start..end, "");
    }
    out
}

/// `key=…` attributes quoted with one of `quotes` in the open tag `tag`,
/// which starts at `offset` in the document, each with the blank before it.
fn attribute_ranges<'a>(
    tag: &'a str,
    offset: usize,
    key: &'a str,
    quotes: &'a [char],
) -> impl Iterator<Item = (usize, usize)> + 'a {
    tag.match_indices(key).filter_map(move |(at, _)| {
        if !tag[..at].ends_with(char::is_whitespace) {
            return None;
        }
        let rest = tag[at + key.len()..]
            .trim_start()
            .strip_prefix('=')?
            .trim_start();
        let quote = rest.chars().next().filter(|quote| quotes.contains(quote))?;
        let close = rest[1..].find(quote)? + 2;
        let end = tag.len() - rest.len() + close;
        Some((offset + tag[..at].trim_end().len(), offset + end))
    })
}

/// Declares the `xmp` prefix on the first `rdf:Description` when neither it
/// nor an enclosing element does, so an `xmp:` attribute set there is bound.
pub(crate) fn declare_xmp_namespace(content: &str) -> String {
    match description_open_tag_bounds(content) {
        Some((_, end)) if !content[..end].contains("xmlns:xmp=") => {
            set_description_attr(content, "xmlns:xmp", "http://ns.adobe.com/xap/1.0/")
        }
        _ => content.to_string(),
    }
}

/// True when the `<rdf:Description …>` open tag already carries `key="…"`.
pub(crate) fn description_attr_present(content: &str, key: &str) -> bool {
    let Some((start, end)) = description_open_tag_bounds(content) else {
        return false;
    };
    content[start..end].contains(&format!("{key}=\""))
}

pub(crate) fn remove_description_attr(content: &str, key: &str) -> String {
    let Some((start, end)) = description_open_tag_bounds(content) else {
        return content.to_string();
    };

    let attr_prefix = format!("{key}=\"");
    let head = &content[start..end];
    // A name of another namespace that ends like `key` is not this attribute.
    let Some((rel_pos, _)) = head
        .match_indices(&attr_prefix)
        .find(|(at, _)| head[..*at].ends_with(char::is_whitespace))
    else {
        return content.to_string();
    };

    let attr_start = start + rel_pos;
    let value_start = attr_start + attr_prefix.len();
    let Some(end_rel) = content[value_start..].find('"') else {
        return content.to_string();
    };
    let value_end = value_start + end_rel + 1;

    let line_start = content[..attr_start]
        .rfind('\n')
        .map(|idx| idx + 1)
        .unwrap_or(attr_start);
    let remove_start = if content[line_start..attr_start].trim().is_empty() {
        line_start
    } else {
        attr_start
    };

    let mut out = content.to_string();
    out.replace_range(remove_start..value_end, "");
    out
}

pub(crate) fn description_open_tag_bounds(content: &str) -> Option<(usize, usize)> {
    let start = content.find("<rdf:Description")?;
    let end_rel = content[start..].find('>')?;
    Some((start, start + end_rel))
}

pub(crate) fn description_close_tag_position(content: &str) -> Option<usize> {
    let (start, open_end) = description_open_tag_bounds(content)?;
    if content[start..=open_end].trim_end().ends_with("/>") {
        return None;
    }

    let open_tag = "<rdf:Description";
    let close_tag = "</rdf:Description>";
    let mut depth = 1usize;
    let mut cursor = open_end + 1;
    while depth > 0 {
        let next_open = content[cursor..].find(open_tag).map(|pos| cursor + pos);
        let next_close = content[cursor..].find(close_tag).map(|pos| cursor + pos);
        match (next_open, next_close) {
            (Some(open), Some(close)) if open < close => {
                let tag_end = open + content[open..].find('>')?;
                if !content[open..=tag_end].trim_end().ends_with("/>") {
                    depth += 1;
                }
                cursor = tag_end + 1;
            }
            (_, Some(close)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(close);
                }
                cursor = close + close_tag.len();
            }
            _ => return None,
        }
    }

    None
}
