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

//! Low-level XMP readers: attribute/element/`rdf:li` extraction and rational/curve parsing.

use redlnx_common::utils::parse_bool_str;

/// Extract a float value from XMP content.
pub(crate) fn extract_float_value(content: &str, key: &str) -> Option<f32> {
    let search_key = format!("{}=\"", key);
    if let Some(pos) = content.find(&search_key) {
        let start = pos + search_key.len();
        if let Some(end) = content[start..].find('"') {
            let value_str = &content[start..start + end];
            return value_str.parse().ok();
        }
    }
    None
}

/// Extract an integer value from XMP content.
pub(crate) fn extract_int_value(content: &str, key: &str) -> Option<i32> {
    extract_float_value(content, key).map(|f| f as i32)
}

pub(crate) fn extract_bool_value(content: &str, key: &str) -> Option<bool> {
    let raw = extract_string_value(content, key)?;
    parse_bool_str(&raw)
}

/// Extract a string value from XMP attribute.
pub(crate) fn extract_string_value(content: &str, key: &str) -> Option<String> {
    let search_key = format!("{}=\"", key);
    if let Some(pos) = content.find(&search_key) {
        let start = pos + search_key.len();
        if let Some(end) = content[start..].find('"') {
            return Some(content[start..start + end].to_string());
        }
    }
    None
}

/// Reverse the writer's `escape_xml_attr` entity set (`& " < >`). `&amp;` is
/// undone LAST so a literal `&` already produced by an earlier replace is not
/// re-decoded. Used for custom string attributes (e.g. the lens override key)
/// that `extract_string_value` returns still-escaped.
pub(crate) fn unescape_xml_attr(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Extract a value from XML element content.
/// Example: <tiff:Make>FUJIFILM</tiff:Make> → "FUJIFILM"
pub(crate) fn extract_xml_element(content: &str, tag: &str) -> Option<String> {
    let open_tag = format!("<{}>", tag);
    let close_tag = format!("</{}>", tag);

    if let Some(start_pos) = content.find(&open_tag) {
        let value_start = start_pos + open_tag.len();
        if let Some(end_pos) = content[value_start..].find(&close_tag) {
            return Some(content[value_start..value_start + end_pos].to_string());
        }
    }

    None
}

pub(crate) fn extract_xml_sequence_first_value(content: &str, tag: &str) -> Option<String> {
    let open_tag = format!("<{tag}>");
    let start = content.find(&open_tag)? + open_tag.len();
    let seq_open = content[start..].find("<rdf:Seq>")? + start + "<rdf:Seq>".len();
    let li_open = content[seq_open..].find("<rdf:li>")? + seq_open + "<rdf:li>".len();
    let li_end = content[li_open..].find("</rdf:li>")? + li_open;
    Some(content[li_open..li_end].trim().to_string())
}

pub(crate) fn extract_xml_sequence_values(content: &str, tag: &str) -> Vec<String> {
    let open_tag = format!("<{tag}>");
    let Some(start) = content.find(&open_tag) else {
        return Vec::new();
    };
    let start = start + open_tag.len();
    let Some(seq_start_rel) = content[start..].find("<rdf:Seq>") else {
        return Vec::new();
    };
    let seq_start = start + seq_start_rel + "<rdf:Seq>".len();
    let Some(seq_end_rel) = content[seq_start..].find("</rdf:Seq>") else {
        return Vec::new();
    };
    let seq = &content[seq_start..seq_start + seq_end_rel];
    let mut values = Vec::new();
    let mut cursor = 0usize;

    while let Some(li_start_rel) = seq[cursor..].find("<rdf:li>") {
        let li_start = cursor + li_start_rel + "<rdf:li>".len();
        let Some(li_end_rel) = seq[li_start..].find("</rdf:li>") else {
            break;
        };
        let li_end = li_start + li_end_rel;
        let value = seq[li_start..li_end].trim();
        if !value.is_empty() {
            values.push(value.to_string());
        }
        cursor = li_end + "</rdf:li>".len();
    }

    values
}

/// Every `rdf:li` value inside `tag`, whatever RDF container it uses.
///
/// The `rdf:Seq`-only scanner above serves ordered payloads (curves, masks).
/// Keywords are unordered: some writers put them in an `rdf:Bag`, others
/// in an `rdf:Seq`, and the items may carry attributes. Values come back
/// unescaped — a keyword legitimately contains `&`.
pub(crate) fn extract_xml_container_values(content: &str, tag: &str) -> Vec<String> {
    let Some(block) = element_block(content, tag) else {
        return Vec::new();
    };
    let mut values = Vec::new();
    let mut cursor = 0usize;
    while let Some(open_rel) = block[cursor..].find("<rdf:li") {
        let open = cursor + open_rel;
        let after_name = open + "<rdf:li".len();
        // `<rdf:lix>` is a different element, not an `rdf:li` with attributes.
        if !block[after_name..].starts_with([' ', '\t', '\r', '\n', '>', '/']) {
            cursor = after_name;
            continue;
        }
        let Some(open_end_rel) = block[after_name..].find('>') else {
            break;
        };
        let open_end = after_name + open_end_rel;
        if block[after_name..open_end].ends_with('/') {
            cursor = open_end + 1;
            continue;
        }
        let value_start = open_end + 1;
        let Some(close_rel) = block[value_start..].find("</rdf:li>") else {
            break;
        };
        let value = block[value_start..value_start + close_rel].trim();
        if !value.is_empty() {
            values.push(unescape_xml_attr(value));
        }
        cursor = value_start + close_rel + "</rdf:li>".len();
    }
    values
}

/// The inner text of the first `<tag ...>...</tag>` element, attributes allowed.
fn element_block<'a>(content: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut cursor = 0usize;
    loop {
        let start = cursor + content[cursor..].find(&open)?;
        let after_name = start + open.len();
        if !content[after_name..].starts_with([' ', '\t', '\r', '\n', '>', '/']) {
            cursor = after_name;
            continue;
        }
        let open_end = after_name + content[after_name..].find('>')?;
        if content[after_name..open_end].ends_with('/') {
            return Some("");
        }
        let body_start = open_end + 1;
        let close = format!("</{tag}>");
        let body_end = body_start + content[body_start..].find(&close)?;
        return Some(&content[body_start..body_end]);
    }
}

