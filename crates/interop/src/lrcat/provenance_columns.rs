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

//! Edit-provenance columns piggy-backed onto the develop-records query.
//!
//! Field semantics, verified on a v13 catalog (288k images):
//!
//! - `Adobe_imageDevelopSettings.hasDevelopAdjustmentsEx` ∈ {-1, 0, 1}: 1 means
//!   the photo was worked on in Develop; -1/0 mean default settings (99.997%
//!   of those rows carry a default exposure). `hasDevelopAdjustments` is NULL
//!   on v13 catalogs, a fallback for older schemas only.
//! - `Adobe_images.touchTime`: Cocoa-epoch edit timestamp; 0/NULL when the
//!   image was never touched. Updated by metadata touches too, so it is a
//!   last-edited proxy, not strictly develop time.
//! - `Adobe_images.masterImage`: non-NULL exactly for virtual copies, points
//!   at the master image row. `copyName` is the user-visible copy label.

use crate::lrcat::catalog::{
    lrcat_numeric_to_unix_seconds, normalize_optional_text, pick_column, quote_ident,
    value_ref_to_f32, value_ref_to_i64, value_ref_to_string,
};

/// SELECT expressions for the four provenance columns, in the fixed order
/// flag / touchTime / masterImage / copyName. Columns missing from the
/// schema degrade to `NULL`, mirroring the rating/pick selects.
pub(crate) fn provenance_select_exprs(
    settings_columns: &[String],
    image_columns: &[String],
    has_image_join: bool,
) -> [String; 4] {
    let flag = pick_column(
        settings_columns,
        &["hasDevelopAdjustmentsEx", "hasDevelopAdjustments"],
    )
    .map(|column| format!("ds.{}", quote_ident(&column)))
    .unwrap_or_else(|| "NULL".to_string());

    let image_expr = |candidates: &[&str]| -> String {
        if has_image_join {
            pick_column(image_columns, candidates)
                .map(|column| format!("img.{}", quote_ident(&column)))
                .unwrap_or_else(|| "NULL".to_string())
        } else {
            "NULL".to_string()
        }
    };

    [
        flag,
        image_expr(&["touchTime"]),
        image_expr(&["masterImage"]),
        image_expr(&["copyName"]),
    ]
}

/// Provenance values read back from one develop-records row.
#[derive(Debug, Clone, Default)]
pub(crate) struct ProvenanceValues {
    pub(crate) has_develop_adjustments: Option<bool>,
    pub(crate) touch_time_unix_seconds: Option<i64>,
    pub(crate) master_image: Option<i64>,
    pub(crate) copy_name: Option<String>,
}

/// Read the four provenance columns starting at `base_index` (the order set
/// by [`provenance_select_exprs`]).
pub(crate) fn read_provenance_values(
    row: &rusqlite::Row<'_>,
    base_index: usize,
) -> ProvenanceValues {
    let has_develop_adjustments = row
        .get_ref(base_index)
        .ok()
        .and_then(value_ref_to_f32)
        .map(|value| value > 0.5);
    // i64 read keeps full second precision (f32 would wobble ±30s at
    // Cocoa-epoch magnitudes); the shared converter handles the epoch shift.
    let touch_time_unix_seconds = row
        .get_ref(base_index + 1)
        .ok()
        .and_then(value_ref_to_i64)
        .and_then(|value| lrcat_numeric_to_unix_seconds(value as f64));
    let master_image = row
        .get_ref(base_index + 2)
        .ok()
        .and_then(value_ref_to_i64)
        .filter(|id| *id != 0);
    let copy_name = row
        .get_ref(base_index + 3)
        .ok()
        .and_then(value_ref_to_string)
        .and_then(normalize_optional_text);

    ProvenanceValues {
        has_develop_adjustments,
        touch_time_unix_seconds,
        master_image,
        copy_name,
    }
}
