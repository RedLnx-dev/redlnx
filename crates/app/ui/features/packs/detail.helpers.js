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

//! Pack detail: pure helpers (no DOM, no app `state`, no module-level mutable
//! state).

import { t } from '../../i18n/index.js';
import { COVER_IMAGE_EXTENSIONS } from './detail.constants.js';

export function displayGenre(value) {
  const text = String(value || '').trim();
  if (!text) return '';
  const key = styleTokenKey(text);
  const translated = t(`styleTags.${key}`);
  return translated === `styleTags.${key}` ? text : translated;
}

export function styleTokenKey(value) {
  return String(value || '')
    .trim()
    .replace(/&/g, ' and ')
    .replace(/[^a-z0-9]+/gi, ' ')
    .trim()
    .replace(/\s+([a-z0-9])/gi, (_, char) => char.toUpperCase())
    .replace(/^([A-Z])/, (char) => char.toLowerCase());
}

export function isCoverImagePath(path) {
  const ext = String(path || '').split('.').pop()?.toLowerCase();
  return Boolean(ext && COVER_IMAGE_EXTENSIONS.has(ext));
}
