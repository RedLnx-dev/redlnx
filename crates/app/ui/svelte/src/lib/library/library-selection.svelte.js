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

import {
  librarySelectionSource,
  librarySelectionStore,
} from '../library-selection-bridge.js';
import { selectionRange } from '../tray-range.js';

function snapshotOf(assets) {
  const rows = Object.values(assets);
  return {
    assets,
    count: rows.length,
    photoIds: Object.freeze([...new Set(rows.map((asset) => String(asset.asset_id)))]),
  };
}

// The source replaces snapshots; deep proxies would wrap every selected row
// just to enumerate it when a drag begins.
let snapshot = $state.raw(snapshotOf({}));
export const librarySelection = { get assets() { return snapshot.assets; } };
export const selectionAnchor = $state({ key: '' });

librarySelectionStore.subscribe((value) => {
  if (value.assets !== snapshot.assets) snapshot = snapshotOf(value.assets);
});

export function selectionCount() {
  return snapshot.count;
}

export function selectionPhotoCount() {
  return snapshot.photoIds.length;
}

// Selection is keyed by row, but its consumers move files and edit collection
// membership: those speak PHOTOS, and several selected copies are one photo.
export function selectionList() {
  return [...snapshot.photoIds];
}

export function selectionDragIds() {
  return snapshot.photoIds;
}

export function isSelected(key) {
  return String(key) in librarySelection.assets;
}

// The row, not the photo: a copy is selected, marked, exported and dragged on
// its own, and keying by asset would tie it to the original.
export function selectionKeyOf(asset) {
  const id = asset?.variant_id ?? asset?.asset_id;
  return id === null || id === undefined ? '' : String(id);
}

const keyOf = selectionKeyOf;

export function toggleSelected(asset) {
  setSelectionAnchor(asset);
  librarySelectionSource.toggleAsset(asset);
}

export function setSelectionAnchor(asset) {
  selectionAnchor.key = keyOf(asset);
}

export function extendSelection(list, asset) {
  const items = Array.isArray(list) ? list : [];
  const byKey = new Map(items.map((item) => [keyOf(item), item]));
  const range = selectionRange([...byKey.keys()], selectionAnchor.key, keyOf(asset));
  const run = range.length ? range.map((key) => byKey.get(key) ?? asset) : [asset];
  librarySelectionSource.selectAssets(run);
}

export function setSelected(asset, on) {
  librarySelectionSource.setAssetSelected(asset, on);
}

export function updateSelectedAssets(assets) {
  librarySelectionSource.updateSelectedAssets(assets);
}

export function selectAllVisible(assets) {
  librarySelectionSource.selectAssets(assets);
}

export function clearSelection() {
  librarySelectionSource.clearAssets();
}

export function setEditContext(assets, anchorPath) {
  librarySelectionSource.setEditContext(assets, anchorPath);
}

export const spray = $state({
  active: false,
  ink: { kind: 'rating', value: 3 },
});

export function setSprayActive(on) {
  spray.active = on;
}

export function setSprayInk(change) {
  spray.ink = { kind: change.kind, value: Number(change.value) };
}
