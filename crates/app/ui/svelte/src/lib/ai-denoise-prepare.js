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

import { denoisePrecomputeEnqueue, denoisePrecomputeProbe } from './jobs-bridge.js';
import { core, manualEdit } from './store-bridge.js';
import { showToast } from '../../shared/toast.js';

const CHOICE_KEY = 'redlnx.paste.aiDenoisePrepare';
// The most photos one probe call answers.
const PROBE_BATCH = 60;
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
  // The photo open in Develop has a session that prepares its own plane (out
  // of Develop the session is closed), and a photo whose plane is already
  // written has nothing to prepare.
  const developing = ['manual-edit-svelte', 'mood'].includes(core.getState().currentSection);
  const open = developing ? manualEdit.getState().photoPath : null;
  const unique = [...new Set((paths || []).filter((path) => path && path !== open))];
  missingPlanes(unique).then(startAiDenoisePreparation).catch((error) => showToast(String(error), 'error'));
}

async function missingPlanes(paths) {
  const missing = [];
  for (let start = 0; start < paths.length; start += PROBE_BATCH) {
    missing.push(...await denoisePrecomputeProbe(paths.slice(start, start + PROBE_BATCH)));
  }
  return missing;
}

export async function startAiDenoisePreparation(paths) {
  const unique = [...new Set((paths || []).filter(Boolean))];
  if (!unique.length) return;
  await denoisePrecomputeEnqueue(unique);
  window.dispatchEvent(new CustomEvent('redlnx:open-denoise-progress'));
}
