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

// Quick filters for the develop photo tray.
//
// Separate from the library filter (lib/library/library-filter.svelte.js), so
// narrowing the tray does not rewrite the gallery behind it.
//
// For a paged scope the filter goes into the catalog query, covering the whole
// scope. The predicate serves the selection scope, which has no query, and
// photos re-graded while a filter is on.

import { matchesRatingFacet, ratingFacetsFor } from './library/library-grading.js';

const FIELDS = ['pick', 'reject', 'rating_min', 'rating_max', 'color_label'];

// `enabled` is the master switch, separate from the chips, so switching off
// keeps the chosen flags and stars. Off on open.
export const trayFilter = $state({ quick: {}, enabled: false, revision: 0 });

export function trayFilterSet() {
  return FIELDS.some((field) => trayFilter.quick[field] !== undefined);
}

export function trayFilterActive() {
  return trayFilter.enabled && trayFilterSet();
}

export function setTrayFilterEnabled(on) {
  const next = Boolean(on);
  if (trayFilter.enabled === next) return;
  trayFilter.enabled = next;
  if (trayFilterSet()) trayFilter.revision += 1;
}

export function toggleTrayFilter(field, value) {
  if (!FIELDS.includes(field)) return;
  trayFilter.enabled = true;
  const quick = { ...trayFilter.quick };
  if (quick[field] === value) delete quick[field];
  else quick[field] = value;
  // Pick and reject are exclusive: a photo is never both, so holding the two
  // together can only ever produce an empty strip.
  if (field === 'pick' && quick.pick !== undefined) delete quick.reject;
  if (field === 'reject' && quick.reject !== undefined) delete quick.pick;
  trayFilter.quick = quick;
  trayFilter.revision += 1;
}

export function setTrayRating(op, stars) {
  trayFilter.enabled = true;
  const quick = { ...trayFilter.quick };
  delete quick.rating_min;
  delete quick.rating_max;
  const bounds = ratingFacetsFor(op, stars);
  if (bounds.rating_min != null) quick.rating_min = bounds.rating_min;
  if (bounds.rating_max != null) quick.rating_max = bounds.rating_max;
  trayFilter.quick = quick;
  trayFilter.revision += 1;
}

export function resetTrayFilter() {
  if (!trayFilterSet()) return;
  trayFilter.quick = {};
  trayFilter.revision += 1;
}

export function trayFilterFacets() {
  if (!trayFilter.enabled) return {};
  const quick = trayFilter.quick;
  const facets = {};
  if (quick.pick === true) facets.pick = true;
  if (quick.reject === true) facets.reject = true;
  if (quick.rating_min !== undefined) facets.rating_min = Number(quick.rating_min);
  if (quick.rating_max !== undefined) facets.rating_max = Number(quick.rating_max);
  if (quick.color_label) facets.color_label = Number(quick.color_label);
  return facets;
}

export function matchesTrayFilter(asset) {
  if (!trayFilter.enabled) return true;
  const quick = trayFilter.quick;
  if (quick.pick === true && !asset?.pick) return false;
  if (quick.reject === true && !asset?.reject) return false;
  if (!matchesRatingFacet(asset?.rating, quick)) return false;
  if (quick.color_label && Number(asset?.color_label || 0) !== Number(quick.color_label)) {
    return false;
  }
  return true;
}
