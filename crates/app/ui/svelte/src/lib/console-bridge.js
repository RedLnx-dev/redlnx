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

// Console island bridge, same contract as store-bridge: the vanilla tree is
// external (dist-relative specifiers), so the island shares the app's state
// instance and tauri binding.
//
// Read-only: renders from core state and refreshes on `redlnx:home-data`
// (features/packs/library.js updateHomeSection).
import { invoke, fileSrc } from '../../core/tauri.js';

export { coreStore } from './store-bridge.js';
export { invoke, fileSrc };

// Build identity for the release-notes card and the About dialog (const env
// values on the Rust side, so this is a read, not work).
export function getBuildInfo() {
  return invoke('get_build_info');
}

let readySignalled = false;
export function signalConsoleReady() {
  if (readySignalled) return;
  readySignalled = true;
  try {
    invoke('console_first_paint').catch(() => {});
  } catch (_) {}
}

// Subscribe to the canonical "home data changed, re-render" signal. Returns an
// unsubscribe.
export function onHomeData(run) {
  window.addEventListener('redlnx:home-data', run);
  return () => window.removeEventListener('redlnx:home-data', run);
}
