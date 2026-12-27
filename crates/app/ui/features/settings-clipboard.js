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

// Shared application clipboard: Rust owns immutable snapshots and durable history.
import { invoke } from '../core/tauri.js';

const GROUP_KEYS = ['negative', 'basic', 'toneCurve', 'hsl', 'colorGrading', 'detail', 'effects', 'lens', 'calibration', 'geometry', 'retouch', 'masks'];
const DEFAULT_EXCLUDED = new Set(['negative', 'geometry', 'retouch', 'masks']);
const STORAGE_GROUPS = 'redlnx.pasteSettings.groups';
const STORAGE_PRESET = 'redlnx.presetSettings.controls';
let state = { entries: [], activeId: null, controls: [], error: '', loading: false };
let requested = false;
let queue = Promise.resolve();
let pendingRequests = 0;
const listeners = new Set();
const historyListeners = new Set();

function notify() {
  for (const run of listeners) { try { run(getClipboard(), state.loading); } catch (error) { console.error(error); } }
  for (const run of historyListeners) { try { run(state); } catch (error) { console.error(error); } }
}

function absorb(response) {
  state = { ...response.history, controls: response.controls, error: '', loading: pendingRequests > 0 };
  notify();
  return state;
}

function request(action = null) {
  pendingRequests += 1;
  state = { ...state, loading: true };
  notify();
  const work = queue.then(async () => {
    try { return absorb(await invoke('settings_clipboard', { action })); }
    catch (error) { state = { ...state, error: String(error) }; throw error; }
    finally { pendingRequests -= 1; state = { ...state, loading: pendingRequests > 0 }; notify(); }
  });
  queue = work.catch(() => {});
  return work;
}

export function loadClipboardHistory() {
  requested = true;
  return request();
}

export function subscribeClipboard(run) {
  listeners.add(run);
  run(getClipboard(), state.loading);
  if (!requested) void loadClipboardHistory().catch(() => {});
  return () => listeners.delete(run);
}

export function subscribeClipboardHistory(run) {
  historyListeners.add(run);
  run(state);
  if (!requested) void loadClipboardHistory().catch(() => {});
  return () => historyListeners.delete(run);
}

export function getClipboard() {
  return state.entries.find((entry) => entry.id === state.activeId) || null;
}

export function copySettings(adjustments, sourcePath) {
  if (!adjustments) return Promise.resolve(null);
  // The inversion follows the copied photo, not the last answer: a roll takes
  // it from an inverted frame, any other copy leaves it out.
  let selection = loadPasteGroups().filter((key) => key.split('/')[0] !== 'negative');
  if (adjustments.film_negative?.enabled) selection.push('negative');
  if (!selection.length) selection = defaultPasteGroups();
  return request({ kind: 'copy', adjustments: JSON.parse(JSON.stringify(adjustments)), sourcePath: sourcePath || '', selection });
}

export const selectClipboard = (id) => request({ kind: 'select', id });
export const cycleClipboard = (direction) => request({ kind: 'cycle', direction });
export const updateClipboard = (id, change) => request({ kind: 'update', id, ...change });
export const deleteClipboard = (id) => request({ kind: 'delete', id });
export const pasteGroupKeys = () => [...GROUP_KEYS];
export const defaultPasteGroups = () => GROUP_KEYS.filter((key) => !DEFAULT_EXCLUDED.has(key));

/// The key of a paste control the copied `adjustments` have something for: only
/// an inverted frame gives its inversion, any other copy leaves it alone.
export const pastes = (key, adjustments) =>
  key.split('/')[0] !== 'negative' || Boolean(adjustments?.film_negative?.enabled);

export function loadPasteGroups() {
  const entry = getClipboard();
  if (entry) return entry.selection.filter((key) => pastes(key, entry.adjustments));
  try {
    const stored = JSON.parse(localStorage.getItem(STORAGE_GROUPS));
    if (Array.isArray(stored)) return stored.filter((key) => GROUP_KEYS.includes(key));
  } catch (_) { /* Fresh profile uses the existing paste defaults. */ }
  return defaultPasteGroups();
}

export async function savePasteGroups(groups, id = getClipboard()?.id) {
  if (id) return updateClipboard(id, { selection: [...groups] });
  localStorage.setItem(STORAGE_GROUPS, JSON.stringify(groups));
}

/// The controls the last saved preset carried; all of them before the first.
export function loadPresetControls(controls) {
  try {
    const stored = JSON.parse(localStorage.getItem(STORAGE_PRESET));
    if (Array.isArray(stored)) return expandPasteSelection(stored, controls);
  } catch (_) { /* Unreadable: start from the whole look. */ }
  return controls.map((control) => control.key);
}

export const savePresetControls = (keys) => localStorage.setItem(STORAGE_PRESET, JSON.stringify(keys));

/// The groups a selection touches, in catalogue order: a group key selects it
/// whole, a control key selects it in part.
export function pasteSelectionGroups(keys, controls = state.controls) {
  const selected = new Set(keys || []);
  const partial = new Set(
    controls.filter((control) => selected.has(control.key)).map((control) => control.group),
  );
  return GROUP_KEYS.filter((key) => selected.has(key) || partial.has(key));
}

export function expandPasteSelection(keys, controls) {
  const selected = new Set(keys);
  return controls.filter((control) => selected.has(control.key) || selected.has(control.group)).map((control) => control.key);
}
