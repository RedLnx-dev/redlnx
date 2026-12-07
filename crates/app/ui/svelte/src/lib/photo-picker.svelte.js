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

// The right click on the photo opens the tools of what is being done there:
// while a brush paints (a mask brush, a brush joined to a mask, the retouch
// brush) its presets and levers; in Masks, what joins the open mask, or starts
// one, from the point clicked. Elsewhere the quick adjustments keep it.
import { viewerPointAt } from './viewer-pick-session.js';
import { MASK_COMBINATION_MODES } from './mask-tree.js';

const STORAGE_MODE = 'redlnx.manualEdit.masks.pickerMode';

function storedMode() {
  try {
    const mode = localStorage.getItem(STORAGE_MODE);
    return MASK_COMBINATION_MODES.includes(mode) ? mode : MASK_COMBINATION_MODES[0];
  } catch (_) {
    return MASK_COMBINATION_MODES[0];
  }
}

export const photoPicker = $state({
  // Who paints ('mask', 'retouch' or null), and whether Masks is open.
  brush: null,
  masks: false,
  // Where it opened (client pixels), the photo point there, the tab shown.
  at: null,
  point: null,
  tab: 'brush',
  // The join the mask tab arms: the last one chosen.
  mode: storedMode(),
});

// In percent: the radius of the photo's short side, the feather, the flow.
export const BRUSH_PRESETS = [
  { id: 'soft', size: 15, feather: 80, flow: 100 },
  { id: 'hardEdge', size: 6, feather: 10, flow: 100 },
  { id: 'detail', size: 2, feather: 30, flow: 100 },
  { id: 'buildUp', size: 12, feather: 90, flow: 20 },
];

/// The brush painting now takes the right click; the returned release gives it back.
export function claimBrushPicker(owner) {
  photoPicker.brush = owner;
  return () => {
    if (photoPicker.brush !== owner) return;
    photoPicker.brush = null;
    photoPicker.at = null;
  };
}

export function claimMaskPicker() {
  photoPicker.masks = true;
  return () => {
    photoPicker.masks = false;
    photoPicker.at = null;
  };
}

/// Opens at `event`'s client position when it lies on the photo; false
/// otherwise, or when nothing there takes it. A `mode` opens the mask tab
/// with that join armed.
export function openPhotoPicker(event, mode = '') {
  const tab = mode || !photoPicker.brush ? 'mask' : 'brush';
  if (tab === 'mask' ? !photoPicker.masks : !photoPicker.brush) return false;
  const image = document.getElementById('me-svelte-preview-image');
  const point = image ? viewerPointAt(event, image) : null;
  if (!point) return false;
  if (mode) setPickerMode(mode);
  photoPicker.at = { x: event.clientX, y: event.clientY };
  photoPicker.point = { x: point.x, y: point.y };
  photoPicker.tab = tab;
  return true;
}

export function setPickerMode(mode) {
  if (!MASK_COMBINATION_MODES.includes(mode)) return;
  photoPicker.mode = mode;
  try {
    localStorage.setItem(STORAGE_MODE, mode);
  } catch (_) {
    return;
  }
}

export function closePhotoPicker() {
  photoPicker.at = null;
}
