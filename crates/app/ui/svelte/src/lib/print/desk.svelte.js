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

// The print workspace: the photos on the table, the sheet they are set on, and
// every change as a step that can be undone.

import { basename, previewVariantId } from '../library-bridge.js';
import { normalizeCrop, normalizeSettings, planSheets, withLayout } from './sheet.js';

const STORAGE_KEY = 'redlnx.print.sheet.v1';
const MAX_STEPS = 200;
const SAME_GESTURE_MS = 900;

// What a job keeps of a photo: enough to show it, name it and find it again.
const KEPT = [
  'path', 'asset_id', 'variant_id', 'variant_kind', 'variant_label', 'kind',
  'capture_ts', 'width', 'height', 'orientation', 'rating', 'pick', 'reject',
];

function rememberedSettings() {
  try {
    const kept = JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null');
    if (kept) return normalizeSettings(kept);
  } catch (_) {}
  return withLayout(normalizeSettings({}), 'border');
}

const itemKey = (asset) => `${asset.asset_id ?? asset.path}:${previewVariantId(asset) ?? ''}`;
const newItem = (asset) => ({
  key: itemKey(asset),
  asset: Object.fromEntries(KEPT.map((field) => [field, asset[field] ?? null])),
  on: true,
  fill: null,
  crop: normalizeCrop(),
});

const byCapture = (one, other) =>
  String(one.capture_ts ?? '').localeCompare(String(other.capture_ts ?? '')) || one.path.localeCompare(other.path);

class PrintDesk {
  open = $state(false);
  /// { settings, items, copies }, replaced whole at every step.
  doc = $state.raw({ settings: null, items: [], copies: 1 });
  /// The selected cell, by its id in the plan.
  cell = $state(null);
  /// Which photos lie on the table: 'selected', 'view' or 'picked'.
  source = $state('selected');
  /// The saved job this one was opened from.
  job = $state.raw(null);
  /// Live workspace soft-proof preview toggle and paper-white simulation.
  softProof = $state(false);
  paperWhite = $state(false);
  past = $state.raw([]);
  future = $state.raw([]);
  selection = [];
  wholeView = $state.raw(null);

  settings = $derived(this.doc.settings);
  printed = $derived(this.doc.items.filter((item) => item.on));
  plan = $derived(
    this.settings ? planSheets(this.settings, this.printed, this.doc.copies) : { count: 0, cellsOf: () => [] },
  );
}

export const desk = new PrintDesk();

let gesture = { name: '', at: 0 };

/// One step: `change` gives what replaces parts of the document. Steps of one
/// `name` in a row (a slider moving, a photo dragged) are undone together.
export function step(change, name = '') {
  const next = { ...desk.doc, ...change(desk.doc) };
  const now = performance.now();
  if (!name || name !== gesture.name || now - gesture.at > SAME_GESTURE_MS) {
    desk.past = [...desk.past.slice(1 - MAX_STEPS), desk.doc];
  }
  gesture = { name, at: now };
  desk.future = [];
  desk.doc = next;
}

export function endGesture() {
  gesture = { name: '', at: 0 };
}

export function undo() {
  if (!desk.past.length) return;
  desk.future = [desk.doc, ...desk.future];
  desk.doc = desk.past.at(-1);
  desk.past = desk.past.slice(0, -1);
  endGesture();
}

export function redo() {
  if (!desk.future.length) return;
  desk.past = [...desk.past, desk.doc];
  [desk.doc] = desk.future;
  desk.future = desk.future.slice(1);
  endGesture();
}

// The empty places of a free page take the photos not on one yet, in order. A
// place emptied by hand ('') stays empty.
function filled(settings, items) {
  if (settings.kind !== 'free') return settings;
  const known = new Set(items.map((item) => item.key));
  const taken = (cell) => cell.photo === '' || known.has(cell.photo);
  if (settings.cells.every(taken)) return settings;
  const used = new Set(settings.cells.map((cell) => cell.photo));
  const waiting = items.filter((item) => item.on && !used.has(item.key));
  return {
    ...settings,
    cells: settings.cells.map((cell) => (taken(cell) ? cell : { ...cell, photo: waiting.shift()?.key ?? null })),
  };
}

export const changeSettings = (change, name) =>
  step(({ settings, items }) => ({ settings: filled(change(settings), items) }), name);

/// Parts of the settings, made valid: `set({ page: { numbers: true } })`.
export const set = (patch, name) =>
  changeSettings((settings) => {
    const merged = { ...settings };
    for (const [part, value] of Object.entries(patch)) {
      const inside = value && typeof value === 'object' && !Array.isArray(value);
      merged[part] = inside ? { ...settings[part], ...value } : value;
    }
    return normalizeSettings(merged);
  }, name);

export function chooseLayout(id) {
  desk.cell = null;
  changeSettings((settings) => withLayout(settings, id));
}

export const changeItem = (key, change, name) =>
  step(({ items }) => ({ items: items.map((item) => (item.key === key ? { ...item, ...change(item) } : item)) }), name);

/// The places of a package or of a free page.
export const changePlaces = (change, name) =>
  changeSettings((settings) => normalizeSettings({ ...settings, layout: '', cells: change(settings.cells) }), name);

/// The crop of the photo in `cell`, a cell of the plan. On a free page it
/// belongs to the place: two of them can show different parts of one photo.
export function changeCrop(cell, change, name) {
  if (desk.settings.kind === 'free') {
    changePlaces((places) => places.map((place) => (place.id === cell.id ? { ...place, ...change(place) } : place)), name);
  } else if (cell.item) {
    changeItem(cell.item.key, change, name);
  }
}

