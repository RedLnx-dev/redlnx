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

let spots = [{ id: 'painted', radius: 0.03 }];
globalThis.$state = (value) => value;
mock.module('./store-bridge.js', () => ({
  manualEdit: {
    getState: () => ({ adjustments: { spots } }),
    setAdjustmentField: (_field, value) => { spots = value; },
  },
}));

const { retouchTool, selectRetouch, updateRetouchSetting } = await import('./retouch-tool-state.svelte.js');

test('a new size is for the next stroke, not for the one just painted', () => {
  selectRetouch(null);
  retouchTool.lastId = 'painted';

  updateRetouchSetting('radius', 0.2);
  expect(retouchTool.radius).toBe(0.2);
  expect(spots).toEqual([{ id: 'painted', radius: 0.03 }]);

  selectRetouch('painted');
  updateRetouchSetting('radius', 0.1);
  expect(spots).toEqual([{ id: 'painted', radius: 0.1 }]);
});
