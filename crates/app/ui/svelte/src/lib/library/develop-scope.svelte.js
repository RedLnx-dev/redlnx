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

// Where the photo open in develop lives: the collection it belongs to, or the
// folder it sits in when it belongs to none.
//
// A photo opened from a gallery arrives with an edit context; one opened from
// the console has only a path. This resolves its scope from the catalog and
// adopts it as the edit context only when no existing context contains the
// photo, because writing a context resets the tray (page, offsets, seeded
// position). Containment: a folder scope by prefix, a collection by
// membership; a selection is never touched.
//
// The adopted seed is empty: the catalog cannot place one photo inside its
// scope, so the filmstrip pages the scope itself.

import { libraryAssetDetailsForPath } from '../library-bridge.js';
import { librarySelectionSource } from '../library-selection-bridge.js';
import { buildCollectionTree, collectionTrail } from './collection-tree.js';
import { collectionTreeBrowse, ensureCollectionTree } from './library-browse.svelte.js';

export const developScope = $state({ path: '', kind: '', key: '', trail: [], more: 0 });

let token = 0;

function normalize(value) {
  return String(value || '')
    .replaceAll('\\', '/')
    .replace(/\/+$/, '')
    .toLocaleLowerCase();
}

function folderOf(photoPath) {
  const value = String(photoPath || '');
  const cut = Math.max(value.lastIndexOf('/'), value.lastIndexOf('\\'));
  return cut > 0 ? value.slice(0, cut) : '';
}

function currentContext() {
  let value = null;
  librarySelectionSource.subscribe((state) => {
    value = state.editContext;
  })();
  return value;
}

function covers(scope, photoPath, collectionIds) {
  if (!scope) return false;
  if (scope.kind === 'selection') return true;
  if (!scope.key) return false;
  if (scope.kind === 'collection') {
    return collectionIds.some((id) => String(id) === String(scope.key));
  }
  return normalize(photoPath).startsWith(`${normalize(scope.key)}/`);
}

export async function resolveDevelopScope(photoPath) {
  if (photoPath && photoPath === developScope.path) return;
  const mine = ++token;
  if (!photoPath) {
    Object.assign(developScope, { path: '', kind: '', key: '', trail: [], more: 0 });
    return;
  }

  const folder = folderOf(photoPath);
  Object.assign(developScope, {
    path: photoPath,
    kind: 'folder',
    key: folder,
    trail: folder.split(/[\\/]/).filter(Boolean).slice(-2),
    more: 0,
  });

  let details = null;
  try {
    details = await libraryAssetDetailsForPath(photoPath);
  } catch {
    return;
  }
  if (mine !== token) return;

  const ids = (details?.collection_ids || []).map((id) => String(id));
  if (ids.length) {
    // The shared tree, loaded once per browse revision, not once per photo.
    await ensureCollectionTree();
    if (mine !== token) return;
    const trail = collectionTrail(buildCollectionTree(collectionTreeBrowse.data || []), ids[0]);
    if (trail.length) {
      Object.assign(developScope, {
        path: photoPath,
        kind: 'collection',
        key: ids[0],
        trail,
        more: ids.length - 1,
      });
    }
  }

  if (covers(currentContext()?.scope, photoPath, ids)) return;
  if (!developScope.key) return;
  librarySelectionSource.setEditContext({
    scope: { kind: developScope.kind, key: developScope.key },
    anchorPath: photoPath,
    seed: [],
    seedOffset: 0,
    total: 0,
    totalKnown: false,
  });
}
