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

import { untrack } from 'svelte';
import {
  listActions as coreListActions,
  registerShortcutHandler as coreRegisterShortcutHandler,
} from '../../core/shortcuts.js';

export {
  actionsForShortcut,
  activeShortcutPreset,
  applyShortcutPreset,
  captureShortcut,
  executeShortcutAction,
  formatShortcut,
  fuzzyScore,
  getShortcutContext,
  installShortcutDispatcher,
  keyboardCaptured,
  listShortcutPresets,
  resetAllShortcutOverrides,
  resetShortcutOverride,
  setShortcutOverride,
  shortcutConflicts,
  shortcutOverlaps,
  subscribeShortcuts,
  topModalDialog,
} from '../../core/shortcuts.js';

/// Registration runs `publish()`, whose subscribers resolve every handler
/// guard; inside an `$effect` those reads would join its dependencies and
/// re-register on every photo change (measured: ~550 ms of guard
/// `querySelector`s on one keydown). `untrack` keeps the registry's reads out;
/// the caller's own reads still track.
export function registerShortcutHandler(id, handler) {
  return untrack(() => coreRegisterShortcutHandler(id, handler));
}

/// Same reason from the other side: a component that lists actions wants the
/// registry revision, not a dependency on every signal the guards happen to
/// touch while it lists them.
export function listActions(options) {
  return untrack(() => coreListActions(options));
}
