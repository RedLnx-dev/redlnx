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

//! Training setup feature: the Library plan row (no DOM, no app `state`).

// A flagged Library source, as the canonical training row. The backend already
// answered the whole plan for it — genre, shares, stable samples — so nothing
// is invented here: one plan, one set of setters, one request.
export function libraryPlanRow(source) {
  return {
    id: source.id,
    group_kind: 'library',
    source_hint: 'library',
    source_kind: source.kind,
    source_key: source.key,
    label: source.name,
    estimated_items: Number(source.estimated_items || 0),
    source_count: 1,
    suggested_genre: source.suggested_genre,
    recommended_style_name: source.recommended_style_name || source.name,
    monochrome_ratio: source.monochrome_ratio,
    mask_usage_ratio: source.mask_usage_ratio,
    sample_paths: Array.isArray(source.sample_paths) ? source.sample_paths : [],
    collection_filters: [],
    folder_filters: []
  };
}
