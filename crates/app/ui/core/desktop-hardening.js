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

//! Document-level handlers that make the webview behave like an app shell.
//! Per-component defaults live in Input.svelte; this covers the vanilla inputs.

import { tauriApi } from './tauri.js';

// Browser context menu only on editable fields; the app's own menu
// (lib/context-menu.svelte.js) prevents default itself.
function blockBrowserContextMenu() {
  document.addEventListener('contextmenu', (event) => {
    const editable = event.target?.closest?.('input, textarea, [contenteditable]');
    if (!editable) event.preventDefault();
  });
}

// A DOM file drop would navigate to file://; real drops arrive via Tauri's
// drag-drop event, so swallowing DOM dragover/drop is safe.
function blockWebviewFileNavigation() {
  document.addEventListener('dragover', (event) => event.preventDefault());
  document.addEventListener('drop', (event) => event.preventDefault());
}

// The webview's own print would put the whole interface on paper: sheets are
// printed from the print workspace (`global.print`).
function blockWebviewPrint() {
  document.addEventListener(
    'keydown',
    (event) => {
      if ((event.ctrlKey || event.metaKey) && (event.code === 'KeyP' || event.key?.toLowerCase() === 'p')) {
        event.preventDefault();
      }
    },
    true,
  );
}

// External http(s) links open in the browser via the opener plugin; inside the
// webview they would replace the app.
function routeExternalLinksOut() {
  document.addEventListener('click', (event) => {
    const link = event.target?.closest?.('a[href^="http"]');
    if (!link) return;
    event.preventDefault();
    const url = link.href;
    if (tauriApi?.opener?.openUrl) {
      tauriApi.opener.openUrl(url).catch((error) => console.error('openUrl failed:', error));
    }
  });
}

// No spellcheck or autofill on the vanilla text fields (Input.svelte covers the
// Svelte ones).
function tameVanillaInputs() {
  const fields = document.querySelectorAll(
    'input:not([type="range"]):not([type="checkbox"]):not([type="radio"]), textarea'
  );
  fields.forEach((field) => {
    if (!field.hasAttribute('spellcheck')) field.spellcheck = false;
    if (!field.hasAttribute('autocomplete')) field.setAttribute('autocomplete', 'off');
  });
}

export function initDesktopHardening() {
  blockBrowserContextMenu();
  blockWebviewFileNavigation();
  blockWebviewPrint();
  routeExternalLinksOut();
  tameVanillaInputs();
}
