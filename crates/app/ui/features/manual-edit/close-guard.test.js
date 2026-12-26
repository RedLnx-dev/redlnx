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

import { beforeEach, expect, test } from 'bun:test';
import { tauriDouble } from './tauri-double.js';
import { installDevelopCloseGuard } from './close-guard.js';

let appWindow = null;

/// Has the user close the window while `flush` still has an edit to write.
async function closeWhileSaving(flush) {
  let pending = true;
  const errors = [];
  await installDevelopCloseGuard({
    controller: {
      hasPending: () => pending,
      releaseGestures: () => {},
      flush: () => flush().then(() => { pending = false; }),
    },
    onError: (error) => errors.push(error.message),
  });
  let prevented = false;
  const done = appWindow.requestClose({ preventDefault: () => { prevented = true; } });
  return { done, errors, prevented: () => prevented };
}

beforeEach(() => {
  tauriDouble.invoked.length = 0;
  appWindow = {
    destroyed: false,
    onCloseRequested: async (handler) => {
      appWindow.requestClose = handler;
      return () => {};
    },
    destroy: async () => { appWindow.destroyed = true; },
  };
  window.__TAURI__.window = { getCurrentWindow: () => appWindow };
});

test('the window closes only once the edit is written', async () => {
  const save = Promise.withResolvers();
  const close = await closeWhileSaving(() => save.promise);

  expect(close.prevented()).toBe(true);
  // The app's own close timeout is told to wait too.
  expect(tauriDouble.invoked).toContain('hold_window_close');
  expect(appWindow.destroyed).toBe(false);

  save.resolve();
  await close.done;
  expect(appWindow.destroyed).toBe(true);
});

test('an edit that cannot be written keeps the window open', async () => {
  const close = await closeWhileSaving(() => Promise.reject(new Error('disk full')));
  await close.done;

  expect(appWindow.destroyed).toBe(false);
  expect(close.errors).toEqual(['disk full']);
});
