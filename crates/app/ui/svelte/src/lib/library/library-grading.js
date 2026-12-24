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

import { librarySetVariantGrading, saveCullRatings, showToast, t } from '../library-bridge.js';
import { logCullChoices } from './cull-assist.svelte.js';
import { publishGradedAssets } from './library-filter.svelte.js';
import { updateSelectedAssets } from './library-selection.svelte.js';
import { createGradingQueue } from './grading-queue.js';
import { echoStatus } from '../status-echo.js';

export const GRADING_SHORTCUTS = [
  ...[0, 1, 2, 3, 4, 5].map((value) => [`cull.rating${value}`, 'rating', value]),
  ...['Red', 'Yellow', 'Green', 'Blue'].map((name, index) => [`cull.color${name}`, 'color', index + 1]),
  ['cull.pick', 'flag', 1],
  ['cull.reject', 'flag', -1],
  ['cull.unflag', 'flag', 0],
];

export const GRADING_RATINGS = [0, 1, 2, 3, 4, 5];
export const GRADING_COLORS = [
  { value: 0, label: '', name: 'none', token: 'var(--text-muted)' },
  { value: 1, label: 'Red', name: 'red', token: 'var(--slider-swatch-red)' },
  { value: 2, label: 'Yellow', name: 'yellow', token: 'var(--accent-yellow)' },
  { value: 3, label: 'Green', name: 'green', token: 'var(--success)' },
  { value: 4, label: 'Blue', name: 'blue', token: 'var(--accent-blue)' },
  { value: 5, label: 'Purple', name: 'purple', token: 'var(--accent-purple)' },
];
export const GRADING_FLAGS = [
  { value: 1, name: 'pick' },
  { value: -1, name: 'reject' },
  { value: 0, name: 'unflag' },
];

export const RATING_OPS = [
  { key: 'gte', symbol: '≥', labelKey: 'catalog.ratingOpGte' },
  { key: 'eq', symbol: '=', labelKey: 'catalog.ratingOpEq' },
  { key: 'lte', symbol: '≤', labelKey: 'catalog.ratingOpLte' },
];

export function ratingOpOf(facets) {
  const min = facets?.rating_min;
  const max = facets?.rating_max;
  if (min != null && max != null && Number(min) === Number(max)) return 'eq';
  if (max != null && min == null) return 'lte';
  return 'gte';
}

export function ratingValueOf(facets) {
  const min = facets?.rating_min;
  const max = facets?.rating_max;
  if (min != null && max != null && Number(min) === Number(max)) return Number(min);
  if (max != null && min == null) return Number(max);
  if (min != null) return Number(min);
  return null;
}

export function nextRatingOp(op) {
  if (op === 'gte') return 'eq';
  if (op === 'eq') return 'lte';
  return 'gte';
}

export function ratingFacetsFor(op, stars) {
  if (stars == null || stars < 0) return { rating_min: null, rating_max: null };
  if (op === 'eq') return { rating_min: stars, rating_max: stars };
  if (op === 'lte') return { rating_min: null, rating_max: stars };
  return { rating_min: stars, rating_max: null };
}

export function ratingOpSymbol(op) {
  return op === 'eq' ? '=' : op === 'lte' ? '≤' : '≥';
}

export function ratingBadgeText(op, stars) {
  if (stars == null) return '';
  if (op === 'eq') return `=${stars}`;
  if (op === 'lte') return `≤${stars}`;
  return `${stars}+`;
}

export function formatRatingFilter(facets, tr) {
  const min = facets?.rating_min;
  const max = facets?.rating_max;
  if (min == null && max == null) return '';
  if (min != null && max != null) {
    if (Number(min) === Number(max)) return tr('catalog.quickRatingEq', { stars: min });
    return tr('catalog.quickRatingRange', { min, max });
  }
  if (max != null) return tr('catalog.quickRatingLte', { stars: max });
  return tr('catalog.quickRating', { stars: min });
}

