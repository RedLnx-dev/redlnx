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

import {
  libraryImportPage,
  libraryImportScan,
  libraryImportScanCancel,
  t,
} from '../library-bridge.js';
import { loadDayCandidates } from './import-day-groups.js';

const SELECTION_KEY = 'redlnx.import.selections';
const SELECTION_SLOTS = 6;
const SELECTION_MAX_PATHS = 5000;

const emptyState = () => ({
  requested: [],
  loading: false,
  loadingMore: false,
  selectingDay: false,
  error: '',
  id: '',
  sources: [],
  items: [],
  knownItems: new Map(),
  availableCount: 0,
  totalBytes: 0,
  failedCount: 0,
  // Available candidates only in the cloud: importing downloads them.
  cloudOnlyCount: 0,
  duplicateCount: 0,
  duplicatesPending: false,
  movedCount: 0,
  found: 0,
  skipped: 0,
  // The RedLnx work the scanned folders carry: { folders, collections,
  // workspaces, clashes }.
  work: null,
  selectAll: true,
  scopeFolder: '',
  exceptions: new Set(),
  rejected: new Set(),
  grading: new Map(),
});

export const importPreflight = $state(emptyState());

let epoch = 0;
let pendingCancel = null;

function selectionKey(paths) {
  return JSON.stringify([...paths].sort());
}

function readSelections() {
  try {
    const raw = JSON.parse(localStorage.getItem(SELECTION_KEY) || '[]');
    return Array.isArray(raw) ? raw : [];
  } catch {
    return [];
  }
}

function writeSelections(entries) {
  try {
    localStorage.setItem(SELECTION_KEY, JSON.stringify(entries.slice(0, SELECTION_SLOTS)));
  } catch {
    return;
  }
}

export function rememberSelection() {
  const state = importPreflight;
  if (!state.requested.length) return;
  const key = selectionKey(state.requested);
  const exceptions = [...state.exceptions];
  const rejected = [...state.rejected];
  const grading = [...state.grading];
  const others = readSelections().filter((entry) => entry.key !== key);
  const untouched = state.selectAll && !state.scopeFolder && !exceptions.length && !rejected.length && !grading.length;
  if (untouched || exceptions.length + rejected.length > SELECTION_MAX_PATHS) {
    writeSelections(others);
    return;
  }
  writeSelections([
    { key, selectAll: state.selectAll, scopeFolder: state.scopeFolder, exceptions, rejected, grading },
    ...others,
  ]);
}

export function forgetSelection() {
  if (!importPreflight.requested.length) return;
  const key = selectionKey(importPreflight.requested);
  writeSelections(readSelections().filter((entry) => entry.key !== key));
}

async function restoreSelection(paths, sort, token) {
  const key = selectionKey(paths);
  const saved = readSelections().find((entry) => entry.key === key);
  if (!saved) return;
  Object.assign(importPreflight, {
    selectAll: saved.selectAll !== false,
    scopeFolder: saved.scopeFolder || '',
    exceptions: new Set(saved.exceptions || []),
    rejected: new Set(saved.rejected || []),
    grading: new Map(saved.grading || []),
  });
  const missing = new Set([...importPreflight.exceptions, ...importPreflight.grading.keys()].filter((path) => !importPreflight.knownItems.has(path)));
  let offset = importPreflight.items.length;
  while (missing.size && offset < importPreflight.availableCount) {
    const page = await libraryImportPage(importPreflight.id, sort, offset);
    if (token !== epoch) return;
    if (!page?.length) throw new Error(t('catalog.importScanUnavailable'));
    const selected = page.filter((item) => missing.delete(item.path));
    rememberCandidates(selected);
    offset += page.length;
  }
  importPreflight.exceptions = new Set([...importPreflight.exceptions].filter((path) => !missing.has(path)));
  importPreflight.grading = new Map([...importPreflight.grading].filter(([path]) => !missing.has(path)));
}

function rememberCandidates(items) {
  const known = new Map(importPreflight.knownItems);
  for (const item of items) known.set(item.path, item);
  importPreflight.knownItems = known;
}

export function clearPreflight() {
  epoch += 1;
  pendingDates = null;
  Object.assign(importPreflight, emptyState());
}

export function cancelScan() {
  if (!importPreflight.id && !importPreflight.loading) return;
  epoch += 1;
  importPreflight.loading = false;
  importPreflight.selectingDay = false;
  pendingCancel = libraryImportScanCancel().catch(() => {});
}

