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

//! Translates a `LrcatMetadataFilter` (rating / colour label / pick state)
//! into the SQL join, `WHERE` fragment and bound parameters used by the
//! develop-record and summary queries.

use rusqlite::types::Value;

use crate::lrcat::catalog::{pick_column, quote_ident};
use crate::lrcat::types::LrcatMetadataFilter;

pub(crate) fn metadata_filter_sql(
    filter: Option<&LrcatMetadataFilter>,
    image_columns: &[String],
    image_alias: &str,
    image_id_expr: &str,
) -> (String, String, Vec<Value>) {
    let Some(filter) = filter.filter(|filter| filter.has_filters()) else {
        return (String::new(), String::new(), Vec::new());
    };

    let join =
        format!("JOIN Adobe_images {image_alias} ON {image_alias}.id_local = {image_id_expr}");
    let rating_col = pick_column(image_columns, &["rating"]);
    let color_col = pick_column(image_columns, &["colorLabels", "colorLabel", "label"]);
    let pick_col = pick_column(image_columns, &["pick", "pickStatus", "flag", "flagged"]);
    let mut clauses = Vec::new();
    let mut params = Vec::new();

    if !filter.rating_values.is_empty() {
        if let Some(column) = rating_col.as_deref() {
            let placeholders = placeholders(filter.rating_values.len());
            clauses.push(format!(
                "CAST(ROUND({image_alias}.{}) AS INTEGER) IN ({placeholders})",
                quote_ident(column)
            ));
            params.extend(
                filter
                    .rating_values
                    .iter()
                    .map(|rating| Value::Integer(i64::from(*rating))),
            );
        } else {
            clauses.push("0 = 1".to_string());
        }
    }

    if !filter.color_labels.is_empty() {
        if let Some(column) = color_col.as_deref() {
            let labels: Vec<String> = filter
                .color_labels
                .iter()
                .map(|label| label.trim().to_lowercase())
                .filter(|label| !label.is_empty())
                .collect();
            if labels.is_empty() {
                clauses.push("0 = 1".to_string());
            } else {
                let placeholders = placeholders(labels.len());
                clauses.push(format!(
                    "LOWER(TRIM({image_alias}.{})) IN ({placeholders})",
                    quote_ident(column)
                ));
                params.extend(labels.into_iter().map(Value::Text));
            }
        } else {
            clauses.push("0 = 1".to_string());
        }
    }

    if !filter.pick_states.is_empty() {
        let mut state_clauses = Vec::new();
        for state in &filter.pick_states {
            match state.trim().to_lowercase().as_str() {
                "picked" | "pick" | "flagged" | "flag" => {
                    if let Some(column) = pick_col.as_deref() {
                        state_clauses.push(format!(
                            "CAST(ROUND({image_alias}.{}) AS INTEGER) > 0",
                            quote_ident(column)
                        ));
                    }
                }
                "rejected" | "reject" => {
                    let mut rejected = Vec::new();
                    if let Some(column) = pick_col.as_deref() {
                        rejected.push(format!(
                            "CAST(ROUND({image_alias}.{}) AS INTEGER) < 0",
                            quote_ident(column)
                        ));
                    }
                    if let Some(column) = rating_col.as_deref() {
                        rejected.push(format!(
                            "CAST(ROUND({image_alias}.{}) AS INTEGER) = -1",
                            quote_ident(column)
                        ));
                    }
                    if !rejected.is_empty() {
                        state_clauses.push(format!("({})", rejected.join(" OR ")));
                    }
                }
                "unflagged" | "none" | "unset" => {
                    if let Some(column) = pick_col.as_deref() {
                        state_clauses.push(format!(
                            "CAST(ROUND({image_alias}.{}) AS INTEGER) = 0",
                            quote_ident(column)
                        ));
                    }
                }
                _ => {}
            }
        }

        if state_clauses.is_empty() {
            clauses.push("0 = 1".to_string());
        } else {
            clauses.push(format!("({})", state_clauses.join(" OR ")));
        }
    }

    if clauses.is_empty() {
        (String::new(), String::new(), Vec::new())
    } else {
        (join, format!("AND {}", clauses.join(" AND ")), params)
    }
}

fn placeholders(count: usize) -> String {
    std::iter::repeat_n("?", count)
        .collect::<Vec<_>>()
        .join(", ")
}
