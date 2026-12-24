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

// Vanilla -> island bridge: dispatches a `redlnx:toast` event that the Svelte
// ToastHost turns into pushToast. Vanilla code cannot import the runes store.

import { invoke } from '../core/tauri.js';
import { t } from '../i18n/index.js';
import { revealPath } from './reveal-path.js';

const TONES = new Set(['success', 'error', 'warning', 'info']);
const mapType = (type) => (TONES.has(type) ? type : 'info');

// A toast is timed unless its caller marks it `persistent`, kept until acted
// on or dismissed: only for what leaves data unsaved or a feature unusable (a
// sidecar or the catalog not written, a failed install, a security block, the
// render on the CPU). An error offers the logs folder when it brings no action
// of its own. Returns what closes the toast before the user does.
export function showToast(message, type = 'info', options = {}) {
  if (String(message).includes(t('settings.libraryRestartTitle'))) return;
  const tone = mapType(type);
  const persistent = Boolean(options.persistent);
  const logs = tone === 'error' && !options.action;
  const detail = {
    tone,
    title: options.title || defaultTitle(tone),
    message,
    duration: persistent ? null : Number.isFinite(options.duration) ? options.duration : 5000,
    action: logs ? t('common.openLogs') : options.action,
    onaction: logs ? openLogsFolder : options.onaction,
  };
  if (tone === 'error') {
    invoke?.('log_ui_error', {
      context: String(detail.title ?? ''),
      message: String(message ?? ''),
    })?.catch?.(() => {});
  }
  window.dispatchEvent(new CustomEvent('redlnx:toast', { detail }));
  return () => detail.dismiss?.();
}

// The folder of client.log, where an error is written in full.
export async function openLogsFolder() {
  try {
    const storage = await invoke('get_app_storage_info');
    await revealPath(storage.logs_dir);
  } catch (error) {
    showToast(String(error), 'warning');
  }
}

function defaultTitle(tone) {
  switch (tone) {
    case 'success':
      return t('common.done');
    case 'error':
      return t('common.error');
    case 'warning':
      return t('common.warning');
    default:
      return t('common.info');
  }
}