export function matchesRatingFacet(rating, facets) {
  const value = Number(rating || 0);
  if (facets?.rating_min != null && value < Number(facets.rating_min)) return false;
  if (facets?.rating_max != null && value > Number(facets.rating_max)) return false;
  return true;
}

const colorByValue = new Map(GRADING_COLORS.map((color) => [color.value, color]));

export function colorToken(code) {
  return colorByValue.get(Number(code))?.token ?? 'var(--text-muted)';
}

export function gradingChange(kind, value) {
  return { kind, value: Number(value) };
}

export function applyGrading(asset, change) {
  if (change.kind === 'rating') {
    return { ...asset, rating: Math.max(0, Math.min(5, change.value)) || null };
  }
  if (change.kind === 'color') {
    return { ...asset, color_label: Math.max(0, Math.min(5, change.value)) || null };
  }
  if (change.kind === 'flag') {
    return {
      ...asset,
      pick: change.value === 1,
      reject: change.value === -1,
    };
  }
  return { ...asset };
}

export function commonGrading(assets) {
  const values = Array.isArray(assets) ? assets : [];
  if (!values.length) return { rating: null, color: null, flag: null };
  const first = values[0];
  const rating = values.every((asset) => Number(asset.rating || 0) === Number(first.rating || 0))
    ? Number(first.rating || 0)
    : null;
  const color = values.every(
    (asset) => Number(asset.color_label || 0) === Number(first.color_label || 0),
  )
    ? Number(first.color_label || 0)
    : null;
  const firstFlag = first.pick ? 1 : first.reject ? -1 : 0;
  const flag = values.every(
    (asset) => (asset.pick ? 1 : asset.reject ? -1 : 0) === firstFlag,
  )
    ? firstFlag
    : null;
  return { rating, color, flag };
}

/// Grading toggles: applying the value every target already carries clears
/// it (pressing 2 twice, or clicking the active flag). A mixed selection
/// takes the value first.
export function toggledGrading(assets, change) {
  if (!change.value) return change;
  return commonGrading(assets)[change.kind] === change.value ? { ...change, value: 0 } : change;
}

const GRADE_FIELDS = { rating: 'rating', color: 'color_label', flag: 'pick' };

/// Whether `asset` already carries the grade. An open photo outside the loaded
/// rows holds no grade to compare: it does not.
function carriesGrading(asset, change) {
  return asset[GRADE_FIELDS[change.kind]] !== undefined
    && commonGrading([asset])[change.kind] === change.value;
}

function gradingRequest(asset, change) {
  const request = {
    rawPath: asset.path,
    rating: 0,
    label: null,
    preserveRating: true,
    preserveLabel: true,
    pickStatus: null,
  };
  if (change.kind === 'rating') {
    request.rating = Math.max(0, Math.min(5, change.value));
    request.preserveRating = false;
  } else if (change.kind === 'color') {
    request.label = colorByValue.get(Math.max(0, Math.min(5, change.value)))?.label ?? '';
    request.preserveLabel = false;
  } else if (change.kind === 'flag') {
    request.pickStatus = Math.max(-1, Math.min(1, change.value));
  }
  return request;
}

function isCopy(asset) {
  return Boolean(asset?.variant_id) && asset.variant_kind && asset.variant_kind !== 'master';
}

// A copy has no file, so its grading never goes near the XMP: it is written on
// the variant row. The photo keeps the sidecar path it always had.
async function saveCopyGrading(copies, change) {
  const graded = copies.map((asset) => applyGrading(asset, change));
  for (const asset of graded) {
    await librarySetVariantGrading(
      asset.variant_id,
      asset.rating ?? 0,
      asset.pick ? 1 : asset.reject ? -1 : 0,
      asset.color_label ?? 0,
    );
  }
  return graded;
}

