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
  clearSelection,
  isSelected,
  selectionKeyOf,
  selectionDragIds,
} from './library-selection.svelte.js';
import { addAssetsToCollection, collectionSource, moveAssetsToCollection } from './collection-membership.js';
import { openContextMenu } from '../context-menu.svelte.js';
import { beginPointerDrag } from '../pointer-drag.js';
import { nestCollections } from './collection-nesting.js';
import { reorderOwnsDrop } from './sidebar-reorder.svelte.js';
import {
  canDropFolder,
  isFolderBusy,
  requestFolderMove,
  requestPhotoMove,
} from './fileops-move.svelte.js';
import { selectedFolderNodes } from './folder-selection.svelte.js';
import { showToast, t } from '../library-bridge.js';
import { dropIntoWorkspace, isWorkspaceKey } from './library-workspace.svelte.js';
import { MAP_DROP_KEY, photosSource, scopeSource, startPlacement } from './map-placement.svelte.js';

// A drop on the map places what was dragged where it landed.
const placeAt = (source, end) => startPlacement(source, { drop: { x: end.clientX, y: end.clientY }, stage: true });

const COLLECTION_PREFIX = 'collection:';

export const COLLECTION_ROOT_KEY = 'collection-root';

export const libraryDrag = $state({ kind: null, label: '', count: 0, overKey: null, x: 0, y: 0 });

let swallowClick = false;
let overLabel = '';

export function consumeDndClick() {
  const swallowed = swallowClick;
  swallowClick = false;
  return swallowed;
}

export function dndTarget(node, params) {
  const apply = (next) => {
    if (next?.key) {
      node.dataset.dndKey = next.key;
      node.dataset.dndLabel = next.label ?? '';
    } else {
      delete node.dataset.dndKey;
      delete node.dataset.dndLabel;
    }
  };
  apply(params);
  return { update: apply };
}

function targetUnder(event) {
  const row = document
    .elementFromPoint(event.clientX, event.clientY)
    ?.closest?.('[data-dnd-key]');
  return row ? { key: row.dataset.dndKey, label: row.dataset.dndLabel ?? '' } : null;
}

function reset() {
  libraryDrag.kind = null;
  libraryDrag.label = '';
  libraryDrag.count = 0;
  libraryDrag.overKey = null;
  overLabel = '';
}

function beginDrag(event, drag) {
  beginPointerDrag(event, {
    onstart: (motion) => {
      libraryDrag.kind = drag.kind;
      libraryDrag.label = drag.label;
      libraryDrag.count = drag.count;
      libraryDrag.x = motion.clientX;
      libraryDrag.y = motion.clientY;
    },
    onmove: (motion) => {
      const target = targetUnder(motion);
      const accepted = Boolean(target) && drag.accepts(target.key);
      libraryDrag.overKey = accepted ? target.key : null;
      overLabel = accepted ? target.label : '';
      libraryDrag.x = motion.clientX;
      libraryDrag.y = motion.clientY;
    },
    onfinish: (end, { dragging, cancelled }) => {
      const key = libraryDrag.overKey;
      const label = overLabel;
      reset();
      if (dragging) {
        swallowClick = true;
        window.addEventListener('pointerdown', () => (swallowClick = false), {
          once: true,
          capture: true,
        });
      }
      if (dragging && key && !cancelled) drag.drop({ key, label, event: end });
    },
  });
}

/// Drags a catalog source (a folder or a collection row) onto another page's
/// `dndTarget`s whose key starts with `prefix`; `drop(key)` takes it there.
export function startSourceDrag(event, { kind, label, count = 0, prefix, drop }) {
  beginDrag(event, {
    kind,
    label,
    count,
    accepts: (key) => key.startsWith(prefix),
    drop: ({ key }) => drop(key),
  });
}

