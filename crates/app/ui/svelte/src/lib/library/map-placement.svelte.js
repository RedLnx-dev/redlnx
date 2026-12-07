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

// "Set location…" queues photos, a folder or a collection; the map panel lists
// those without a location. A placement (`source`) takes its point from a
// drop, right-click or pick click; the map previews and applies it.
import { navigateTo } from '../shell-bridge.js';
import { libraryView, setMapScope, setViewMode } from './library-view.svelte.js';
import { scopeAssets } from './scope-actions.js';

export const MAP_DROP_KEY = 'map';
const SCOPE_FACETS = { folder: 'folder', collection: 'collection_id' };

// `queue`: { label, kind, key } (folder/collection) or { label, assets }.
// `source`: { label, assets: () => Promise<asset[]> } plus resolved `ids`.
// `drop`: client point, not yet coordinates. A new placement moves a waiting
// pin to `staged` ({ source, point, overwrite }); Place writes them all.
export const mapPlacement = $state({
  queue: null, source: null, point: null, drop: null, stage: false, overwrite: false, staged: [],
  revision: 0, queueRevision: 0,
});

// Photos picked one by one go where they are put, a location they already
// have included (`replace`); a folder or collection keeps its located ones.
export const photosSource = (assets, label) => ({ label, replace: true, assets: async () => assets });

export const scopeSource = (kind, keys, label) => ({
  label,
  assets: async () => (await Promise.all(keys.map((key) => scopeAssets(kind, key)))).flat(),
});

export const queueSource = (queue) =>
  queue.assets ? photosSource(queue.assets, queue.label) : scopeSource(queue.kind, [queue.key], queue.label);

/// The search facets of a queued folder or collection, its located photos left out.
export const queueFacets = (queue) => ({ [SCOPE_FACETS[queue.kind]]: queue.key, located: false });

function openMap() {
  if (libraryView.mode === 'map') return;
  // The whole library's photos are the landmarks to place new ones by.
  setViewMode('map');
  setMapScope('');
  navigateTo('catalog');
}

export function startPlacement(source, { drop = null, point = null, stage = false } = {}) {
  if (mapPlacement.stage && mapPlacement.source && mapPlacement.point) {
    const { source: waiting, point: at, overwrite } = mapPlacement;
    mapPlacement.staged = [...mapPlacement.staged, { source: waiting, point: at, overwrite }];
  }
  mapPlacement.source = source;
  mapPlacement.drop = drop;
  mapPlacement.point = point;
  mapPlacement.stage = stage;
  mapPlacement.overwrite = Boolean(source.replace);
  mapPlacement.revision += 1;
  openMap();
}

export function endPlacement() {
  mapPlacement.source = null;
  mapPlacement.drop = null;
  mapPlacement.point = null;
  mapPlacement.stage = false;
  mapPlacement.staged = [];
}

export function queuePlacement(queue) {
  endPlacement();
  mapPlacement.queue = queue;
  mapPlacement.queueRevision += 1;
  openMap();
}

export const queueScope = (kind, key, label) => queuePlacement({ label, kind, key });
export const queuePhotos = (assets, label) => queuePlacement({ label, assets });

export function closeQueue() {
  mapPlacement.queue = null;
}
