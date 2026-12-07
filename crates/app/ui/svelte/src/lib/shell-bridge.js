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

// AppShell island bridge (like store-bridge.js): the shared i18n and the
// section-navigation events. Specifiers are dist-relative (Bun keeps them
// verbatim): keep in sync with the dist depth.
export { t } from './i18n.js';

// switchSection in app.js is the only writer of state.currentSection.
export function navigateTo(section) {
  window.dispatchEvent(new CustomEvent('redlnx:navigate', { detail: { section } }));
}

// The two develop sections and the one EDIT last showed (EditModeSwitch keeps
// it): a photo opened from anywhere lands there, Classic the first time.
export const EDIT_MODE_KEY = 'redlnx.nav.editMode';
export const EDIT_SECTIONS = { classic: 'manual-edit-svelte', smart: 'mood' };

export function storedEditMode() {
  try {
    return localStorage.getItem(EDIT_MODE_KEY) === 'smart' ? 'smart' : 'classic';
  } catch (_) {
    return 'classic';
  }
}

export function navigateToEdit() {
  navigateTo(EDIT_SECTIONS[storedEditMode()]);
}

// 'redlnx:section-changed' fires after every switchSection, whoever drove it.
// Returns an unsubscribe.
export function onSectionChanged(run) {
  const handler = (event) => run(event.detail.section);
  window.addEventListener('redlnx:section-changed', handler);
  return () => window.removeEventListener('redlnx:section-changed', handler);
}
