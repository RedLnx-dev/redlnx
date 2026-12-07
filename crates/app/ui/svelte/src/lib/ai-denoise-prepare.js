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

// A paste that turns AI denoise on leaves each target's first open running the
// network. Preparing the planes in the background moves that wait off the
// opens; which of the two happens is the photographer's call, remembered.

import { denoisePrecomputeEnqueue } from './jobs-bridge.js';
import { showToast } from '../../shared/toast.js';

const CHOICE_KEY = 'redlnx.paste.aiDenoisePrepare';
// A copy's selection holds whole groups or single controls (`group/control`).
const DENOISE_KEYS = new Set(['detail', 'ai_denoise', 'detail/ai_denoise']);

export function pastesAiDenoise(adjustments, groups) {
  const denoise = adjustments?.ai_denoise;
  return Boolean(denoise?.enabled && Number(denoise.strength) > 0) &&
    (groups || []).some((key) => DENOISE_KEYS.has(key));
}

/// 'background', 'open', or null until the photographer has chosen.
export function aiDenoisePrepareChoice() {
  try {
    const choice = localStorage.getItem(CHOICE_KEY);
    return choice === 'background' || choice === 'open' ? choice : null;
  } catch (_) {
    return null;
  }
}

export function setAiDenoisePrepareChoice(choice) {
  try {
    localStorage.setItem(CHOICE_KEY, choice);
  } catch (_) {
    return;
  }
}

export function prepareAiDenoiseAfterPaste(adjustments, groups, paths) {
  if (!pastesAiDenoise(adjustments, groups)) return;
  if (aiDenoisePrepareChoice() === 'open') {
    window.dispatchEvent(new CustomEvent('redlnx:ai-denoise-settings-pasted'));
    return;
  }
  const unique = [...new Set((paths || []).filter(Boolean))];
  if (!unique.length) return;
  startAiDenoisePreparation(unique).catch((error) => showToast(String(error), 'error'));
}

export async function startAiDenoisePreparation(paths) {
  const unique = [...new Set((paths || []).filter(Boolean))];
  if (!unique.length) return;
  await denoisePrecomputeEnqueue(unique);
  window.dispatchEvent(new CustomEvent('redlnx:open-denoise-progress'));
}