// `group`: the ids to drag instead of the library selection, for a panel that
// keeps its own picks (the map's "to place" list).
export function startPhotoDrag(event, asset, group = null) {
  const id = String(asset?.asset_id ?? '');
  if (!id) return;
  const fromSelection = !group && isSelected(selectionKeyOf(asset));
  const ids = group ?? (fromSelection ? selectionDragIds() : [id]);
  const source = collectionSource();
  beginDrag(event, {
    kind: 'photos',
    count: ids.length,
    label: t('catalog.photoCount', { count: ids.length }),
    accepts: (key) => key === MAP_DROP_KEY || key.startsWith(COLLECTION_PREFIX) || key.startsWith('folder:'),
    drop: async ({ key, label, event: end }) => {
      if (key === MAP_DROP_KEY) {
        placeAt(photosSource(ids.map((assetId) => ({ asset_id: assetId })), t('catalog.photoCount', { count: ids.length })), end);
        return;
      }
      if (key.startsWith('folder:')) {
        await requestPhotoMove(ids, key.slice('folder:'.length), asset.path);
        return;
      }
      const destination = key.slice(COLLECTION_PREFIX.length);
      const transfer = async (move) => {
        const done = move
          ? await moveAssetsToCollection(source, destination, label, ids)
          : await addAssetsToCollection(destination, label, ids);
        if (done && fromSelection) clearSelection();
      };
      openContextMenu(end, [
        { label: t('catalog.collectionsCopyHere'), icon: 'collection-add', onselect: () => transfer(false) },
        source.id && source.id !== destination && {
          label: t('catalog.collectionsMoveHere'), icon: 'collection', onselect: () => transfer(true),
        },
      ]);
    },
  });
}

// `collection.items`: what moves, the dragged collection or the selection it
// belongs to ({ id, parentId }); `blocked`: their subtrees, never a target.
export function startCollectionDrag(event, collection) {
  const items = (collection?.items || []).map((item) => ({
    id: String(item.id),
    parentId: String(item.parentId ?? ''),
  }));
  if (!items.length) return;
  const ids = items.map((item) => item.id);
  const blocked = new Set([...ids, ...(collection.blocked || []).map(String)]);
  // Those already where they would land stay put.
  const moving = (target) => items.filter((item) => item.parentId !== target).map((item) => item.id);
  beginDrag(event, {
    kind: 'collection',
    count: collection.count ?? 0,
    label: collection.label,
    accepts: (key) => {
      if (reorderOwnsDrop()) return false;
      if (isWorkspaceKey(key) || key === MAP_DROP_KEY) return true;
      if (key === COLLECTION_ROOT_KEY) return moving('').length > 0;
      if (!key.startsWith(COLLECTION_PREFIX)) return false;
      const target = key.slice(COLLECTION_PREFIX.length);
      return !blocked.has(target) && moving(target).length > 0;
    },
    drop: ({ key, label, event: end }) => {
      if (key === MAP_DROP_KEY) return placeAt(scopeSource('collection', ids, collection.label), end);
      if (isWorkspaceKey(key)) return dropIntoWorkspace(key, { name: collection.label, collections: ids });
      const target = key === COLLECTION_ROOT_KEY ? '' : key.slice(COLLECTION_PREFIX.length);
      return nestCollections(moving(target), target || null, label);
    },
  });
}

export function startFolderDrag(event, node) {
  const nodes = selectedFolderNodes(node);
  if (nodes.some((item) => isFolderBusy(item.path))) {
    showToast(t('catalog.fileopsBusy'), 'info');
    return;
  }
  beginDrag(event, {
    kind: 'folder',
    count: nodes.reduce((total, item) => total + item.count, 0),
    label: nodes.length === 1 ? node.label : t('catalog.moveFoldersCount', { count: nodes.length }),
    accepts: (key) =>
      isWorkspaceKey(key) ||
      key === MAP_DROP_KEY ||
      (key.startsWith('folder:') &&
        nodes.every((item) => canDropFolder(item.path, key.slice('folder:'.length)))),
    drop: ({ key, event: end }) => {
      const paths = nodes.map((item) => item.path);
      const label = nodes.length === 1 ? node.label : t('catalog.moveFoldersCount', { count: nodes.length });
      if (key === MAP_DROP_KEY) return placeAt(scopeSource('folder', paths, label), end);
      return isWorkspaceKey(key)
        ? dropIntoWorkspace(key, { name: node.label, folders: paths })
        : requestFolderMove(nodes, key.slice('folder:'.length));
    },
  });
}
