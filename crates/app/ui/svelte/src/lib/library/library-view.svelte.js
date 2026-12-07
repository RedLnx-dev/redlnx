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
import { switchFilterScope } from './library-filter.svelte.js';

// Target justified-row height in px, sparse (tall rows) to dense. 900/1200 push
// one image per row; 95/115 reach ~6-8 columns on a 1440p viewport. A persisted
// index from the older 9-level scale (without 95/115) is shifted by ZOOM_SHIFT
// once, keeping the user's row height.
export const ZOOM_LEVELS = [95, 115, 140, 180, 235, 300, 380, 500, 680, 900, 1200];

// 235px, the fresh-install default row height.
const DEFAULT_ZOOM_INDEX = 4;
// Low-end levels prepended to the older 9-level scale.
const ZOOM_SHIFT = 2;

const ZOOM_KEY = 'redlnx.library.zoom';
// The scale generation of the persisted index; absent or stale means the
// older scale, migrated once.
const ZOOM_SCALE_KEY = 'redlnx.library.zoomScale';
const ZOOM_SCALE = '2';
const VIEW_KEY = 'redlnx.library.view';

const zoom = createZoomScale({
  levels: ZOOM_LEVELS,
  storageKey: ZOOM_KEY,
  defaultIndex: DEFAULT_ZOOM_INDEX,
  migrate: (index) =>
    localStorage.getItem(ZOOM_SCALE_KEY) === ZOOM_SCALE ? index : index + ZOOM_SHIFT,
});

const VIEW_MODES = new Set(['grid', 'folders', 'collections', 'map', 'people']);
const MAP_SCOPE_KEY = 'redlnx.library.mapScope';
const MAP_PANEL_KEY = 'redlnx.library.mapPanel';

function normalizeView(mode) {
  return VIEW_MODES.has(mode) ? mode : 'grid';
}

function storedView() {
  return normalizeView(localStorage.getItem(VIEW_KEY));
}

export const libraryView = $state({
  mode: storedView(),
  mapScope: ['folder', 'collection'].includes(localStorage.getItem(MAP_SCOPE_KEY)) ? localStorage.getItem(MAP_SCOPE_KEY) : '',
  mapPanel: localStorage.getItem(MAP_PANEL_KEY) === 'true',
  mapFocus: null,
});

// Stamp the current scale once the initial index is resolved so a later zoomBy()
// write (index only) is never re-migrated on the next load.
localStorage.setItem(ZOOM_SCALE_KEY, ZOOM_SCALE);

export function zoomRowHeight() {
  return zoom.value();
}

export function zoomIndex() {
  return zoom.index();
}

export function canZoom(delta) {
  return zoom.canZoom(delta);
}

export function zoomBy(delta) {
  zoom.zoomBy(delta);
}

// The photo view a mode shows: the whole library, a folder or a collection.
// Each keeps its own query and photo order.
export function viewKind(mode = libraryView.mode, mapScope = libraryView.mapScope) {
  if (mode === 'folders') return 'folder';
  if (mode === 'collections') return 'collection';
  if (mode === 'people') return 'person';
  if (mode === 'map') return mapScope || 'grid';
  return 'grid';
}

export function setViewMode(mode) {
  const before = viewKind();
  if (mode === 'map' && libraryView.mode !== 'map') {
    setMapScope(libraryView.mode === 'folders' ? 'folder' : libraryView.mode === 'collections' ? 'collection' : '');
  }
  libraryView.mode = normalizeView(mode);
  localStorage.setItem(VIEW_KEY, libraryView.mode);
  const after = viewKind();
  if (after !== before) switchFilterScope(before, after);
}

// The people; again, back to the view they were opened from.
let peopleFrom = 'grid';
export function togglePeople() {
  if (libraryView.mode !== 'people') {
    peopleFrom = libraryView.mode;
    return setViewMode('people');
  }
  setViewMode(peopleFrom);
}

// The map of the view's photos; again, back to that view.
let mapFrom = 'grid';
export function toggleMap() {
  if (libraryView.mode !== 'map') {
    mapFrom = libraryView.mode;
    return setViewMode('map');
  }
  if (mapFrom === 'people') return setViewMode('people');
  const { mapScope } = libraryView;
  setViewMode(mapScope === 'folder' ? 'folders' : mapScope === 'collection' ? 'collections' : 'grid');
}

export function setMapScope(kind) {
  const before = viewKind();
  libraryView.mapScope = kind;
  localStorage.setItem(MAP_SCOPE_KEY, kind);
  const after = viewKind();
  if (after !== before) switchFilterScope(before, after);
}

export function setMapPanel(open) {
  libraryView.mapPanel = Boolean(open);
  localStorage.setItem(MAP_PANEL_KEY, String(libraryView.mapPanel));
}

// The whole library's map, centred on one photo.
export function showOnMap(longitude, latitude) {
  libraryView.mapFocus = { longitude, latitude };
  setViewMode('map');
  setMapScope('');
}
