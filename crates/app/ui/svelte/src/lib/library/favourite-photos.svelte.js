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
  libraryCollectionAddAssets,
  libraryCollectionCreate,
  libraryCollectionRemoveAssets,
  libraryCollectionTree,
  librarySearch,
  onLibraryMutation,
  showToast,
  t,
} from '../library-bridge.js';
import { collectionTreeBrowse, ensureCollectionTree } from './library-browse.svelte.js';
import { librarySettings, setFavouritesCollection } from './library-settings.svelte.js';
import {
  activeWorkspace,
  rememberInWorkspace,
  setWorkspaceCollections,
  workspaceDefault,
} from './library-workspace.svelte.js';

// Favourites members mirrored so hearts need no per-photo query; capped at
// QUERY_LIMIT_CAP (5000) rows.
const MEMBER_LIMIT = 5000;

export const favouritePhotos = $state({ ids: new Set(), items: [], loaded: false });

let loading = null;
let rerun = false;
let creating = null;
// The collection the mirror was read from: an active workspace has its own.
let loadedFrom = null;

export function favouritesCollection() {
  return workspaceDefault('favourites_collection_id', librarySettings.favouritesCollectionId);
}

// The favourites collection id lives in webview storage, which a new profile
// lacks: find it again by its default name before a first heart creates a
// duplicate.
async function adoptFavourites() {
  if (favouritesCollection() || activeWorkspace()) return;
  const name = t('catalog.favouritesCollection');
  const row = (await collectionRows()).find((entry) => !entry.parent_id && entry.name === name);
  if (row) setFavouritesCollection(String(row.id));
}

async function load() {
  await adoptFavourites();
  const collectionId = favouritesCollection();
  loadedFrom = collectionId;
  const ids = new Set();
  const items = [];
  if (collectionId) {
    const response = await librarySearch('', { collection_exact: collectionId }, MEMBER_LIMIT);
    for (const hit of response?.hits || []) {
      const assetId = hit?.asset_id ? String(hit.asset_id) : '';
      if (!assetId || ids.has(assetId)) continue;
      ids.add(assetId);
      items.push({ assetId, path: hit.path });
    }
  }
  favouritePhotos.ids = ids;
  favouritePhotos.items = items;
  favouritePhotos.loaded = true;
}

export function ensureFavouritePhotos(force = false) {
  if (loading) {
    rerun ||= force;
    return loading;
  }
  if (favouritePhotos.loaded && !force && loadedFrom === favouritesCollection()) return Promise.resolve();
  // A failed read keeps the hearts it had and stops the console waiting on it.
  loading = load()
    .catch(() => {
      favouritePhotos.loaded = true;
    })
    .finally(() => {
      loading = null;
      if (rerun) {
        rerun = false;
        void ensureFavouritePhotos(true);
      }
    });
  return loading;
}

// A heart already set the mirror before its write: the echo of that write
// finds every photo where it should be, and does not read the members again.
function echoesMirror(payload) {
  const added = payload.kind === 'collection-assets-added';
  if (!added && payload.kind !== 'collection-assets-removed') return false;
  return (payload.assetIds || []).every((id) => favouritePhotos.ids.has(String(id)) === added);
}

void onLibraryMutation((payload) => {
  const collectionId = favouritesCollection();
  if (
    collectionId &&
    favouritePhotos.loaded &&
    payload?.collectionIds?.includes(collectionId) &&
    !echoesMirror(payload)
  ) {
    void ensureFavouritePhotos(true);
  }
});

export function isFavouritePhoto(assetId) {
  return Boolean(assetId) && favouritePhotos.ids.has(String(assetId));
}

// The collections as the library already holds them, read again only after a
// browse change; a tree that never loaded is asked for here.
async function collectionRows() {
  await ensureCollectionTree();
  return collectionTreeBrowse.loaded ? collectionTreeBrowse.data : (await libraryCollectionTree()) || [];
}

// The first heart creates the collection; one the user deleted is made again.
// In a workspace it is the workspace's own, named after it and added to it.
async function favouritesCollectionId() {
  await adoptFavourites();
  const known = favouritesCollection();
  if (known && (await collectionRows()).some((row) => String(row.id) === known)) return known;
  const workspace = activeWorkspace();
  const name = workspace
    ? t('catalog.workspaceFavouritesName', { name: workspace.name })
    : t('catalog.favouritesCollection');
  creating ??= libraryCollectionCreate(name)
    .then(async (created) => {
      const id = String(created);
      if (workspace) {
        // One write after the other: each rewrites the whole workspace file.
        await rememberInWorkspace({ favourites_collection_id: id });
        await setWorkspaceCollections(workspace.id, [id], true);
      } else {
        setFavouritesCollection(id);
      }
      loadedFrom = id;
      favouritePhotos.ids = new Set();
      favouritePhotos.items = [];
      return id;
    })
    .finally(() => (creating = null));
  return creating;
}

function setMember(assetId, path, on) {
  const ids = new Set(favouritePhotos.ids);
  const rest = favouritePhotos.items.filter((item) => item.assetId !== assetId);
  if (on) ids.add(assetId);
  else ids.delete(assetId);
  favouritePhotos.ids = ids;
  favouritePhotos.items = on ? [{ assetId, path }, ...rest] : rest;
}

export async function toggleFavouritePhoto(assetId, path = '') {
  const id = assetId ? String(assetId) : '';
  if (!id) return;
  const adding = !favouritePhotos.ids.has(id);
  try {
    if (adding) {
      const collectionId = await favouritesCollectionId();
      setMember(id, path, true);
      await libraryCollectionAddAssets(collectionId, [id]);
    } else {
      setMember(id, path, false);
      await libraryCollectionRemoveAssets(favouritesCollection(), [id]);
    }
  } catch (error) {
    setMember(id, path, !adding);
    showToast(String(error), 'error');
  }
}
