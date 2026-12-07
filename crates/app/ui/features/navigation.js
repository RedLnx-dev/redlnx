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
import { state } from '../core/state.js';

// Mood is Manual's own panel with the Mood column: it shows that section, so
// the viewer, the strip and the presenter are the same.
const SECTION_HOSTS = { mood: 'manual-edit-svelte' };

export function createNavigationController({
  updateHomeSection
}) {
  function switchSection(sectionId) {
    const shown = SECTION_HOSTS[sectionId] ?? sectionId;
    elements.sections.forEach((section) => {
      section.classList.toggle('active', section.id === `section-${shown}`);
    });

    state.currentSection = sectionId;

    // The one notification of a section change, whoever drove it;
    // state.currentSection stays the source of truth.
    window.dispatchEvent(new CustomEvent('redlnx:section-changed', { detail: { section: sectionId } }));

    if (sectionId === 'home') {
      updateHomeSection();
    }
  }

  return { switchSection };
}