export async function scanSources(paths, sort) {
  if (pendingCancel) {
    await pendingCancel;
    pendingCancel = null;
  }
  const token = (epoch += 1);
  rememberSelection();
  Object.assign(importPreflight, emptyState(), { loading: true });
  try {
    const scan = await libraryImportScan(paths, sort);
    if (token !== epoch) return null;
    if (!scan) {
      importPreflight.loading = false;
      return null;
    }
    Object.assign(importPreflight, {
      requested: [...paths],
      id: scan.id,
      sources: scan.sources || [],
      items: scan.items || [],
      availableCount: scan.availableCount || 0,
      totalBytes: scan.totalBytes || 0,
      failedCount: scan.failedCount || 0,
      cloudOnlyCount: scan.cloudOnlyCount || 0,
      duplicateCount: scan.duplicateCount || 0,
      duplicatesPending: scan.duplicatesPending || false,
      found: scan.availableCount || 0,
      work: scan.work || null,
    });
    rememberCandidates(scan.items || []);
    await restoreSelection(paths, sort, token);
    if (token !== epoch) return null;
    importPreflight.loading = false;
    return scan;
  } catch (failure) {
    if (token !== epoch) return null;
    importPreflight.error = String(failure);
    importPreflight.loading = false;
    return null;
  }
}

export async function loadMoreCandidates(sort) {
  const state = importPreflight;
  if (!state.id || state.loading || state.loadingMore || reordering) return;
  if (state.items.length >= state.availableCount) return;
  const token = epoch;
  state.loadingMore = true;
  try {
    const page = await libraryImportPage(state.id, sort, state.items.length);
    if (token !== epoch) return;
    if (!page?.length) {
      state.availableCount = state.items.length;
      return;
    }
    state.items = state.items.concat(page);
    rememberCandidates(page);
  } catch (failure) {
    if (token === epoch) state.error = String(failure);
  } finally {
    state.loadingMore = false;
    void reorderWhenIdle();
  }
}

export async function reorderCandidates(sort) {
  const state = importPreflight;
  if (!state.id || state.loading) return;
  const token = epoch;
  try {
    const page = await libraryImportPage(state.id, sort, 0);
    if (token !== epoch) return;
    state.items = page || [];
    rememberCandidates(page || []);
  } catch (failure) {
    if (token === epoch) state.error = String(failure);
  }
}

// The capture dates replace the file dates and reorder the scan: the pages
// already shown are asked again, in the new order. A page load or a day
// selection pages by offsets in the old order, so the reorder waits for it.
let pendingDates = null;
let reordering = false;

export function applyCandidateDates(payload, sort) {
  if (!importPreflight.id || payload?.preflightId !== importPreflight.id) return;
  pendingDates = { id: payload.preflightId, sort };
  void reorderWhenIdle();
}

async function reorderWhenIdle() {
  const state = importPreflight;
  if (!pendingDates || state.loadingMore || state.selectingDay || reordering) return;
  const { id, sort } = pendingDates;
  pendingDates = null;
  if (id !== state.id) return;
  const token = epoch;
  reordering = true;
  try {
    const items = [];
    while (items.length < state.items.length) {
      const page = await libraryImportPage(state.id, sort, items.length);
      if (token !== epoch) return;
      if (!page?.length) break;
      items.push(...page);
    }
    state.items = items;
    rememberCandidates(items);
  } catch (failure) {
    if (token === epoch) state.error = String(failure);
  } finally {
    reordering = false;
  }
}

export function applyScanProgress(progress) {
  if (!importPreflight.loading) return;
  importPreflight.found = progress?.found || 0;
  importPreflight.skipped = progress?.skipped || 0;
}

export function applyDuplicateProgress(progress) {
  const state = importPreflight;
  if (!state.id || progress?.preflightId !== state.id) return;
  state.duplicateCount = progress.duplicates || 0;
  state.movedCount = progress.moved || 0;
  state.duplicatesPending = progress.done < progress.total;
  const paths = new Set(progress.duplicatePaths || []);
  if (!paths.size) return;
  state.items = state.items.map((item) =>
    paths.has(item.path) ? { ...item, duplicate: true } : item,
  );
  rememberCandidates([...state.knownItems.values()].map((item) =>
    paths.has(item.path) ? { ...item, duplicate: true } : item,
  ));
}

export function duplicateScanFailed(message) {
  importPreflight.duplicatesPending = false;
  importPreflight.error = String(message);
}

export function selectAllCandidates(on, folder = '') {
  if (importPreflight.selectingDay) return;
  importPreflight.selectAll = on;
  importPreflight.scopeFolder = on ? folder : '';
  importPreflight.exceptions = new Set();
  if (on) importPreflight.rejected = new Set();
}

function scopeCovers(item) {
  const state = importPreflight;
  if (!state.selectAll) return false;
  return !state.scopeFolder || item?.folder === state.scopeFolder;
}

function itemOf(target) {
  if (target && typeof target === 'object') return target;
  return importPreflight.knownItems.get(target) ?? null;
}

