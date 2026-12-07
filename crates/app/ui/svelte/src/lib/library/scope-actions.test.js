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

const requests = [];
let scopeSize = 2500;
let searchFailure = null;

mock.module('../library-bridge.js', () => ({
  ...libraryBridgeStub(),
  librarySearch: async (text, facets, limit, sort, offset) => {
    requests.push({ facets, limit, offset });
    if (searchFailure) throw searchFailure;
    const start = offset ?? 0;
    const rows = Array.from({ length: Math.max(0, Math.min(limit, scopeSize - start)) }, (_, i) => ({
      path: `/shoot/${start + i}.raf`,
      asset_id: start + i,
      kind: 'raw',
    }));
    return { hits: rows };
  },
}));

mock.module('../shell-bridge.js', () => ({ navigateTo: () => {} }));

const { cullTargets } = await import('./scope-actions.js');

describe('scopePaths', () => {
  test('drains the scope instead of trusting a rendered count', async () => {
    requests.length = 0;
    const outcome = await cullTargets('folder', '/shoot');

    expect(outcome.paths.length).toBe(scopeSize);
    expect(requests.map((request) => request.offset)).toEqual([0, 1000, 2000]);
    expect(new Set(requests.map((request) => request.limit)).size).toBe(1);
    expect(requests[0].facets).toEqual({ folder: '/shoot' });
  });

  test('collection scope and empty scope preserve the exact facet and do not run a partial cull', async () => {
    scopeSize = 3;
    requests.length = 0;
    expect((await cullTargets('collection', 'set-1')).paths).toHaveLength(3);
    expect(requests[0].facets).toEqual({ collection_id: 'set-1' });

    scopeSize = 0;
    expect(await cullTargets('folder', '/empty')).toEqual({ error: 'cullAssistNoTargets' });
    scopeSize = 2500;
  });

  test('a scope above the cap fails rather than silently culling the first page; search errors propagate', async () => {
    scopeSize = 5000;
    expect((await cullTargets('folder', '/at-cap')).paths).toHaveLength(5000);

    scopeSize = 5001;
    requests.length = 0;
    expect(await cullTargets('collection', 'large-set')).toEqual({ error: 'cullAssistScopeTooLarge' });
    expect(requests.at(-1)).toEqual({ facets: { collection_id: 'large-set' }, limit: 1, offset: 5000 });

    searchFailure = new Error('catalog unavailable');
    await expect(cullTargets('folder', '/shoot')).rejects.toThrow('catalog unavailable');
    searchFailure = null;
    scopeSize = 2500;
  });
});
