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

// Develop tray marks, keyed by asset_id, with the library grid's mechanics
// (lib/library/library-selection.svelte.js). Kept apart from the library
// selection, which doubles as the tray's list: this map only marks, never
// decides what is shown.

import { selectionRange } from './tray-range.js';

// Raw: changes replace the marks wholesale and select-all marks a whole scope,
// which a deep proxy would wrap row by row.
let marks = $state.raw({});
let anchor = '';

function keyOf(asset) {
  const id = asset?.variant_id ?? asset?.asset_id;
  return id === null || id === undefined ? '' : String(id);
}

export function isTraySelected(asset) {
  const key = keyOf(asset);
  return Boolean(key) && key in marks;
}

export function traySelectionCount() {
  return Object.keys(marks).length;
}

export function traySelectionAssets() {
  return Object.values(marks);
}

export function updateTrayAssets(updated) {
  const assets = { ...marks };
  let changed = false;
  for (const asset of updated) {
    const key = keyOf(asset);
    if (!(key in assets)) continue;
    assets[key] = { ...assets[key], ...asset };
    changed = true;
  }
  if (changed) marks = assets;
}

export function clearTraySelection() {
  marks = {};
  anchor = '';
}

/// The marks as they stand, for `restoreTraySelection` to put back. Every
/// change replaces the marks wholesale, so holding the reference is a copy.
export function traySelectionSnapshot() {
  return { assets: marks, anchor };
}

export function restoreTraySelection(snapshot) {
  marks = snapshot.assets;
  anchor = snapshot.anchor;
}

/// The anchor a later shift-click extends from. Set by every click, whatever
/// the modifier, so the range is always measured from the last photo touched.
export function setTrayAnchor(asset) {
  anchor = keyOf(asset);
}

/// With nothing marked yet, the photo open in Develop is marked along with the
/// clicked one: ctrl-clicking a second frame means "this one too".
export function toggleTraySelected(asset, currentAsset = null) {
  const key = keyOf(asset);
  if (!key) return;
  const assets = { ...marks };
  const current = keyOf(currentAsset);
  if (!traySelectionCount() && current && current !== key) assets[current] = { ...currentAsset };
  if (key in assets) delete assets[key];
  else assets[key] = { ...asset };
  marks = assets;
  anchor = key;
}

/// Add every item between the anchor and `asset` (inclusive) to the selection.
/// Extends, never removes. Without an anchor in `list`, selects the clicked
/// item alone.
export function extendTraySelection(list, asset, currentAsset = null) {
  const key = keyOf(asset);
  if (!key) return;
  const items = Array.isArray(list) ? list : [];
  const byKey = new Map(items.map((item) => [keyOf(item), item]));
  // With no explicit anchor, Shift starts at the photo open in Develop.
  // Keep that anchor for subsequent extensions in either direction.
  if ((!traySelectionCount() && currentAsset) || !byKey.has(anchor)) {
    anchor = keyOf(currentAsset) || key;
  }
  const range = selectionRange([...byKey.keys()], anchor, key);
  const assets = { ...marks };
  if (!range.length) assets[key] = { ...asset };
  for (const itemKey of range) {
    const item = byKey.get(itemKey) ?? asset;
    assets[itemKey] = { ...item };
  }
  marks = assets;
}

/// Replace the selection with `list` (set, not toggles, so marked items stay).
export function selectTrayAssets(list) {
  const assets = {};
  for (const item of Array.isArray(list) ? list : []) {
    const key = keyOf(item);
    if (key) assets[key] = { ...item };
  }
  marks = assets;
}

/// Drop entries missing from `list`, so batch actions never target a previous
/// scope.
export function pruneTraySelection(list) {
  const live = new Set((Array.isArray(list) ? list : []).map(keyOf));
  const assets = {};
  for (const [key, asset] of Object.entries(marks)) {
    if (live.has(key)) assets[key] = asset;
  }
  if (Object.keys(assets).length !== Object.keys(marks).length) {
    marks = assets;
  }
  if (!live.has(anchor)) anchor = '';
}
