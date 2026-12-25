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

// The open photo's master develop and its variants, shared by the filmstrip
// cell and the photo chrome selector. Open photo only: the variant commands
// read it from the develop session. Pending edits flush before a switch.

import {
  activatePhotoVariant,
  createPhotoVariant,
  deletePhotoVariant,
  duplicatePhotoVariant,
  listPhotoVariants,
  renamePhotoVariant,
} from '../../features/manual-edit/api.js';
import { flushDevelopAutosave, saveDevelopNow } from '../../features/manual-edit/autosave.js';
import { showToast } from '../../shared/toast.js';
import { t } from './i18n.js';
import { manualEdit } from './store-bridge.js';

// `mode` drives the small panel in the chrome: a name field for create,
// duplicate and rename, a confirmation for delete, nothing when null.
export const variantState = $state({
  available: false,
  busy: false,
  // The open photo's variants are being listed: a copy picked meanwhile waits.
  loading: false,
  mode: null,
  name: '',
  target: null,
});

function subject(state = manualEdit.getState()) {
  const target = variantState.target;
  if (!target) return activeVariant(state);
  return variantRows(state).find((row) => row.variantId === target.variantId) || target;
}

let loadedPath = null;
let requestedVariantId = null;
let switchRequest = 0;
let refreshCall = 0;

export function requestVariant(variantId) {
  requestedVariantId = variantId || null;
}

export function variantRows(state = manualEdit.getState()) {
  return state.photoVariants || [];
}

export function activeVariant(state = manualEdit.getState()) {
  return variantRows(state).find((row) => row.variantId === state.activeVariantId) || null;
}

export function hasUnsavedAdjustments(state = manualEdit.getState()) {
  try {
    return JSON.stringify(state.adjustments) !== JSON.stringify(state.baselineAdjustments);
  } catch {
    return true;
  }
}

function hide(error = null) {
  variantState.available = false;
  // A failed refresh must not turn an active copy into a master autosave.
  if (!error && typeof manualEdit.setPhotoVariants === 'function') manualEdit.setPhotoVariants([]);
  if (error) showToast(String(error), 'error');
}

export async function refreshVariants(preferred = null) {
  const call = ++refreshCall;
  variantState.loading = true;
  let path = null;
  try {
    path = manualEdit.getState().photoPath;
    if (!path) {
      hide();
      return;
    }
    const rows = await listPhotoVariants();
    if (manualEdit.getState().photoPath !== path) return;
    // Only a listed variant can be activated: a row id the photo does not list
    // opens the photo as it is instead of failing the open.
    const listed = (id) => id && rows.some((row) => row.variantId === id);
    const wanted = [preferred, requestedVariantId].find(listed) || null;
    requestedVariantId = null;
    const previousActive = manualEdit.getState().activeVariantId;
    const adopt = !previousActive || Boolean(wanted && wanted !== previousActive);
    const selectedId = wanted || previousActive || rows[0]?.variantId;
    if (adopt && selectedId) {
      const activated = await activatePhotoVariant(selectedId, path, manualEdit.variantHistoryAdjustments(selectedId));
      if (manualEdit.getState().photoPath !== path) return;
      const selected = rows.find((row) => row.variantId === selectedId);
      if (selected) selected.adjustments = activated.adjustments;
      manualEdit.setLensProfileName(activated.lensProfileName, activated.lensProfileSource);
    }
    manualEdit.setPhotoVariants(rows, selectedId, adopt);
    variantState.available = true;
  } catch (error) {
    if (!path || manualEdit.getState?.().photoPath === path) hide(error);
  } finally {
    if (call === refreshCall) variantState.loading = false;
  }
}

/// Adopt `path` as the photo whose variants are listed. Returns true when it
/// actually changed, so the caller can reset whatever it shows.
export function adoptVariantPhoto(path) {
  if (path === loadedPath) return false;
  loadedPath = path;
  switchRequest += 1;
  variantState.mode = null;
  variantState.available = false;
  return true;
}

export async function chooseVariant(variantId) {
  if (variantState.busy) return false;
  const request = ++switchRequest;
  const state = manualEdit.getState();
  if (!variantId || variantId === state.activeVariantId) return false;
  if (state.saveState !== 'saved') {
    try {
      await flushDevelopAutosave();
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
      return false;
    }
  }
  if (request !== switchRequest || manualEdit.getState().photoPath !== state.photoPath) return false;
  const current = manualEdit.getState();
  const variant = variantRows(current).find((row) => row.variantId === variantId);
  if (!variant) return false;
  variantState.busy = true;
  try {
    const activated = await activatePhotoVariant(variant.variantId, state.photoPath, manualEdit.variantHistoryAdjustments(variant.variantId));
    if (request !== switchRequest || manualEdit.getState().photoPath !== state.photoPath) return false;
    manualEdit.setLensProfileName(activated.lensProfileName, activated.lensProfileSource);
    manualEdit.setPhotoVariants(current.photoVariants.map((row) =>
      row.variantId === variant.variantId ? { ...row, adjustments: activated.adjustments } : row),
    variant.variantId, true);
    return true;
  } catch (error) {
    showToast(String(error), 'error');
    return false;
  } finally {
    variantState.busy = false;
  }
}

