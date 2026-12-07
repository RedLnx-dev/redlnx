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

import { resetLibraryQuery } from './library-filter.svelte.js';
import { libraryView, setMapScope, setViewMode, viewKind } from './library-view.svelte.js';
import { DEFAULT_PHOTO_SORT, photoSortParam, photoSortSeed } from './photo-sort.js';
import { recordCollectionVisit } from '../store-bridge.js';

const LOCATION_KEYS = {
  folder: 'redlnx.library.browser.folder',
  collection: 'redlnx.library.browser.collection',
  person: 'redlnx.library.browser.person',
};
const SORT_KEYS = {
  folder: 'redlnx.library.browser.folderSort',
  collection: 'redlnx.library.browser.collectionSort',
};
// The photo order of each view; the whole-library key predates the split.
const PHOTO_SORT_KEYS = {
  grid: 'redlnx.library.browser.photoSort',
  folder: 'redlnx.library.browser.folderPhotoSort',
  collection: 'redlnx.library.browser.collectionPhotoSort',
  person: 'redlnx.library.browser.personPhotoSort',
};
const SORT_FIELDS = {
  folder: new Set(['name', 'count', 'date']),
  collection: new Set(['name', 'count', 'date']),
  photo: new Set(['relevance', 'date', 'name', 'rating', 'random']),
};
const SORT_DEFAULTS = {
  folder: { key: 'name', dir: 'asc' },
  collection: { key: 'name', dir: 'asc' },
  photo: DEFAULT_PHOTO_SORT,
};
const NESTED_KEY = 'redlnx.library.browser.includeNested';
const ZOOM_KEY = 'redlnx.library.browser.zoom';
const BROWSER_ZOOM_LEVELS = [140, 180, 235, 300, 380];
const DEFAULT_BROWSER_ZOOM = 3;
// Below this the cards stop reading (titles clip, the strip crowds the
// cover): the browser zooms in from here, not out past it.
const MIN_BROWSER_ZOOM = 2;
export const BROWSER_ZOOM_RANGE = [MIN_BROWSER_ZOOM, BROWSER_ZOOM_LEVELS.length - 1];

function readValue(key) {
  try {
    return localStorage.getItem(key) || null;
  } catch {
    return null;
  }
}

function storeValue(key, value) {
  try {
    if (value == null) localStorage.removeItem(key);
    else localStorage.setItem(key, String(value));
  } catch {
    return;
  }
}

function readSort(kind, storageKey = SORT_KEYS[kind]) {
  try {
    const value = JSON.parse(readValue(storageKey) || 'null');
    if (SORT_FIELDS[kind]?.has(value?.key)) {
      return { key: value.key, dir: value.dir === 'desc' ? 'desc' : 'asc' };
    }
  } catch {
    return { ...SORT_DEFAULTS[kind] };
  }
  return { ...SORT_DEFAULTS[kind] };
}

function readZoom() {
  const value = Number.parseInt(readValue(ZOOM_KEY) || '', 10);
  return Number.isInteger(value)
    ? Math.min(Math.max(value, MIN_BROWSER_ZOOM), BROWSER_ZOOM_LEVELS.length - 1)
    : DEFAULT_BROWSER_ZOOM;
}

export const libraryBrowser = $state({
  folderPath: readValue(LOCATION_KEYS.folder),
  collectionId: readValue(LOCATION_KEYS.collection),
  personId: readValue(LOCATION_KEYS.person),
  folderSort: readSort('folder'),
  collectionSort: readSort('collection'),
  photoSorts: Object.fromEntries(
    Object.entries(PHOTO_SORT_KEYS).map(([kind, key]) => [kind, readSort('photo', key)]),
  ),
  photoSeed: photoSortSeed(),
  includeNested: readValue(NESTED_KEY) === 'true',
  photoCount: 0,
  selectAllEnabled: false,
  zoomIndex: readZoom(),
});

export function setBrowserLocation(kind, key) {
  if (kind === 'folder') libraryBrowser.folderPath = key || null;
  else if (kind === 'collection') {
    libraryBrowser.collectionId = key || null;
    if (key) recordCollectionVisit(key);
  } else if (kind === 'person') libraryBrowser.personId = key || null;
  else return;
  storeValue(LOCATION_KEYS[kind], key || null);
  resetLibraryQuery();
  if (kind === 'person') setViewMode('people');
  else if (libraryView.mode === 'map') setMapScope(kind);
  else setViewMode(kind === 'folder' ? 'folders' : 'collections');
}

// A photo the browser at `kind`/`key` should scroll to once; `revision` makes a
// repeated request for the same photo a new one.
export const libraryReveal = $state({ kind: '', key: '', path: '', revision: 0 });

export function requestLibraryReveal(kind, key, path) {
  Object.assign(libraryReveal, { kind, key: String(key), path, revision: libraryReveal.revision + 1 });
}

export function setBrowserRoot(kind) {
  setBrowserLocation(kind, null);
}

export function replaceBrowserFolderPath(path) {
  libraryBrowser.folderPath = path || null;
  storeValue(LOCATION_KEYS.folder, path || null);
}

export function photoSortOf(kind = viewKind()) {
  return libraryBrowser.photoSorts[kind] || libraryBrowser.photoSorts.grid;
}

export function setBrowserSort(kind, sort, photoKind = viewKind()) {
  const value = { key: sort.key, dir: sort.dir === 'desc' ? 'desc' : 'asc' };
  if (kind === 'folder') libraryBrowser.folderSort = value;
  else if (kind === 'collection') libraryBrowser.collectionSort = value;
  else if (kind === 'photo') {
    const view = PHOTO_SORT_KEYS[photoKind] ? photoKind : 'grid';
    if (value.key === 'random' && photoSortOf(view).key === 'random') {
      libraryBrowser.photoSeed = photoSortSeed();
    }
    libraryBrowser.photoSorts[view] = value;
    storeValue(PHOTO_SORT_KEYS[view], value.key === 'random' ? null : JSON.stringify(value));
    return;
  } else return;
  storeValue(SORT_KEYS[kind], JSON.stringify(value));
}

export function photoSortQuery(kind) {
  return photoSortParam(photoSortOf(kind), libraryBrowser.photoSeed);
}

export function setBrowsePhotoCount(count) {
  libraryBrowser.photoCount = Number(count) || 0;
}

export function setBrowseSelectAllEnabled(enabled) {
  libraryBrowser.selectAllEnabled = Boolean(enabled);
}

export function browserZoomClass() {
  return `browser-zoom-${libraryBrowser.zoomIndex}`;
}

export function canBrowserZoom(delta) {
  const next = libraryBrowser.zoomIndex + delta;
  return next >= MIN_BROWSER_ZOOM && next < BROWSER_ZOOM_LEVELS.length;
}

export function zoomBrowserBy(delta) {
  if (!canBrowserZoom(delta)) return;
  libraryBrowser.zoomIndex += delta;
  storeValue(ZOOM_KEY, libraryBrowser.zoomIndex);
}

export function setIncludeNested(enabled) {
  libraryBrowser.includeNested = Boolean(enabled);
  storeValue(NESTED_KEY, libraryBrowser.includeNested);
}
