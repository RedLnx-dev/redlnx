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

import { t } from '../../i18n/index.js';
import { showToast } from '../../shared/toast.js';
import { createDevelopAutosaveController } from './autosave-controller.js';
import { installDevelopCloseGuard } from './close-guard.js';
import { currentDevelopSnapshot, persistDevelopSnapshot } from './save.js';
import { getState, subscribe } from './state.js';

const controller = createDevelopAutosaveController({
  getSnapshot: currentDevelopSnapshot,
  persist: persistDevelopSnapshot,
  onError: reportSaveError,
});

let installed = false;
let lastAdjustments = null;

function reportSaveError(error) {
  const message = String(error?.message ?? error);
  const state = getState();
  // A failed save of the photo on screen is already in the status footer.
  if (state.saveState === 'error' && state.saveError === message) return;
  showToast(t('manualEdit.autosave.failed', { error: message }), 'error', { persistent: true });
}

function pointerKey(event) {
  return event.pointerId ?? 'pointer';
}

function onPointerDown(event) {
  const root = document.getElementById('manual-edit-svelte-root');
  if (root?.contains(event.target)) controller.beginGesture(pointerKey(event));
}

function onPointerEnd(event) {
  controller.endGesture(pointerKey(event));
}

export function setupDevelopAutosave() {
  if (installed) return;
  installed = true;
  lastAdjustments = getState().adjustments;
  subscribe((state) => {
    if (state.saveState === 'saved') controller.markClean();
    if (state.adjustments === lastAdjustments) return;
    lastAdjustments = state.adjustments;
    if (state.saveState === 'dirty') controller.noteEdit();
  });
  document.addEventListener('pointerdown', onPointerDown, true);
  document.addEventListener('pointerup', onPointerEnd, true);
  document.addEventListener('pointercancel', onPointerEnd, true);
  document.addEventListener('lostpointercapture', onPointerEnd, true);
  window.addEventListener('blur', () => controller.releaseGestures());
  window.addEventListener('redlnx:section-changed', (event) => {
    if (['manual-edit-svelte', 'mood'].includes(event.detail?.section)) return;
    void controller.flush().catch(reportSaveError);
  });
  void installDevelopCloseGuard({
    controller,
    onError: reportSaveError,
  }).catch(reportSaveError);
}

export async function flushDevelopAutosave() {
  controller.releaseGestures();
  const result = await controller.flush();
  if (controller.hasPending()) {
    throw new Error(t('manualEdit.autosave.finishGesture'));
  }
  return result;
}

/// Start the save of the photo being left without waiting for it. The snapshot
/// (`currentDevelopSnapshot`) is taken synchronously with its own photoPath and
/// adjustments, so the write lands on its photo whatever the store does next.
/// Awaiting it would cost every arrow press the save chain (measured
/// 437-3126 ms per photo). Window close (`onCloseRequested`) and section
/// change do wait.
export function startDevelopAutosaveFlush() {
  controller.releaseGestures();
  void controller.flush().catch(reportSaveError);
}

export function saveDevelopNow() {
  return controller.flush({ force: true });
}