pub(crate) fn parse_rational_or_float(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some((num, den)) = trimmed.split_once('/') {
        let numerator = num.trim().parse::<f32>().ok()?;
        let denominator = den.trim().parse::<f32>().ok()?;
        if denominator.abs() < f32::EPSILON {
            return None;
        }
        return Some(numerator / denominator);
    }

    trimmed.parse::<f32>().ok()
}

/// Parse a curve string like "0, 0, 64, 64, 128, 128, 192, 192, 255, 255"
pub(crate) fn parse_curve_string(s: &str) -> Option<Vec<(f32, f32)>> {
    let values: Vec<f32> = s
        .split([',', ' '])
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();

    if !values.len().is_multiple_of(2) {
        return None;
    }

    let mut points = Vec::new();
    for i in (0..values.len()).step_by(2) {
        points.push((values[i], values[i + 1]));
    }

    Some(points)
}

pub(crate) fn extract_curve_block(content: &str, tag: &str) -> Option<Vec<(f32, f32)>> {
    let open_tag = format!("<crs:{tag}>");
    let close_tag = format!("</crs:{tag}>");

    if let Some(open_pos) = content.find(&open_tag) {
        let start = open_pos + open_tag.len();
        if let Some(close_rel) = content[start..].find(&close_tag) {
            let block = &content[start..start + close_rel];
            let mut points = Vec::new();
            let mut cursor = 0usize;

            while let Some(li_start_rel) = block[cursor..].find("<rdf:li>") {
                let li_start = cursor + li_start_rel + "<rdf:li>".len();
                if let Some(li_end_rel) = block[li_start..].find("</rdf:li>") {
                    let li_end = li_start + li_end_rel;
                    let li_value = block[li_start..li_end].trim();
                    if let Some(mut parsed) = parse_curve_string(li_value) {
                        points.append(&mut parsed);
                    }
                    cursor = li_end + "</rdf:li>".len();
                } else {
                    break;
                }
            }

            if !points.is_empty() {
                return Some(points);
            }
        }
    }

    None
}

