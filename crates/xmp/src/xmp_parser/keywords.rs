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

//! Keywords from an XMP sidecar: `dc:subject` and `lr:hierarchicalSubject`.
//!
//! Many tools write `dc:subject`, so this reader is how an in-place ingress
//! learns keywords without a `.lrcat` import.
//!
//! `Places|Italy|Milan` becomes a root→leaf path, not a flat tag: the catalog
//! stores ancestry as parent links.
//!
//! The sidecar is authoritative; the catalog indexes these paths.

use std::collections::HashSet;
use std::path::Path;

use super::extract::extract_xml_container_values;

/// Path separator inside `lr:hierarchicalSubject`.
const HIERARCHY_SEPARATOR: char = '|';

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmpKeywords {
    /// One entry per keyword, ordered root → leaf. Depth 1 = a flat keyword.
    pub paths: Vec<Vec<String>>,
}

impl XmpKeywords {
    /// Trim segments, split hierarchy separators, deduplicate paths and drop
    /// rootless leaves already represented by a hierarchy. Case is preserved.
    pub fn normalized(&self) -> Self {
        let mut paths: Vec<_> = self
            .paths
            .iter()
            .map(|path| {
                path.iter()
                    .flat_map(|segment| split_hierarchy(segment))
                    .collect::<Vec<_>>()
            })
            .filter(|path| !path.is_empty())
            .collect();
        paths.sort();
        paths.dedup();
        let nested_leaves: HashSet<_> = paths
            .iter()
            .filter(|path| path.len() > 1)
            .filter_map(|path| path.last().cloned())
            .collect();
        paths.retain(|path| path.len() > 1 || !nested_leaves.contains(&path[0]));
        Self { paths }
    }
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The leaf of each path — what `dc:subject` would show on its own.
    pub fn leaves(&self) -> impl Iterator<Item = &str> {
        self.paths
            .iter()
            .filter_map(|path| path.last().map(String::as_str))
    }
}

pub fn parse_xmp_keywords(path: &Path) -> redlnx_common::Result<XmpKeywords> {
    let content = std::fs::read_to_string(path).map_err(redlnx_common::PhotoStyleError::Io)?;
    Ok(parse_xmp_keywords_content(&content))
}

pub fn parse_xmp_keywords_content_checked(content: &str) -> Result<XmpKeywords, String> {
    crate::xmp_writer::keywords::scan(content).map(|packet| packet.keywords)
}

/// The union of both containers: every hierarchical path, plus every flat
/// keyword whose leaf no hierarchical path already carries.
///
/// The same keyword is often written in both places (`dc:subject` = leaves,
/// `lr:hierarchicalSubject` = full paths): a blind union would create a
/// rootless duplicate of every nested keyword.
pub fn parse_xmp_keywords_content(content: &str) -> XmpKeywords {
    if let Ok(keywords) = parse_xmp_keywords_content_checked(content) {
        return keywords;
    }
    let mut paths: Vec<Vec<String>> = Vec::new();
    let mut seen: HashSet<Vec<String>> = HashSet::new();
    for value in extract_xml_container_values(content, "lr:hierarchicalSubject") {
        let path = split_hierarchy(&value);
        if !path.is_empty() && seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    let nested_leaves: HashSet<String> = paths
        .iter()
        .filter_map(|path| path.last().cloned())
        .collect();
    for value in extract_xml_container_values(content, "dc:subject") {
        let name = value.trim();
        if name.is_empty() || nested_leaves.contains(name) {
            continue;
        }
        let path = vec![name.to_string()];
        if seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    XmpKeywords { paths }
}

pub(crate) fn split_hierarchy(value: &str) -> Vec<String> {
    value
        .split(HIERARCHY_SEPARATOR)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .map(str::to_string)
        .collect()
}
