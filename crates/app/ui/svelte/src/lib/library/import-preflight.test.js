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

import { beforeEach, expect, mock, test } from 'bun:test';

import { libraryBridgeStub } from './library-bridge-stub.js';

globalThis.$state = (value) => value;
const storage = new Map();
globalThis.localStorage = {
  getItem: (key) => storage.get(key) ?? null,
  setItem: (key, value) => storage.set(key, value),
};
let candidates = [];
let failPage = false;
mock.module('../library-bridge.js', () => ({
  ...libraryBridgeStub(),
  libraryImportPage: async (_id, sort, offset) => {
    if (failPage) throw new Error('scan unavailable');
    const items = [...candidates].sort(sort === 'name:asc'
      ? (a, b) => a.name.localeCompare(b.name)
      : (a, b) => b.modifiedAt - a.modifiedAt);
    return items.slice(offset, offset + 300);
  },
  libraryImportScan: async () => ({
    id: 'scan', items: candidates.slice(0, 300), availableCount: candidates.length,
    totalBytes: candidates.length * 10,
  }),
  libraryImportScanCancel: async () => {},
}));
mock.module('../i18n.js', () => ({ t: (key) => key }));
const state = await import('./import-preflight.svelte.js');

beforeEach(async () => {
  storage.clear();
  failPage = false;
  state.clearPreflight();
  candidates = Array.from({ length: 951 }, (_, index) => ({
    path: `card/${index}.raf`, name: `${index}.raf`, folder: 'card', bytes: 10,
    modifiedAt: new Date(2026, 8, index < 20 ? 16 : 12, 12).getTime(),
  }));
  await state.scanSources(['card'], 'date:desc');
});

test('deselecting a date excludes every photo beyond the loaded 300 candidates', async () => {
  state.setCandidateGrading(candidates[0].path, { kind: 'rating', value: 5 });
  state.setCandidateGrading(candidates[600].path, { kind: 'color', value: 2 });
  await state.selectCandidateDay(candidates[20], false);
  expect(state.importPreflight.items).toHaveLength(300);
  expect(state.selectionPayload().exceptions).toHaveLength(931);
  expect(state.selectedCandidateCount()).toBe(20);
  expect(state.selectedCandidateBytes()).toBe(200);
  expect(candidates.slice(20).every((item) => !state.isCandidateSelected(item))).toBe(true);
  await state.loadMoreCandidates('date:desc');
  expect(state.importPreflight.items.slice(300).every((item) => !state.isCandidateSelected(item))).toBe(true);
  await state.reorderCandidates('name:asc');
  expect(state.gradingPayload()).toEqual({ 'card/0.raf': { rating: 5 }, 'card/600.raf': { colorLabel: 2 } });
  expect(state.selectedCandidateCount()).toBe(20);
  expect(state.selectedCandidateBytes()).toBe(200);
});

test('a whole-day selection survives rescan and can be reselected', async () => {
  state.setCandidateGrading(candidates[0].path, { kind: 'rating', value: 0 });
  state.setCandidateGrading(candidates[600].path, { kind: 'color', value: 0 });
  await state.selectCandidateDay(candidates[20], false);
  await state.scanSources(['card'], 'date:desc');
  expect(state.gradingPayload()).toEqual({ 'card/0.raf': { rating: 0 }, 'card/600.raf': { colorLabel: 0 } });
  expect(state.selectedCandidateCount()).toBe(20);
  await state.selectCandidateDay(candidates[20], true);
  expect(state.selectedCandidateCount()).toBe(951);
  expect(state.selectionPayload().exceptions).toEqual([]);
  state.forgetSelection();
  state.clearPreflight();
  await state.scanSources(['card'], 'date:desc');
  expect(state.gradingPayload()).toEqual({});
});

test('a failed scan page leaves the original selection intact and reports the error', async () => {
  failPage = true;
  await state.selectCandidateDay(candidates[20], false);
  expect(state.selectedCandidateCount()).toBe(951);
  expect(state.importPreflight.selectingDay).toBe(false);
  expect(state.importPreflight.error).toContain('scan unavailable');
});

test('selecting one date from an empty selection includes all its unloaded photos', async () => {
  state.selectAllCandidates(false);
  await state.selectCandidateDay(candidates[20], true);
  expect(state.selectedCandidateCount()).toBe(931);
  expect(state.selectionPayload().all).toBe(false);
  expect(state.selectionPayload().exceptions).toHaveLength(931);
});

test('restoring a selection does not count photos that are no longer on the card', async () => {
  state.setCandidateGrading(candidates[900].path, { kind: 'rating', value: 4 });
  await state.selectCandidateDay(candidates[20], false);
  candidates = candidates.slice(0, 21);
  await state.scanSources(['card'], 'date:desc');
  expect(state.selectedCandidateCount()).toBe(20);
  expect(state.selectionPayload().exceptions).toEqual(['card/20.raf']);
  expect(state.gradingPayload()).toEqual({});
});
