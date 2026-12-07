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

const APP_STORAGE_KEY_PREFIX = 'redlnx';

export const SETTINGS_STORAGE_KEY = `${APP_STORAGE_KEY_PREFIX}.settings.v1`;
export const LAST_STYLE_KEY = `${APP_STORAGE_KEY_PREFIX}.last-style-id`;
export const TRAINING_PREVIEW_STORAGE_KEY = `${APP_STORAGE_KEY_PREFIX}.training-preview`;
export const STYLE_COVER_STORAGE_KEY = `${APP_STORAGE_KEY_PREFIX}.style-covers.v1`;

// All localStorage keys live under the `redlnx.` namespace defined by
// `APP_STORAGE_KEY_PREFIX`. No key was ever stored under another prefix, so
// there is nothing to migrate.

export function getStoredValue(primaryKey) {
  try {
    return window.localStorage.getItem(primaryKey);
  } catch (_) {
    return null;
  }
}

export function setStoredValue(primaryKey, value) {
  try {
    window.localStorage.setItem(primaryKey, value);
  } catch (_) {}
}

export function readTrainingPreviewFlag() {
  return getStoredValue(TRAINING_PREVIEW_STORAGE_KEY) !== '0';
}
