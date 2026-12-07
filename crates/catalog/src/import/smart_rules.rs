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

//! lrcat smart-collection rules as RedLnx query facets. Only a criterion
//! the IR can state translates; a rule set holding any other stays
//! untranslated and is counted, so a smart collection never arrives matching
//! different photos than it does in the source catalog.

use redlnx_interop::lrcat::{LrcatSmartCollection, LrcatSmartRule};

use crate::query::QueryIr;
use crate::store::{FacetFilter, RelativeSpan, SpanUnit};

pub(crate) fn smart_collection_ir(smart: &LrcatSmartCollection) -> Option<serde_json::Value> {
    let rules = smart.rules.as_ref()?;
    if rules.is_empty() {
        return None;
    }
    let mut ir = QueryIr::default();
    if rules.len() == 1 || smart.combine == "intersect" {
        for rule in rules {
            apply_rule(&mut ir.facets, rule)?;
        }
    } else if smart.combine == "union" {
        // "Match any": each rule is one entry of the any-group.
        for rule in rules {
            let mut entry = FacetFilter::default();
            apply_rule(&mut entry, rule)?;
            ir.facets.any.push(entry);
        }
    } else {
        return None;
    }
    serde_json::to_value(ir).ok()
}

fn apply_rule(facets: &mut FacetFilter, rule: &LrcatSmartRule) -> Option<()> {
    let value = rule.value.as_deref()?.trim().trim_matches('"');
    if (rule.criteria.as_str(), rule.operation.as_str()) == ("captureTime", "inLast") {
        let unit = match rule.value_units.as_deref()?.trim_matches('"') {
            "days" => SpanUnit::Days,
            "weeks" => SpanUnit::Weeks,
            "months" => SpanUnit::Months,
            "years" => SpanUnit::Years,
            _ => return None,
        };
        let amount = value.parse::<i32>().ok().filter(|amount| *amount > 0)?;
        return set(&mut facets.captured_within, RelativeSpan { amount, unit });
    }
    let value = value.parse::<i32>().ok()?;
    match (rule.criteria.as_str(), rule.operation.as_str()) {
        ("rating", ">=") => set(&mut facets.rating_min, value)?,
        ("rating", ">") => set(&mut facets.rating_min, value + 1)?,
        // An upper bound is "none of: rating at least bound + 1".
        ("rating", "==") if (0..=5).contains(&value) => {
            if value > 0 {
                set(&mut facets.rating_min, value)?;
            }
            if value < 5 {
                rating_below(facets, value + 1);
            }
        }
        ("rating", "<=") if (0..5).contains(&value) => rating_below(facets, value + 1),
        ("rating", "<") if (1..=5).contains(&value) => rating_below(facets, value),
        ("pick", "==") if value == 1 => set(&mut facets.pick, true)?,
        ("pick", "==") if value == -1 => set(&mut facets.reject, true)?,
        // The lrcat format numbers the label slots red..purple as 1..5, the same
        // codes the flags column stores.
        ("labelColor", "==") if (1..=5).contains(&value) => set(&mut facets.color_label, value)?,
        _ => return None,
    }
    Some(())
}

fn rating_below(facets: &mut FacetFilter, excluded_min: i32) {
    facets.none.push(FacetFilter {
        rating_min: Some(excluded_min),
        ..FacetFilter::default()
    });
}

fn set<T: PartialEq>(slot: &mut Option<T>, value: T) -> Option<()> {
    if slot.as_ref().is_some_and(|current| *current != value) {
        return None;
    }
    *slot = Some(value);
    Some(())
}
