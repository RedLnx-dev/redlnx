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

import { releaseObjectUrl, retainObjectUrl } from './preview-object-urls.js';

const BUDGET_BYTES = 48 * 1024 * 1024;

const entries = new Map();
let residentBytes = 0;

function touch(path, entry) {
  entries.delete(path);
  entries.set(path, entry);
}

function drop(path) {
  const entry = entries.get(path);
  if (!entry) return;
  residentBytes -= entry.bytes;
  entries.delete(path);
  releaseObjectUrl(entry.url);
}

function evict() {
  while (residentBytes > BUDGET_BYTES && entries.size > 1) {
    drop(entries.keys().next().value);
  }
}

export function rememberFrame(path, { key, maxDim, url, bytes }) {
  if (!path || !url) return;
  drop(path);
  const entry = { key: key ?? null, maxDim: maxDim ?? null, url, bytes: Number(bytes) || 0 };
  retainObjectUrl(url);
  residentBytes += entry.bytes;
  touch(path, entry);
  evict();
}

export function cachedFrame(path) {
  return (path && entries.get(path)) || null;
}
