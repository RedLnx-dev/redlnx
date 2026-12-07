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

import { elements } from '../core/dom.js';
import { t } from '../i18n/index.js';

let statusVersion = 0;

export function setFooterStatus(text, tone = 'ready', options = {}) {
  const { autoResetMs = 0, progress = null, indeterminate = false } = options;
  const version = ++statusVersion;

  applyFooterStatus(text, tone, { progress, indeterminate });

  if (autoResetMs > 0) {
    window.setTimeout(() => {
      if (statusVersion === version) {
        resetFooterStatus();
      }
    }, autoResetMs);
  }

  return version;
}

export function resetFooterStatus() {
  statusVersion += 1;
  applyFooterStatus('', 'ready');
}

function applyFooterStatus(text, tone, options = {}) {
  const statusIndicator = elements.statusIndicator || document.getElementById('system-status');
  const statusText = elements.statusText;
  const safeTone = normalizeTone(tone);
  const progress = normalizeProgress(options.progress);
  const showProgress = options.indeterminate || progress !== null;

  if (statusIndicator) {
    statusIndicator.className = `status-indicator status-${safeTone}`;
  }

  if (statusText) {
    statusText.textContent = text;
    statusText.className = `status-text status-${safeTone}`;
  }

  window.dispatchEvent(
    new CustomEvent('redlnx:footer-progress', {
      detail: { active: showProgress, progress },
    }),
  );
}

function normalizeProgress(progress) {
  if (progress === null || progress === undefined) return null;

  const value = Number(progress);
  if (!Number.isFinite(value)) return null;
  return Math.max(0, Math.min(100, value));
}

function normalizeTone(tone) {
  switch (tone) {
    case 'working':
    case 'success':
    case 'warning':
    case 'error':
    case 'ready':
      return tone;
    default:
      return 'ready';
  }
}
