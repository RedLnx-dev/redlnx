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

//! Catalog census of the denoise-plane collaterals a render just wrote.
//!
//! Bookkeeping only, and deliberately weak: the plane on disk carries its own
//! identity and the render matches on that, so a library that is closed — or a
//! photo that is not in it — costs the catalog a row and the photographer
//! nothing. It never opens the store, because opening it migrates it.

use redlnx_render::denoise_plane::DenoisePlaneOutcome;

pub(crate) async fn record(planes: Vec<(String, DenoisePlaneOutcome)>) {
    let fresh: Vec<_> = planes
        .into_iter()
        .filter(|(_, outcome)| !outcome.reused)
        .collect();
    if fresh.is_empty() {
        return;
    }
    let Some(pool) = super::library::library_pool_if_open() else {
        return;
    };
    let store = redlnx_catalog::store::Store::new(pool);
    for (photo_path, outcome) in fresh {
        let row = redlnx_catalog::denoise_plane::DenoisePlaneRow {
            plane_key: outcome.key,
            path: photo_path.clone(),
            width: outcome.width as i32,
            height: outcome.height as i32,
            bytes: outcome.bytes as i64,
        };
        if let Err(error) = store.upsert_denoise_plane_by_path(&photo_path, &row).await {
            tracing::warn!(
                target: "redlnx_app::denoise_census",
                %photo_path,
                %error,
                "could not census the denoise plane collateral"
            );
        }
    }
}