pub(crate) fn extract_tag_inner(content: &str, tag: &str) -> Option<String> {
    let open_tag = format!("<{tag}>");
    let close_tag = format!("</{tag}>");
    let start = content.find(&open_tag)? + open_tag.len();
    let end_rel = content[start..].find(&close_tag)?;
    Some(content[start..start + end_rel].to_string())
}

pub(crate) fn extract_matching_tag_inner(content: &str, tag: &str) -> Option<String> {
    let open_tag = format!("<{tag}>");
    let close_tag = format!("</{tag}>");
    let body_start = content.find(&open_tag)? + open_tag.len();
    let mut depth = 1usize;
    let mut cursor = body_start;

    while depth > 0 {
        let next_open = content[cursor..].find(&open_tag).map(|pos| cursor + pos);
        let next_close = content[cursor..].find(&close_tag).map(|pos| cursor + pos);
        match (next_open, next_close) {
            (Some(open), Some(close)) if open < close => {
                depth += 1;
                cursor = open + open_tag.len();
            }
            (_, Some(close)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(content[body_start..close].to_string());
                }
                cursor = close + close_tag.len();
            }
            _ => return None,
        }
    }

    None
}

pub(crate) fn extract_wrapped_rdf_li_items(block: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut cursor = 0usize;

    while let Some(start_rel) = block[cursor..].find("<rdf:li>") {
        let outer_start = cursor + start_rel;
        let start = outer_start + "<rdf:li>".len();
        let Some(end) = find_matching_wrapped_rdf_li_end(block, outer_start) else {
            break;
        };
        items.push(block[start..end].to_string());
        cursor = end + "</rdf:li>".len();
    }

    items
}

pub(crate) fn find_matching_wrapped_rdf_li_end(block: &str, outer_start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut cursor = outer_start;

    while cursor < block.len() {
        let remainder = &block[cursor..];
        if remainder.starts_with("<rdf:li>") {
            depth += 1;
            cursor += "<rdf:li>".len();
            continue;
        }
        if remainder.starts_with("</rdf:li>") {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(cursor);
            }
            cursor += "</rdf:li>".len();
            continue;
        }
        cursor += remainder.chars().next()?.len_utf8();
    }

    None
}

pub(crate) fn extract_top_level_rdf_li_items(block: &str) -> Vec<String> {
    extract_top_level_rdf_li_items_checked(block).unwrap_or_default()
}

pub(crate) fn extract_top_level_rdf_li_items_checked(block: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut cursor = 0usize;
    let mut depth = 0usize;
    let mut item_start: Option<usize> = None;

    while let Some(open_rel) = block[cursor..].find("<rdf:li") {
        let open_start = cursor + open_rel;
        let tag_end_rel = block[open_start..].find('>')?;
        let tag_end = open_start + tag_end_rel;
        let tag = &block[open_start..=tag_end];

        if depth == 0 {
            item_start = Some(open_start);
        }

        if tag.ends_with("/>") {
            if depth == 0 {
                items.push(block[open_start..=tag_end].to_string());
                item_start = None;
            }
            cursor = tag_end + 1;
            continue;
        }

        depth += 1;
        cursor = tag_end + 1;

        while depth > 0 {
            let next_open = block[cursor..].find("<rdf:li").map(|pos| cursor + pos);
            let next_close = block[cursor..].find("</rdf:li>").map(|pos| cursor + pos);

            match (next_open, next_close) {
                (Some(open), Some(close)) if open < close => {
                    let nested_end_rel = block[open..].find('>')?;
                    let nested_end = open + nested_end_rel;
                    let nested_tag = &block[open..=nested_end];
                    if !nested_tag.ends_with("/>") {
                        depth += 1;
                    }
                    cursor = nested_end + 1;
                }
                (_, Some(close)) => {
                    depth -= 1;
                    cursor = close + "</rdf:li>".len();
                    if depth == 0 {
                        if let Some(start) = item_start.take() {
                            items.push(block[start..cursor].to_string());
                        }
                        break;
                    }
                }
                _ => return None,
            }
        }
    }

    Some(items)
}
