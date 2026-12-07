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

import { createZoomScale } from '../grid-zoom.svelte.js';
import { DEFAULT_IMPORT_SORT, normalizeImportSort } from './import-sort.js';

const ZOOM_KEY = 'redlnx.import.zoom';
const SORT_KEY = 'redlnx.import.sort';
const ZOOM_LEVELS = [72, 100, 140, 195, 280];
const DEFAULT_ZOOM_INDEX = 1;

const zoom = createZoomScale({
  levels: ZOOM_LEVELS,
  storageKey: ZOOM_KEY,
  defaultIndex: DEFAULT_ZOOM_INDEX,
});

export const importGridView = $state({
  sort: normalizeImportSort(localStorage.getItem(SORT_KEY) || DEFAULT_IMPORT_SORT),
});

export function setImportSort(value) {
  importGridView.sort = normalizeImportSort(value);
  localStorage.setItem(SORT_KEY, importGridView.sort);
}

export function importRowHeight() {
  return zoom.value();
}

export function canImportZoom(delta) {
  return zoom.canZoom(delta);
}

export function importZoomBy(delta) {
  zoom.zoomBy(delta);
}
