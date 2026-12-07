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

import { tauriApi, invoke } from '../core/tauri.js';

export async function revealPath(path) {
  const normalized = String(path || '')
    .replace(/[\r\n]+/g, '')
    .trim();
  if (!normalized) throw new Error('empty path');

  let openerError = null;
  try {
    const looksLikeFile = /\.[^\\/]+$/.test(normalized);
    if (tauriApi?.opener?.revealItemInDir && looksLikeFile) {
      await tauriApi.opener.revealItemInDir(normalized);
    } else if (tauriApi?.opener?.openPath) {
      await tauriApi.opener.openPath(normalized);
    } else {
      await invoke('open_path', { path: normalized });
    }
    return;
  } catch (error) {
    openerError = error;
  }

  try {
    await invoke('open_path', { path: normalized });
  } catch (error) {
    console.error('Failed to open path:', error, openerError);
    throw error;
  }
}
