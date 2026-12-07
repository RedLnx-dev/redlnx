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

import { libraryCollectionMove, showToast, t } from '../library-bridge.js';
import { collectionBrowse, collectionTreeBrowse } from './library-browse.svelte.js';
import { projectCollectionMove } from './collection-tree.js';

// `quiet`: one of several moved together; the caller says it once.
export async function nestCollection(collectionId, parentId, parentName, { quiet = false } = {}) {
  const snapshot = collectionBrowse.data;
  const treeSnapshot = collectionTreeBrowse.data;
  const projected = projectCollectionMove(snapshot, collectionId, parentId);
  const projectedTree = projectCollectionMove(treeSnapshot, collectionId, parentId);
  if (projected) collectionBrowse.data = projected;
  if (projectedTree) collectionTreeBrowse.data = projectedTree;
  try {
    await libraryCollectionMove(collectionId, parentId);
    if (!quiet) {
      showToast(
        parentId
          ? t('catalog.collectionsNested', { name: parentName })
          : t('catalog.collectionsUnnested'),
        'success',
      );
    }
    return true;
  } catch (failure) {
    if (projected) collectionBrowse.data = snapshot;
    if (projectedTree) collectionTreeBrowse.data = treeSnapshot;
    showToast(String(failure), 'error');
    return false;
  }
}

// Several collections into one parent, one at a time: the catalog checks each
// move, and the first that fails stops the rest, with its error shown.
export async function nestCollections(ids, parentId, parentName) {
  if (ids.length === 1) return nestCollection(ids[0], parentId, parentName);
  for (const id of ids) {
    if (!(await nestCollection(id, parentId, parentName, { quiet: true }))) return false;
  }
  showToast(
    parentId ? t('catalog.collectionsNested', { name: parentName }) : t('catalog.collectionsUnnested'),
    'success',
  );
  return true;
}
