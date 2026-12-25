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

import { invalidateFolderSummary } from '../library-bridge.js';

export const libraryFilter = $state({
  kind: null,
  facets: null,
  quick: {},
  text: '',
  label: '',
  smartId: null,
  parsed: null,
  revision: 0,
  dataRevision: 0,
  timelineRevision: 0,
  browseRevision: 0,
  reloadRevision: 0,
  timelineMutation: null,
  browseMutation: null,
});
const timelineMutationSubscribers = new Set();
const browseMutationSubscribers = new Set();

function publishMutation(subscribers, payload) {
  for (const run of subscribers) {
    try {
      run(payload);
    } catch {
      void 0;
    }
  }
}

export function subscribeLibraryTimelineMutations(run) {
  timelineMutationSubscribers.add(run);
  return () => timelineMutationSubscribers.delete(run);
}

export function subscribeLibraryBrowseMutations(run) {
  browseMutationSubscribers.add(run);
  return () => browseMutationSubscribers.delete(run);
}

export function mergedFacets() {
  const base = { ...(libraryFilter.facets || {}) };
  const quick = libraryFilter.quick || {};
  if (quick.rating_min !== undefined || quick.rating_max !== undefined) {
    delete base.rating_min;
    delete base.rating_max;
  }
  const merged = { ...base, ...quick };
  return Object.keys(merged).length ? merged : null;
}

export function hasActiveQuery() {
  return Boolean(libraryFilter.text.trim() || mergedFacets() || libraryFilter.smartId);
}

// A new search text keeps the filters, and the place, it runs in.
export function applySearchText(text) {
  libraryFilter.kind = 'query';
  libraryFilter.text = text;
  libraryFilter.smartId = null;
  libraryFilter.parsed = null;
  libraryFilter.revision += 1;
}

export function applyFacetFilter(facets, label) {
  libraryFilter.kind = 'query';
  libraryFilter.facets = facets;
  libraryFilter.text = '';
  libraryFilter.quick = {};
  libraryFilter.label = label;
  libraryFilter.smartId = null;
  libraryFilter.parsed = null;
  libraryFilter.revision += 1;
}

export function applyComposedFilter(text, facets, label = '', { keepQuick = false } = {}) {
  libraryFilter.kind = 'query';
  libraryFilter.text = text;
  libraryFilter.facets = facets;
  if (!keepQuick) libraryFilter.quick = {};
  libraryFilter.label = label;
  libraryFilter.smartId = null;
  libraryFilter.parsed = null;
  libraryFilter.revision += 1;
}

export function toggleQuickFacet(field, value) {
  const quick = { ...libraryFilter.quick };
  if (quick[field] === value) delete quick[field];
  else quick[field] = value;
  libraryFilter.quick = quick;
  libraryFilter.kind = 'query';
  libraryFilter.smartId = null;
  libraryFilter.parsed = null;
  libraryFilter.revision += 1;
}

export function setQuickRating(op, stars) {
  const quick = { ...libraryFilter.quick };
  delete quick.rating_min;
  delete quick.rating_max;
  if (stars != null) {
    if (op === 'eq') {
      quick.rating_min = stars;
      quick.rating_max = stars;
    } else if (op === 'lte') {
      quick.rating_max = stars;
    } else {
      quick.rating_min = stars;
    }
  }
  libraryFilter.quick = quick;
  libraryFilter.kind = 'query';
  libraryFilter.smartId = null;
  libraryFilter.parsed = null;
  libraryFilter.revision += 1;
}

export function clearLibraryFilter() {
  libraryFilter.kind = null;
  libraryFilter.facets = null;
  libraryFilter.quick = {};
  libraryFilter.text = '';
  libraryFilter.smartId = null;
  libraryFilter.label = '';
  libraryFilter.parsed = null;
}

export function resetLibraryQuery() {
  clearLibraryFilter();
  libraryFilter.revision += 1;
}

// Each photo view (whole library, folder, collection) keeps its own query:
// leaving a view parks its filter and returning restores it.
const FILTER_FIELDS = ['kind', 'facets', 'quick', 'text', 'label', 'smartId', 'parsed'];
const parkedFilters = {};

export function switchFilterScope(from, to) {
  parkedFilters[from] = Object.fromEntries(
    FILTER_FIELDS.map((field) => [field, $state.snapshot(libraryFilter[field])]),
  );
  clearLibraryFilter();
  if (parkedFilters[to]) Object.assign(libraryFilter, parkedFilters[to]);
  libraryFilter.revision += 1;
}

const DATA_CHANGED = 'redlnx:library-data-changed';
const LIVE_CHANGED = 'redlnx:library-live-changed';

/// `folders: false` for a change no folder count or flag can see (a
/// collection, a rating): the cached folder scan stands.
export function bumpLibraryData({ folders = true } = {}) {
  window.dispatchEvent(new CustomEvent(DATA_CHANGED, { detail: { folders } }));
}

export function onLibraryDataChanged(listener) {
  window.addEventListener(DATA_CHANGED, listener);
  return () => window.removeEventListener(DATA_CHANGED, listener);
}

// The photo views' scope changed (the active workspace): they reload. Folder
// counts and the collection tree do not depend on it.
export function bumpLibraryScope() {
  libraryFilter.dataRevision += 1;
  libraryFilter.reloadRevision += 1;
}

export function bumpLibraryLive() {
  window.dispatchEvent(new CustomEvent(LIVE_CHANGED));
}

export function applyLibraryTimelineMutation(payload) {
  libraryFilter.timelineMutation = payload;
  libraryFilter.timelineRevision += 1;
  publishMutation(timelineMutationSubscribers, payload);
}

export function applyLibraryBrowseMutation(payload) {
  // Only a change that brings or takes files (file ops, imports) names
  // folders or the timeline; collections, keywords and GPS leave every
  // folder count as it was, and the cached scan stands.
  if (payload?.folderPaths?.length || payload?.timeline) invalidateFolderSummary();
  libraryFilter.browseMutation = payload;
  libraryFilter.browseRevision += 1;
  publishMutation(browseMutationSubscribers, payload);
}

window.addEventListener(DATA_CHANGED, (event) => {
  if (event.detail?.folders !== false) invalidateFolderSummary();
  libraryFilter.browseMutation = null;
  libraryFilter.browseRevision += 1;
  libraryFilter.dataRevision += 1;
  libraryFilter.reloadRevision += 1;
  publishMutation(browseMutationSubscribers, null);
});

window.addEventListener(LIVE_CHANGED, () => {
  invalidateFolderSummary();
  libraryFilter.timelineMutation = null;
  libraryFilter.timelineRevision += 1;
  publishMutation(timelineMutationSubscribers, null);
});

export const gradedAssets = $state({ revision: 0, byId: {} });
const gradingSubscribers = new Set();

export function subscribeGradedAssets(run) {
  gradingSubscribers.add(run);
  return () => gradingSubscribers.delete(run);
}

// A photo can be several rows (its variants), each graded on its own, so the
// key is the row and only these fields travel.
export function gradingOf(asset) {
  return {
    rating: asset.rating,
    pick: asset.pick,
    reject: asset.reject,
    color_label: asset.color_label,
  };
}

export function publishGradedAssets(assets) {
  const byId = {};
  for (const asset of assets || []) byId[String(asset.variant_id || asset.asset_id)] = asset;
  if (!Object.keys(byId).length) return;
  gradedAssets.byId = byId;
  gradedAssets.revision += 1;
  publishMutation(gradingSubscribers, Object.values(byId));
}
