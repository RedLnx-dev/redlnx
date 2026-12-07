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

import { spray } from './library-selection.svelte.js';
import { applyGrading, gradingChange } from './library-grading.js';

export const sprayStroke = $state({ preview: {}, change: null });

let strokeAssets = null;
let strokeCommit = null;

const endStroke = () => void finishSprayStroke();

export function sprayPreviewOf(key) {
  return sprayStroke.preview[String(key)] ?? null;
}

// The row, not the photo: spraying one copy must not paint its siblings.
export function sprayKeyOf(asset) {
  return String(asset?.variant_id || asset?.asset_id || '');
}

export function extendSprayStroke(asset) {
  if (!strokeAssets || !asset?.asset_id) return;
  const key = sprayKeyOf(asset);
  strokeAssets = { ...strokeAssets, [key]: asset };
  sprayStroke.preview = {
    ...sprayStroke.preview,
    [key]: applyGrading(asset, sprayStroke.change),
  };
}

export function beginSprayStroke(asset, commit) {
  if (strokeAssets) return;
  strokeAssets = {};
  strokeCommit = commit;
  sprayStroke.change = gradingChange(spray.ink.kind, spray.ink.value);
  sprayStroke.preview = {};
  window.addEventListener('pointerup', endStroke);
  window.addEventListener('pointercancel', endStroke);
  extendSprayStroke(asset);
}

export async function finishSprayStroke() {
  const assets = strokeAssets;
  const commit = strokeCommit;
  strokeAssets = null;
  strokeCommit = null;
  if (!assets) return;
  window.removeEventListener('pointerup', endStroke);
  window.removeEventListener('pointercancel', endStroke);
  try {
    await commit?.(sprayStroke.change, Object.values(assets));
  } finally {
    sprayStroke.preview = {};
    sprayStroke.change = null;
  }
}
