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

import { describe, expect, mock, test } from 'bun:test';

import { libraryBridgeStub } from './library-bridge-stub.js';

const listened = [];
globalThis.$state = (value) => value;
mock.module('../library-bridge.js', () => ({
  ...libraryBridgeStub(),
  onLibraryMutation: (run) => {
    listened.push('library-catalog-mutated');
    return Promise.resolve(run);
  },
}));
mock.module('./library-filter.svelte.js', () => ({
  applyLibraryBrowseMutation: () => {},
  applyLibraryTimelineMutation: () => {},
}));
mock.module('./scope-cover.svelte.js', () => ({ invalidateScopeCovers: () => {} }));
mock.module('./library-selection.svelte.js', () => ({
  librarySelection: { assets: {} },
  updateSelectedAssets: () => {},
}));

const { reduceLibraryMutation } = await import('./library-mutations.svelte.js');

describe('reduceLibraryMutation', () => {
  test('routes each affected domain from one subscription', () => {
    const calls = [];
    const routes = {
      timeline: (payload) => calls.push(['timeline', payload.kind]),
      browse: (payload) => calls.push(['browse', payload.kind]),
      covers: (payload) => calls.push(['covers', payload.kind]),
    };
    const state = { lastSequence: 0 };

    expect(
      reduceLibraryMutation(
        state,
        { sequence: 4, kind: 'folder-moved', timeline: true, browse: true, covers: true },
        routes,
      ),
    ).toBe(true);
    expect(calls).toEqual([
      ['timeline', 'folder-moved'],
      ['browse', 'folder-moved'],
      ['covers', 'folder-moved'],
    ]);
    expect(listened).toEqual(['library-catalog-mutated']);
  });

  test('ignores a redelivered or older sequence without keeping a queue', () => {
    const calls = [];
    const routes = {
      timeline: (payload) => calls.push(payload.sequence),
      browse: () => {},
      covers: () => {},
    };
    const state = { lastSequence: 8 };

    expect(reduceLibraryMutation(state, { sequence: 8, timeline: true }, routes)).toBe(false);
    expect(reduceLibraryMutation(state, { sequence: 7, timeline: true }, routes)).toBe(false);
    expect(reduceLibraryMutation(state, { sequence: 9, timeline: true }, routes)).toBe(true);
    expect(calls).toEqual([9]);
    expect(state.lastSequence).toBe(9);
    expect(Object.keys(state)).toEqual(['lastSequence']);
  });
});
