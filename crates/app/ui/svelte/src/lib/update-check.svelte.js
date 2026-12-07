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

import { invoke } from './settings-bridge.js';

// "Keep RedLnx up to date" (setup and Settings): while the app is open it asks
// GitHub for the latest release at start and every 12 hours. Nothing installs
// by itself; the Console says when a newer version exists.
const KEY = 'redlnx.updateCheck';
const EVERY_MS = 12 * 60 * 60 * 1000;

export const updateCheck = $state({ on: localStorage.getItem(KEY) !== '0', newer: false, latest: '', url: '', notes: '', checking: false, checked: false, error: '' });

export const updateChecksOn = () => updateCheck.on;

export function setUpdateChecks(on) {
  updateCheck.on = on;
  localStorage.setItem(KEY, on ? '1' : '0');
  if (on) return startUpdateChecks();
  clearInterval(timer);
  timer = null;
}

// A check the user asked for says when it fails; the timed ones stay quiet.
export async function checkForUpdate(asked = false) {
  if (updateCheck.checking) return;
  updateCheck.checking = true;
  updateCheck.error = '';
  try {
    const found = await invoke('check_for_update');
    updateCheck.newer = Boolean(found?.newer);
    updateCheck.latest = found?.latest || '';
    updateCheck.url = found?.url || '';
    updateCheck.notes = found?.notes || '';
    updateCheck.checked = true;
  } catch (error) {
    if (asked) updateCheck.error = String(error);
  } finally {
    updateCheck.checking = false;
  }
}

let timer = null;

export function startUpdateChecks() {
  if (timer || !updateChecksOn()) return;
  void checkForUpdate();
  timer = setInterval(() => void checkForUpdate(), EVERY_MS);
}
