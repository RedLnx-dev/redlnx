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

// A11y quick-panel runtime: apply/persist the interface accessibility choices.
// Backend runtime settings are canonical; localStorage mirrors them ONLY so
// a11y-boot.js can stamp <html> before the first paint (no flash).

import { invoke } from '../core/tauri.js';

const CONTRAST_KEY = 'redlnx.a11y.contrastHigh';
const COLORBLIND_KEY = 'redlnx.a11y.colorblind';

export const A11Y_SCALE_STEPS = [90, 100, 110, 125];

export function applyA11yDom({ contrastHigh, colorblind }) {
  const root = document.documentElement;
  if (contrastHigh) root.setAttribute('data-a11y-contrast', 'high');
  else root.removeAttribute('data-a11y-contrast');
  if (colorblind) root.setAttribute('data-a11y-colorblind', 'on');
  else root.removeAttribute('data-a11y-colorblind');
  try {
    localStorage.setItem(CONTRAST_KEY, contrastHigh ? '1' : '0');
    localStorage.setItem(COLORBLIND_KEY, colorblind ? '1' : '0');
  } catch (_) {
    return;
  }
}

export function currentA11yDom() {
  const root = document.documentElement;
  return {
    contrastHigh: root.getAttribute('data-a11y-contrast') === 'high',
    colorblind: root.getAttribute('data-a11y-colorblind') === 'on',
  };
}

export function clampA11yScale(percent) {
  return A11Y_SCALE_STEPS.includes(Number(percent)) ? Number(percent) : 100;
}

export async function applyUiScale(percent) {
  if (!invoke) return;
  await invoke('set_ui_zoom', { percent: clampA11yScale(percent) });
}

/// Boot reconcile: the pre-paint script already applied the localStorage
/// mirror; once the backend settings arrive, they win (and re-mirror), and the
/// persisted zoom is applied.
export function syncA11yFromSettings(settings) {
  if (!settings) return;
  applyA11yDom({
    contrastHigh: !!settings.a11yContrastHigh,
    colorblind: !!settings.a11yColorblind,
  });
  const scale = clampA11yScale(settings.a11yUiScale ?? 100);
  if (scale !== 100) void applyUiScale(scale).catch(() => {});
}
