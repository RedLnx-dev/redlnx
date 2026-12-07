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

import { expect, test } from 'bun:test';
import * as state from './state.js';

test('denoise strength and model belong to the photo and do not leak on navigation', () => {
  const photo = { photo_path: 'photo.raf', width: 4, height: 4,
    adjustments: { exposure: 1, ai_denoise: { enabled: false, strength: 0, model: 'tree_net' } } };
  state.adoptPhoto(photo);
  state.setAiDenoiseStrength(70, 'ansel');
  const saved = state.getState().adjustments;
  expect(saved.ai_denoise).toEqual({ enabled: true, strength: 70, model: 'ansel' });
  expect(state.getState().saveState).toBe('dirty');
  state.setAiDenoiseStrength(60, 'tree_net');
  expect(state.getState().adjustments.ai_denoise.model).toBe('ansel');
  state.adoptPhoto({ ...photo, photo_path: 'next.raf' });
  expect(state.getState().adjustments.ai_denoise).toEqual(photo.adjustments.ai_denoise);
  state.setAiDenoiseStrength(30);
  expect(state.getState().adjustments.ai_denoise).toEqual({ enabled: true, strength: 30, model: 'tree_net' });
  state.adoptPhoto({ ...photo, adjustments: saved });
  expect(state.getState().adjustments.ai_denoise).toEqual({ enabled: true, strength: 70, model: 'ansel' });
  state.reset();
});
