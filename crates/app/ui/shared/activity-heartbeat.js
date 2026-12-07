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

// In-app activity signal for the Governor: pointer/keyboard/scroll, debounced,
// forwarded so background pools tighten while the user works and idle jobs
// start when they stop. Window listeners only; the app never watches the OS.
// Slider drags reach the same heartbeat backend-side (set_render_state), even
// with the pointer outside the window.

import { invoke } from '../core/tauri.js';

// One beat every ≤2 s while input flows: far inside the backend's 10 s
// Active window, negligible IPC.
const BEAT_MS = 2000;

let installed = false;
let lastBeat = 0;

function beat() {
  const now = Date.now();
  if (now - lastBeat < BEAT_MS) return;
  lastBeat = now;
  invoke?.('ui_activity_heartbeat')?.catch?.(() => {});
}

// Idempotent + Tauri-guarded: a browser preview (no window.__TAURI__) is a
// silent no-op.
export function installActivityHeartbeat() {
  if (installed || typeof invoke !== 'function') return;
  installed = true;
  for (const type of ['pointermove', 'pointerdown', 'keydown', 'wheel']) {
    window.addEventListener(type, beat, { passive: true, capture: true });
  }
  window.addEventListener('scroll', beat, { passive: true, capture: true });
}