export async function saveAssetGrading(assets, change, { publish = true } = {}) {
  const unique = [];
  const settled = [];
  const seen = new Set();
  for (const asset of assets || []) {
    const key = asset?.variant_id || asset?.path;
    if (!asset?.path || !key || seen.has(key)) continue;
    seen.add(key);
    (carriesGrading(asset, change) ? settled : unique).push(asset);
  }
  // Nothing to write, but still a choice on what the cull proposed.
  logCullChoices(settled.filter((asset) => !isCopy(asset)));
  if (!unique.length) return { count: 0, assets: [] };
  const copies = unique.filter(isCopy);
  const photos = unique.filter((asset) => !isCopy(asset));
  const save = photos.length
    ? await saveCullRatings(photos.map((asset) => gradingRequest(asset, change)))
    : { saved: [], offline: 0, offlineFolders: [], unwritten: 0 };
  // Only what the backend saved takes the grade: the sidecar, or the catalog
  // while the sidecar is owed (drive not connected, read-only folder).
  const saved = new Set(save.saved);
  const gradedPhotos = photos
    .filter((asset) => saved.has(asset.path))
    .map((asset) => applyGrading(asset, change));
  const count = gradedPhotos.length;
  if (photos.length && !count && !copies.length) throw new Error(t('catalog.gradingSaveFailed'));
  if (count < photos.length) showToast(t('catalog.gradingSaveFailed'), 'error', { persistent: true });
  announceOffline(save);
  // Copies share the master's path, so only photos carry a cull proposal; the
  // log lives beside the photos, so a save that left a sidecar owed is not
  // logged.
  if (photos.length && count === photos.length && !save.offline && !save.unwritten) {
    logCullChoices(gradedPhotos);
  }
  const updated = [
    ...gradedPhotos,
    ...(copies.length ? await saveCopyGrading(copies, change) : []),
  ];
  if (publish) {
    updateSelectedAssets(updated);
    publishGradedAssets(updated);
  }
  const total = count + copies.length;
  if (total) announceGrading(change, total);
  return { count: total, assets: updated };
}

// Folders already told offline this session: culling there one photo at a
// time says it once; System status keeps the owed sidecars listed.
const offlineFolders = new Set();

function announceOffline(save) {
  const fresh = (save.offlineFolders || []).filter((folder) => !offlineFolders.has(folder));
  if (!fresh.length) return;
  for (const folder of fresh) offlineFolders.add(folder);
  showToast(t('catalog.gradingOffline', { count: save.offline }), 'warning');
}

// The footer status chip echoes a quick cull in the grade's own colour; the
// chip lives in another island, so this travels as a window event.
function announceGrading(change, count) {
  let label = '';
  let token = 'var(--text-muted)';
  if (change.kind === 'rating') {
    label = change.value ? t('statusbar.grade.rating', { count: change.value }) : t('statusbar.grade.ratingCleared');
    if (change.value) token = 'var(--primary)';
  } else if (change.kind === 'color') {
    const color = colorByValue.get(change.value);
    label = color?.value
      ? t('statusbar.grade.label', { color: t(`statusbar.grade.colors.${color.name}`) })
      : t('statusbar.grade.labelCleared');
    if (color?.value) token = color.token;
  } else if (change.kind === 'flag') {
    const name = GRADING_FLAGS.find((flag) => flag.value === change.value)?.name ?? 'unflag';
    label = t(`statusbar.grade.${name}`);
    token = name === 'pick' ? 'var(--success)' : name === 'reject' ? 'var(--error)' : token;
  }
  if (!label) return;
  echoStatus(count > 1 ? t('statusbar.grade.many', { label, count }) : label, token);
}

export const queueViewerGrading = createGradingQueue({
  keyOf: (asset) => isCopy(asset) ? asset.variant_id : asset.path,
  apply: applyGrading,
  save: (asset, change) => saveAssetGrading([asset], change, { publish: false }),
  publish: (asset) => {
    updateSelectedAssets([asset]);
    publishGradedAssets([asset]);
  },
});
