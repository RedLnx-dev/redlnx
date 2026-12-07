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

import { CROP_GUIDES, nextGuide } from './crop-guides.js';

const STORAGE_KEY = 'redlnx.manualEdit.geometry.cropGuide';
const OPACITY_KEY = 'redlnx.manualEdit.geometry.cropGuideOpacity';
const FALLBACK = 'thirds';
const DEFAULT_OPACITY = 0.7;

function storedGuide() {
  try {
    const key = localStorage.getItem(STORAGE_KEY);
    return CROP_GUIDES.includes(key) ? key : FALLBACK;
  } catch (_) {
    return FALLBACK;
  }
}

function storedOpacity() {
  try {
    const value = Number(localStorage.getItem(OPACITY_KEY));
    return value >= 0.05 && value <= 1 ? value : DEFAULT_OPACITY;
  } catch (_) {
    return DEFAULT_OPACITY;
  }
}

export const cropGuide = $state({ key: storedGuide(), opacity: storedOpacity() });

export function setCropGuideOpacity(value) {
  const next = Math.min(1, Math.max(0.05, Number(value) || 0));
  cropGuide.opacity = next;
  try {
    localStorage.setItem(OPACITY_KEY, String(next));
  } catch (_) {
    return;
  }
}

export function setCropGuide(key) {
  if (!CROP_GUIDES.includes(key)) return;
  cropGuide.key = key;
  try {
    localStorage.setItem(STORAGE_KEY, key);
  } catch (_) {
    return;
  }
}

export function cycleCropGuide() {
  setCropGuide(nextGuide(cropGuide.key));
}
