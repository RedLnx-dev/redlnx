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

import { navigateTo } from '../shell-bridge.js';

const OPEN_EVENT = 'redlnx:library-open-folder';

function openLibraryAt(detail) {
  navigateTo('catalog');
  window.dispatchEvent(new CustomEvent(OPEN_EVENT, { detail }));
}

// The library's one search field, from any page.
export function openLibrarySearch() {
  navigateTo('catalog');
  requestAnimationFrame(() => {
    const field = document.querySelector('#section-catalog .suite-header-input');
    field?.focus();
    field?.select();
  });
}

// The catalog spells paths with `/` on Windows too (`catalog::path_text`);
// a dialog or scan path arrives with `\` and would match no folder node.
export const catalogPath = (path) =>
  /^([A-Za-z]:\\|\\\\)/.test(path) ? path.replace(/\\/g, '/') : path;

// `revealPath` scrolls the opened scope to that photo once its grid has loaded.
export function openLibraryFolder(path, revealPath = '') {
  if (!path) return;
  openLibraryAt({ path: catalogPath(path), revealPath: catalogPath(revealPath) });
}

export function openLibraryCollection(collectionId, revealPath = '') {
  if (!collectionId) return;
  openLibraryAt({ collectionId, revealPath });
}

// A filter over the library, shown like a search: no collection is created.
export function openLibraryFacets(facets, label) {
  openLibraryAt({ facets, label });
}
