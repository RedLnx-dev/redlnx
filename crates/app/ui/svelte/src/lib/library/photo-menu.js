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

// The catalog files PNG/TIFF/PSD as `other`; only the first two decode in Develop.
const DEVELOPABLE_OTHER = new Set(['png', 'tif', 'tiff']);

export function isEditablePhoto(asset) {
  if (['raw', 'dng', 'jpeg'].includes(asset?.kind)) return true;
  const extension = String(asset?.path ?? '').split('.').pop().toLowerCase();
  return asset?.kind === 'other' && DEVELOPABLE_OTHER.has(extension);
}

// The menu acts on the selection only when the clicked row belongs to it; any
// other row is acted on alone, so a hidden selection is never the target.
export function photoMenuTargets(asset, selection) {
  const rowKey = (row) => String(row?.variant_id ?? row?.asset_id ?? '');
  const selected = (selection || []).filter(isEditablePhoto);
  if (selected.some((row) => rowKey(row) === rowKey(asset))) return selected;
  return isEditablePhoto(asset) ? [asset] : [];
}
