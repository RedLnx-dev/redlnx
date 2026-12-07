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

import { showToast } from './toast.js';
import { setFooterStatus } from './status.js';
import { t } from '../i18n/index.js';

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

export async function runAsyncFeedback({
  button,
  pendingLabel,
  successLabel,
  successMessage,
  errorMessage,
  action,
  pendingStatus,
  successStatus,
  errorStatus,
  resetDelay = 900
}) {
  const originalLabel = button?.dataset.originalLabel || button?.textContent || '';

  if (button) {
    if (!button.dataset.originalLabel) {
      button.dataset.originalLabel = originalLabel;
    }
    button.disabled = true;
    button.classList.remove('is-success', 'is-error');
    button.classList.add('is-busy');
    if (pendingLabel) {
      button.textContent = pendingLabel;
    }
    button.setAttribute('aria-busy', 'true');
  }

  setFooterStatus(pendingStatus || pendingLabel || t('common.working'), 'working');

  try {
    const result = await action();

    if (button) {
      button.classList.remove('is-busy', 'is-error');
      button.classList.add('is-success');
      button.textContent = successLabel || originalLabel;
      button.setAttribute('aria-busy', 'false');
    }

    if (successMessage) {
      const message = typeof successMessage === 'function' ? successMessage(result) : successMessage;
      if (message) {
        showToast(message, 'success', { title: 'Saved' });
      }
    }

    setFooterStatus(successStatus || successLabel || t('common.done'), 'success', { autoResetMs: 2200 });

    if (button) {
      await wait(resetDelay);
      button.classList.remove('is-success');
      button.disabled = false;
      button.textContent = originalLabel;
    }

    return result;
  } catch (error) {
    if (button) {
      button.classList.remove('is-busy', 'is-success');
      button.classList.add('is-error');
      button.disabled = false;
      button.textContent = originalLabel;
      button.setAttribute('aria-busy', 'false');
      window.setTimeout(() => button.classList.remove('is-error'), 1200);
    }

    const message = typeof errorMessage === 'function' ? errorMessage(error) : errorMessage;
    if (message) {
      showToast(message, 'error', { title: 'Save Failed' });
    }

    setFooterStatus(errorStatus || t('common.actionFailed'), 'error', { autoResetMs: 3200 });

    throw error;
  }
}
