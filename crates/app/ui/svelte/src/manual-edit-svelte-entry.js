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

// Entry for the manual-edit panel: mounts the layout and hosts the plain-JS
// edit core (features/manual-edit/: preview, scopes) in its zones. Those
// imports are external (build.js), so it shares the store, scopes emitter and
// render generation with the Mood surface. The preview is hosted on
// section-activate and torn down on deactivate, so the render loop and zoom
// toolbar run only while the panel is visible.
import { mount } from 'svelte';
import ManualEditPanel from './ManualEditPanel.svelte';
import { setupDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { setupPreview } from '../../features/manual-edit/preview.js';

const sectionEl = document.getElementById('section-manual-edit-svelte');
const rootEl = document.getElementById('manual-edit-svelte-root');

if (sectionEl && rootEl) {
  setupDevelopAutosave();
  mount(ManualEditPanel, { target: rootEl });

  const q = (id) => rootEl.querySelector('#' + id);
  let previewTeardown = null;

  function activate() {
    if (!previewTeardown) {
      previewTeardown = setupPreview({
        imageEl: q('me-svelte-preview-image'),
        // Lives in the shell footer with the other status readouts, not under
        // this section's root, so it is looked up document-wide.
        statusEl: document.getElementById('me-svelte-preview-status'),
        areaEl: q('me-svelte-preview-area'),
        ghostEl: q('me-svelte-preview-ghost'),
      });
    }
  }

  function deactivate() {
    if (previewTeardown) {
      previewTeardown();
      previewTeardown = null;
    }
  }

  function sync() {
    const active = sectionEl.classList.contains('active');
    if (active) activate();
    else deactivate();
  }

  // React to the section gaining/losing `.active` from the real navigation
  // (switchSection toggles `.active` on `#section-manual-edit-svelte`): host the
  // preview lazily when shown, tear it down when the user navigates away.
  new MutationObserver(sync).observe(sectionEl, {
    attributes: true,
    attributeFilter: ['class'],
  });

  sync();
}
