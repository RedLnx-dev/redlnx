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

import { expect, mock, test } from 'bun:test';

const opened = [];
mock.module('../../features/manual-edit/autosave.js', () => ({ flushDevelopAutosave: async () => {} }));
mock.module('./asset-by-path.js', () => ({
  resolveAssetIdByPath: async (path) => (path === '/shoot/hidden.arw' ? 'id-hidden' : null),
}));
mock.module('./print/desk.svelte.js', () => ({ desk: {}, openPrint: (assets) => opened.push(assets) }));
mock.module('./print/photos.svelte.js', () => ({ startPhotos: () => {} }));
mock.module('./soft-proof.svelte.js', () => ({ softProof: {} }));

const { openPrintSheet } = await import('./print-sheet.svelte.js');

test('a photo known by path alone prints under its catalog id', async () => {
  await openPrintSheet([
    { path: '/shoot/hidden.arw' },
    { path: '/shoot/listed.arw', asset_id: 'id-listed' },
    { path: '/elsewhere/loose.arw' },
  ]);

  expect(opened[0].map((asset) => asset.asset_id)).toEqual(['id-hidden', 'id-listed', null]);
});
