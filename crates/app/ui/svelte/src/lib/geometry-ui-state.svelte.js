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

import { manualEdit } from './store-bridge.js';
import { levelTransform } from './crop-apply.js';
import { showToast } from '../../shared/toast.js';

const MODES = new Set(['Auto', 'Level', 'Vertical', 'Full', 'Guided']);

export const geometryUiState = $state({
  mode: null,
  guidedLines: [],
  guidedDraft: null,
  fitting: false,
  leveling: false,
});

export async function autoStraighten() {
  const transform = manualEdit.getState().adjustments?.transform;
  if (!transform || geometryUiState.leveling) return;
  geometryUiState.leveling = true;
  try {
    manualEdit.setAdjustmentsPath('transform', await levelTransform(transform), { glide: true });
  } catch (error) {
    showToast(String(error), 'error');
  } finally {
    geometryUiState.leveling = false;
  }
}

export function setGeometryMode(mode) {
  if (mode !== null && !MODES.has(mode)) return;
  geometryUiState.mode = mode;
}

export function addGuidedLine(line) {
  geometryUiState.guidedLines = [...geometryUiState.guidedLines, line];
}

export function setGuidedDraft(line) {
  geometryUiState.guidedDraft = line;
}

export function clearGuidedLines() {
  geometryUiState.guidedLines = [];
  geometryUiState.guidedDraft = null;
}