/// Puts the photo `key` where `target` is, the others making room.
export function movePhoto(key, target) {
  if (key === target) return;
  step(({ items }) => {
    const from = items.findIndex((item) => item.key === key);
    const to = items.findIndex((item) => item.key === target);
    if (from < 0 || to < 0) return {};
    return { items: items.toSpliced(from, 1).toSpliced(to, 0, items[from]) };
  });
}

export const setPrinted = (keys, on) =>
  step(({ items, settings }) => {
    const wanted = new Set(keys);
    const next = items.map((item) => (wanted.has(item.key) ? { ...item, on } : item));
    const cells = settings.cells.map((cell) => (!on && wanted.has(cell.photo) ? { ...cell, photo: '' } : cell));
    return { items: next, settings: filled({ ...settings, cells }, next) };
  });

function lay(assets, keep = []) {
  const known = new Map(keep.map((item) => [item.key, item]));
  const items = new Map();
  for (const asset of assets) {
    const key = itemKey(asset);
    items.set(key, known.get(key) ?? newItem(asset));
  }
  return [...items.values()];
}

/// Opens the workspace on `assets`. `view` gives every photo of the view they
/// were chosen in, when there is one.
export function openPrint(assets, view = null) {
  const photos = assets.filter((asset) => asset?.path).sort(byCapture);
  if (!photos.length) return;
  // The same photos again: the job goes on from where it was closed.
  if (desk.past.length && photos.map(itemKey).join('\n') === desk.selection.map(itemKey).join('\n')) {
    desk.wholeView = view;
    desk.open = true;
    return;
  }
  const settings = rememberedSettings();
  const items = lay(photos);
  // Places kept from the last job hold photos that are not here.
  const cells = settings.cells.map((cell) => ({ ...cell, photo: null, crop: normalizeCrop(), fill: null }));
  desk.doc = { settings: filled({ ...settings, cells }, items), items, copies: 1 };
  desk.past = [];
  desk.future = [];
  desk.cell = null;
  desk.job = null;
  desk.source = 'selected';
  desk.selection = photos;
  desk.wholeView = view;
  endGesture();
  desk.open = true;
}

/// Lays other photos on the table: what was selected, the whole view, or the
/// picked ones of the view. A photo already there keeps its crop.
export async function chooseSource(source) {
  const assets = source === 'selected' ? desk.selection : await desk.wholeView();
  const photos = (source === 'picked' ? assets.filter((asset) => asset.pick) : [...assets]).sort(byCapture);
  desk.source = source;
  desk.cell = null;
  step(({ items, settings }) => {
    const next = lay(photos, items);
    return { items: next, settings: filled(settings, next) };
  });
}

export function rememberSettings(settings) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch (_) {}
}

export function closePrint() {
  if (desk.settings) rememberSettings(desk.settings);
  desk.open = false;
}

export function setCopies(copies) {
  const next = Math.min(99, Math.max(1, Math.round(Number(copies) || 1)));
  step(() => ({ copies: next }), 'copies');
}

export function addPhotos(assets) {
  const incoming = (assets || []).filter((asset) => asset?.path);
  if (!incoming.length) return;
  step(({ items, settings }) => {
    const existing = new Map(items.map((item) => [item.key, item]));
    for (const asset of incoming) {
      const key = itemKey(asset);
      if (!existing.has(key)) existing.set(key, newItem(asset));
    }
    const next = [...existing.values()];
    return { items: next, settings: filled(settings, next) };
  });
}

export function applySavedLayout(layout) {
  if (!layout?.settings) return;
  desk.cell = null;
  step(({ items }) => {
    const base = normalizeSettings({ ...layout.settings, layout: `saved:${layout.id}` });
    const cells = base.cells.map((cell) => ({ ...cell, photo: null, crop: normalizeCrop(), fill: null }));
    return { settings: filled({ ...base, cells }, items) };
  });
}

export function openSavedJob(saved) {
  if (!saved?.doc) return;
  const rawSettings = normalizeSettings(saved.doc.settings ?? {});
  const rawItems = Array.isArray(saved.doc.items)
    ? saved.doc.items
        .filter((item) => item?.asset?.path)
        .map((item) => ({
          key: item.key || itemKey(item.asset),
          asset: Object.fromEntries(KEPT.map((field) => [field, item.asset[field] ?? null])),
          on: item.on !== false,
          fill: typeof item.fill === 'boolean' ? item.fill : null,
          crop: normalizeCrop(item.crop),
        }))
    : [];
  const copies = Math.min(99, Math.max(1, Math.round(Number(saved.doc.copies) || 1)));
  desk.cell = null;
  desk.job = { id: saved.id, name: saved.name };
  step(() => ({ settings: filled(rawSettings, rawItems), items: rawItems, copies }));
}

const CAPTION_TEMPLATES_KEY = 'redlnx.print.captionTemplates.v1';

export function loadCaptionTemplates() {
  try {
    const parsed = JSON.parse(localStorage.getItem(CAPTION_TEMPLATES_KEY) || '[]');
    return Array.isArray(parsed) ? parsed.filter((t) => t?.name && typeof t.template === 'string') : [];
  } catch (_) {
    return [];
  }
}

export function saveCaptionTemplates(list) {
  try {
    localStorage.setItem(CAPTION_TEMPLATES_KEY, JSON.stringify(list));
  } catch (_) {}
}

export function photoName(asset) {
  const copy = previewVariantId(asset) && asset.variant_label ? ` ${asset.variant_label}` : '';
  return `${basename(asset.path)}${copy}`;
}
