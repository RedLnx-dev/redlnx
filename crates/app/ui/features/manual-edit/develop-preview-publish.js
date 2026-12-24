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

// The library shows an edited photo as edited. Edits mark the backend session
// dirty and leaving the photo publishes it. Here the first settled frame of an
// opened photo asks the backend whether its stored previews already are its
// develop; when not, the session is marked too (a purge, a first run, a photo
// left while the app closed). Nothing renders on open.
//
// No timers: WebView2 throttles them while the native preview window holds
// the screen. Requests coalesce on the one in flight instead.
import { invoke } from '../../core/tauri.js';

let running = false;
let queued = null;
let lastOpened = null;

async function pump() {
  running = true;
  while (queued) {
    const photoPath = queued;
    queued = null;
    try {
      await invoke('publish_develop_preview', { photoPath });
    } catch (error) {
      console.warn('[develop] library preview publish failed', error);
    }
  }
  running = false;
}

/// A settled frame of `photoPath` (and optional `variantId`) is on screen.
export function noteSettledFrame(photoPath, variantId = null) {
  if (!photoPath || !invoke) return;
  const key = `${photoPath}\0${variantId || ''}`;
  if (key === lastOpened) return;
  lastOpened = key;
  queued = photoPath;
  if (!running) void pump();
}
