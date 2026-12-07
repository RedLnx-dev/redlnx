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

import { getStoredValue, setStoredValue } from '../../core/storage.js';

export const NATIVE_TITLE_BAR_KEY = 'redlnx.settings.nativeTitleBar';
export const NATIVE_TITLE_BAR_EVENT = 'redlnx:native-title-bar-changed';

export function supportsNativeTitleBarSetting(platform = globalThis.navigator?.platform) {
  const name = String(platform || '').trim().toLowerCase();
  return name.includes('linux') || name.includes('mac') || name.includes('darwin');
}

export function readNativeTitleBarEnabled() {
  return getStoredValue(NATIVE_TITLE_BAR_KEY) === '1';
}

function currentWindow(tauriApi = globalThis.window?.__TAURI__) {
  const windowApi = tauriApi?.window;
  const getter = windowApi?.getCurrentWindow || windowApi?.getCurrent;
  return typeof getter === 'function' ? getter() : null;
}

export async function applyNativeTitleBar(enabled, platform, tauriApi) {
  if (!supportsNativeTitleBarSetting(platform)) return false;
  const appWindow = currentWindow(tauriApi);
  if (typeof appWindow?.setDecorations !== 'function') {
    throw new Error('Native window decorations are unavailable');
  }
  await appWindow.setDecorations(Boolean(enabled));
  return true;
}

export async function writeNativeTitleBarEnabled(enabled, platform, tauriApi) {
  const applied = await applyNativeTitleBar(enabled, platform, tauriApi);
  if (applied) {
    setStoredValue(NATIVE_TITLE_BAR_KEY, enabled ? '1' : '0');
    globalThis.window?.dispatchEvent(new CustomEvent(NATIVE_TITLE_BAR_EVENT, { detail: Boolean(enabled) }));
  }
  return applied;
}

export function applyStoredNativeTitleBar(platform, tauriApi) {
  return applyNativeTitleBar(readNativeTitleBarEnabled(), platform, tauriApi);
}