export function isCandidateSelected(target) {
  const item = itemOf(target);
  const path = item?.path ?? target;
  return scopeCovers(item) !== importPreflight.exceptions.has(path);
}

export function candidateFlag(path) {
  if (isCandidateSelected(path)) return 'pick';
  return importPreflight.rejected.has(path) ? 'reject' : 'none';
}

export function candidateGrading(path) {
  return importPreflight.grading.get(path) ?? {};
}

export function setCandidateGrading(path, change) {
  if (!path || importPreflight.selectingDay || !['rating', 'color'].includes(change?.kind)) return;
  const value = Number(change.value);
  if (!Number.isInteger(value) || value < 0 || value > 5) return;
  const grading = new Map(importPreflight.grading);
  grading.set(path, { ...candidateGrading(path), [change.kind === 'color' ? 'colorLabel' : 'rating']: value });
  importPreflight.grading = grading;
}

export function gradingPayload() {
  return Object.fromEntries(importPreflight.grading);
}

export function setCandidateFlag(path, flag) {
  if (!path) return;
  setCandidateFlags([path], flag);
}

export function setCandidateFlags(paths, flag) {
  if (importPreflight.selectingDay) return;
  const exceptions = new Set(importPreflight.exceptions);
  const rejected = new Set(importPreflight.rejected);
  for (const path of paths) {
    if (!path) continue;
    if ((flag === 'pick') === scopeCovers(itemOf(path))) exceptions.delete(path);
    else exceptions.add(path);
    if (flag === 'reject') rejected.add(path);
    else rejected.delete(path);
  }
  importPreflight.exceptions = exceptions;
  importPreflight.rejected = rejected;
}

export async function selectCandidateDay(item, on) {
  const state = importPreflight;
  if (!state.id || !item || state.selectingDay || reordering) return;
  const token = epoch;
  state.selectingDay = true;
  state.error = '';
  try {
    const candidates = await loadDayCandidates(item, state.availableCount, async (offset) => {
      if (token !== epoch) throw new Error('Import scan changed');
      return libraryImportPage(state.id, 'date:desc', offset);
    });
    if (token !== epoch) return;
    rememberCandidates(candidates);
    state.selectingDay = false;
    setCandidateFlags(candidates.map((candidate) => candidate.path), on ? 'pick' : 'none');
  } catch (failure) {
    if (token === epoch) state.error = String(failure);
  } finally {
    if (token === epoch) state.selectingDay = false;
    void reorderWhenIdle();
  }
}

export function toggleCandidate(path) {
  setCandidateFlag(path, isCandidateSelected(path) ? 'none' : 'pick');
}

export function selectCandidateRange(paths) {
  setCandidateFlags(paths, 'pick');
}

function scopeTotals() {
  const state = importPreflight;
  if (!state.scopeFolder) {
    return { count: state.availableCount, bytes: state.totalBytes };
  }
  const group = state.sources.find((source) => source.path === state.scopeFolder);
  return { count: group?.count ?? 0, bytes: group?.bytes ?? 0 };
}

function exceptionTotals() {
  const state = importPreflight;
  let count = 0;
  let bytes = 0;
  let duplicates = 0;
  let outside = 0;
  let outsideBytes = 0;
  let outsideDuplicates = 0;
  for (const item of state.knownItems.values()) {
    if (!state.exceptions.has(item.path)) continue;
    if (scopeCovers(item)) {
      count += 1;
      bytes += item.bytes || 0;
      if (item.duplicate) duplicates += 1;
    } else {
      outside += 1;
      outsideBytes += item.bytes || 0;
      if (item.duplicate) outsideDuplicates += 1;
    }
  }
  return { count, bytes, duplicates, outside, outsideBytes, outsideDuplicates };
}

export function selectedCandidateCount() {
  const state = importPreflight;
  if (!state.id) return 0;
  const totals = exceptionTotals();
  if (!state.selectAll) return totals.outside;
  return Math.max(0, scopeTotals().count - totals.count) + totals.outside;
}

export function selectedCandidateBytes() {
  const state = importPreflight;
  const totals = exceptionTotals();
  if (!state.selectAll) return totals.outsideBytes;
  return Math.max(0, scopeTotals().bytes - totals.bytes) + totals.outsideBytes;
}

export function selectedDuplicateCount() {
  const state = importPreflight;
  const totals = exceptionTotals();
  if (!state.selectAll) return totals.outsideDuplicates;
  if (state.scopeFolder) {
    return state.items.filter((item) => item.duplicate && isCandidateSelected(item)).length;
  }
  return Math.max(0, state.duplicateCount - totals.duplicates) + totals.outsideDuplicates;
}

export function selectionPayload() {
  return {
    all: importPreflight.selectAll,
    folder: importPreflight.scopeFolder || null,
    exceptions: Array.from(importPreflight.exceptions),
  };
}
