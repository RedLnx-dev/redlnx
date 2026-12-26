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

// Shared crop-mode flag. The Geometry panel's "Enter Crop" toggle flips
// `.active` (an explicit tool, not implied by the open section); CropOverlay,
// mounted elsewhere in the tree over the preview, reads it.
import { manualEdit } from './store-bridge.js';
import { setGeometryMode } from './geometry-ui-state.svelte.js';

const STORAGE_KEY = 'redlnx.manualEdit.geometry.cropTool';

function storedActive() {
  try {
    return localStorage.getItem(STORAGE_KEY) === '1';
  } catch (_) {
    return false;
  }
}

// `rect` is the crop the open tool shows, fitted inside the photo: the stored one
// can ask for more. Null with the tool closed.
export const cropMode = $state({ active: storedActive(), rect: null });

export function setCropMode(active) {
  cropMode.active = !!active;
  try {
    localStorage.setItem(STORAGE_KEY, cropMode.active ? '1' : '0');
  } catch (_) {
    return;
  }
}

export function toggleCropTool() {
  const active = !cropMode.active;
  setCropMode(active);
  if (active) setGeometryMode(null);
}

let lastAspectRatio = null;

export function toggleAspectLock() {
  const crop = manualEdit.getState().adjustments?.transform?.crop;
  if (!crop) return;
  const current = crop.aspect_ratio ?? 'Original';
  if (current === 'Freeform') {
    manualEdit.setAdjustmentsPath('transform.crop.aspect_ratio', lastAspectRatio ?? 'Original');
    return;
  }
  lastAspectRatio = current;
  manualEdit.setAdjustmentsPath('transform.crop.aspect_ratio', 'Freeform');
}
