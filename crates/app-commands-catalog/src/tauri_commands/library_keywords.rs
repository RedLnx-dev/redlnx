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

use redlnx_app::keyword_authoring::{KeywordRequest, KeywordSnapshot, KeywordUpdate};

#[tauri::command]
pub async fn library_keywords(asset_id: String) -> Result<KeywordSnapshot, String> {
    redlnx_app::keyword_authoring::load_keywords(
        super::library::library_pool().await?,
        asset_id.parse().map_err(|e| format!("bad asset id: {e}"))?,
    )
    .await
}

#[tauri::command]
pub async fn library_keywords_update(
    app: tauri::AppHandle,
    request: KeywordRequest,
) -> Result<KeywordUpdate, String> {
    let asset_id = request.asset_id.clone();
    let result = redlnx_app::keyword_authoring::update_keywords(
        super::library::library_pool().await?,
        request,
    )
    .await?;
    if result.status != "stale" {
        super::library::invalidate_facet_vocab();
        let mut mutation = super::library_mutations::LibraryMutationPayload::new("keywords");
        mutation.asset_ids = vec![asset_id];
        mutation.browse = true;
        super::library_mutations::emit_library_mutation(&app, mutation);
    }
    Ok(result)
}