export function openVariantPrompt(mode, target = null) {
  if (mode === 'duplicate' && hasUnsavedAdjustments()) {
    showToast(t('manualEdit.variants.saveBeforeSwitch'), 'warning');
    return;
  }
  variantState.target = target;
  const on = subject();
  variantState.mode = mode;
  variantState.name =
    mode === 'rename'
      ? on?.label || ''
      : mode === 'duplicate'
        ? `${on?.label || t('manualEdit.variants.master')} ${t('manualEdit.variants.copySuffix')}`
        : '';
}

export function closeVariantPrompt() {
  variantState.mode = null;
  variantState.target = null;
}

// A new copy left unnamed takes the default name; a rename needs a name.
export function variantPromptLabel() {
  const typed = variantState.name.trim();
  if (typed || variantState.mode === 'rename') return typed;
  return t('manualEdit.variants.defaultName');
}

export async function commitVariantPrompt() {
  const mode = variantState.mode;
  const label = variantPromptLabel();
  const state = manualEdit.getState();
  const active = subject(state);
  if (!label || !state.adjustments || variantState.busy) return;
  variantState.busy = true;
  try {
    await flushDevelopAutosave();
    if (manualEdit.getState().photoPath !== state.photoPath || manualEdit.getState().activeVariantId !== state.activeVariantId) return;
    let record;
    // A photo without copies has no master record yet, so duplicating its
    // master is creating the first copy from it.
    const firstCopy = mode === 'duplicate' && (!active || active.kind === 'master') &&
      !variantRows().some((row) => row.variantId === active?.variantId);
    if (mode === 'create' || firstCopy) record = await createPhotoVariant(label, manualEdit.getState().adjustments);
    else if (mode === 'duplicate') {
      record = await duplicatePhotoVariant(active.variantId, label);
    } else record = await renamePhotoVariant(active.variantId, label);
    if (manualEdit.getState().photoPath !== state.photoPath) return;
    await refreshVariants(record.variantId);
    variantState.mode = null;
    variantState.target = null;
  } catch (error) {
    showToast(String(error), 'error');
  } finally {
    variantState.busy = false;
  }
}

/// A copy of the photo as it stands, named `label`, without the name prompt.
export async function createCopy(label) {
  const { photoPath } = manualEdit.getState();
  if (!label || variantState.busy) return false;
  variantState.busy = true;
  try {
    await flushDevelopAutosave();
    const { photoPath: current, adjustments } = manualEdit.getState();
    if (current !== photoPath || !adjustments) return false;
    const record = await createPhotoVariant(label, adjustments);
    if (manualEdit.getState().photoPath === photoPath) await refreshVariants(record.variantId);
    return true;
  } catch (error) {
    showToast(String(error), 'error');
    return false;
  } finally {
    variantState.busy = false;
  }
}

export async function saveActiveVariant() {
  const state = manualEdit.getState();
  const active = activeVariant(state);
  if (!active || !state.adjustments) return;
  variantState.busy = true;
  try {
    await saveDevelopNow();
    showToast(t('manualEdit.variants.saved'), 'success');
  } catch (error) {
    showToast(String(error), 'error', { persistent: true });
  } finally {
    variantState.busy = false;
  }
}

export function askDeleteVariant(target = null) {
  variantState.target = target;
  const active = subject();
  if (!active || active.kind === 'master') return;
  variantState.mode = 'delete';
}

export async function deleteActiveVariant() {
  const active = subject();
  const path = manualEdit.getState().photoPath;
  if (!active || active.kind === 'master' || variantState.busy) return;
  variantState.busy = true;
  try {
    await flushDevelopAutosave();
    const state = manualEdit.getState();
    if (state.photoPath !== path) return;
    const remaining = variantRows(state).filter((row) => row.variantId !== active.variantId);
    const nextVariantId =
      state.activeVariantId === active.variantId ? remaining[0]?.variantId : state.activeVariantId;
    await deletePhotoVariant(active.variantId);
    if (manualEdit.getState().photoPath !== path) return;
    variantState.target = null;
    await refreshVariants(nextVariantId);
    variantState.mode = null;
  } catch (error) {
    showToast(String(error), 'error');
  } finally {
    variantState.busy = false;
  }
}
