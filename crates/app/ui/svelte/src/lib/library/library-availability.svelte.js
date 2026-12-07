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

// Per-asset reachability only. Volume state is shown where it can be acted
// on: the sidebar dims the volume, the grid marks the asset missing, the dock
// offers relocate.
export const libraryAvailability = $state({
  assets: {},
});

export function setAssetAvailability(rows) {
  const assets = { ...libraryAvailability.assets };
  for (const row of rows || []) assets[row.asset_id] = row;
  libraryAvailability.assets = assets;
}

export function assetAvailability(asset) {
  return libraryAvailability.assets[asset?.asset_id] || null;
}

export function isUnavailable(asset) {
  const state = assetAvailability(asset)?.state;
  return state === 'missing' || state === 'offline';
}

export function forgetAssetAvailability(assetIds) {
  const assets = { ...libraryAvailability.assets };
  for (const assetId of assetIds) delete assets[assetId];
  libraryAvailability.assets = assets;
}
