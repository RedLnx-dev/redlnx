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

import { compactFolderNodes } from './folder-selection.js';

// The sidebar's multi-selection, one section at a time: Ctrl/Cmd + click
// toggles a row, Shift + click takes the visible rows from the last clicked
// one (the anchor). Drag and right-click act on it when the row is part of it.
export const folderSelection = $state({ items: [], anchor: '' });
export const collectionSelection = $state({ ids: [], anchor: '' });

// The rows between the anchor and `key` in `order`, or null when either is
// not shown.
function range(order, anchor, key) {
  const from = order.indexOf(anchor);
  const to = order.indexOf(key);
  if (from < 0 || to < 0) return null;
  return order.slice(Math.min(from, to), Math.max(from, to) + 1);
}

export function selectFolderNode(node, additive = false) {
  const path = String(node?.path || '');
  if (!path) return;
  collectionSelection.ids = [];
  folderSelection.anchor = path;
  if (!additive) {
    folderSelection.items = [node];
    return;
  }
  const selected = folderSelection.items.some((item) => item.path === path);
  folderSelection.items = selected
    ? folderSelection.items.filter((item) => item.path !== path)
    : [...folderSelection.items, node];
}

// `visible`: the folder rows as the sidebar shows them, top to bottom.
export function selectFolderRange(node, visible) {
  const rows = range(
    visible.map((item) => item.path),
    folderSelection.anchor,
    node.path,
  );
  if (!rows) {
    selectFolderNode(node, true);
    return;
  }
  collectionSelection.ids = [];
  const byPath = new Map(visible.map((item) => [item.path, item]));
  folderSelection.items = rows.map((path) => byPath.get(path));
}

export function selectedFolderNodes(node) {
  const selected = folderSelection.items.some((item) => item.path === node?.path);
  const items = selected ? folderSelection.items : [node];
  return compactFolderNodes(items);
}

export function clearFolderSelection() {
  folderSelection.items = [];
  folderSelection.anchor = '';
}

export function selectCollectionNode(id, additive = false) {
  if (!id) return;
  folderSelection.items = [];
  collectionSelection.anchor = id;
  if (!additive) {
    collectionSelection.ids = [id];
    return;
  }
  collectionSelection.ids = collectionSelection.ids.includes(id)
    ? collectionSelection.ids.filter((entry) => entry !== id)
    : [...collectionSelection.ids, id];
}

// `visible`: the collection ids as the sidebar shows them, top to bottom (a
// pinned one may appear twice; the first stands).
export function selectCollectionRange(id, visible) {
  const order = [...new Set(visible)];
  const rows = range(order, collectionSelection.anchor, id);
  if (!rows) {
    selectCollectionNode(id, true);
    return;
  }
  folderSelection.items = [];
  collectionSelection.ids = rows;
}

// The selection when `id` is part of it, else `id` alone; a collection whose
// ancestor is also there goes with it and is left out. `parentOf` maps an id
// to its parent id.
export function selectedCollectionIds(id, parentOf) {
  const ids = collectionSelection.ids.includes(id) ? collectionSelection.ids : [id];
  const chosen = new Set(ids);
  const under = (entry) => {
    for (let parent = parentOf.get(entry); parent; parent = parentOf.get(parent)) {
      if (chosen.has(parent)) return true;
    }
    return false;
  };
  return ids.filter((entry) => !under(entry));
}

// What the sidebar no longer shows (removed, renamed, outside the active
// workspace) leaves the selection; a folder kept is refreshed from `nodes`.
export function pruneSelections(nodes, collectionIds) {
  const kept = folderSelection.items.filter((item) => nodes.has(item.path));
  if (kept.length !== folderSelection.items.length || kept.some((item) => nodes.get(item.path) !== item)) {
    folderSelection.items = kept.map((item) => nodes.get(item.path));
  }
  if (folderSelection.anchor && !nodes.has(folderSelection.anchor)) folderSelection.anchor = '';
  const ids = collectionSelection.ids.filter((id) => collectionIds.has(id));
  if (ids.length !== collectionSelection.ids.length) collectionSelection.ids = ids;
  if (collectionSelection.anchor && !collectionIds.has(collectionSelection.anchor)) {
    collectionSelection.anchor = '';
  }
}
