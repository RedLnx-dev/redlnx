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
  folderSummary,
  folderSummaryCached,
  importDirExists,
  importListDir,
  libraryCollectionCards,
  libraryCollectionTree,
} from '../library-bridge.js';
import { addEmptyFolder, buildFolderTree, hasFolder } from './folder-tree.js';
import { libraryFilter } from './library-filter.svelte.js';

export const folderBrowse = $state({
  data: [],
  loading: false,
  loaded: false,
  error: '',
  revision: -1,
});

export const collectionBrowse = $state({
  data: [],
  loading: false,
  loaded: false,
  error: '',
  revision: -1,
});

export const collectionTreeBrowse = $state({
  data: [],
  loading: false,
  loaded: false,
  error: '',
  revision: -1,
});

async function revalidate(resource, load) {
  const revision = libraryFilter.browseRevision;
  resource.loading = true;
  resource.error = '';
  try {
    resource.data = await load();
    resource.loaded = true;
    resource.revision = revision;
  } catch (error) {
    resource.error = String(error);
    if (!resource.loaded) resource.data = [];
  } finally {
    resource.loading = false;
  }
}

// The volume roots are listed again only with the folder scan: a change that
// leaves the folders alone does not walk every disk.
let volumeRoots = null;

export function ensureFolders() {
  if (!folderBrowse.loading && folderBrowse.revision !== libraryFilter.browseRevision) {
    const listRoots = volumeRoots === null || !folderSummaryCached();
    revalidate(folderBrowse, async () => {
      const [rows, roots] = await Promise.all([
        folderSummary(),
        listRoots ? importListDir(null) : volumeRoots,
      ]);
      volumeRoots = roots || [];
      return withCreatedFolders(buildFolderTree(rows || [], volumeRoots));
    });
  }
}

// The tree is built from the catalog, which only knows folders that hold
// photos: a folder made from the sidebar is remembered on this machine until
// the catalog lists it, or it is gone from disk.
const CREATED_FOLDERS_KEY = 'redlnx.library.createdFolders';

function readCreatedFolders() {
  try {
    const stored = JSON.parse(localStorage.getItem(CREATED_FOLDERS_KEY) || '[]');
    return Array.isArray(stored) ? stored.filter((path) => typeof path === 'string') : [];
  } catch {
    return [];
  }
}

function writeCreatedFolders(paths) {
  try {
    localStorage.setItem(CREATED_FOLDERS_KEY, JSON.stringify(paths));
  } catch {
    // Storage full or blocked: the folder still shows until the next rebuild.
  }
}

async function withCreatedFolders(tree) {
  const created = readCreatedFolders();
  if (!created.length) return tree;
  const present = await Promise.all(created.map((path) => importDirExists(path).catch(() => true)));
  const waiting = created.filter((path, index) => present[index] && !hasFolder(tree, path));
  writeCreatedFolders(waiting);
  // Parents first: a folder made inside another new one needs it in the tree.
  return [...waiting]
    .sort((left, right) => left.length - right.length)
    .reduce((nodes, path) => addEmptyFolder(nodes, path), tree);
}

export function insertCreatedFolder(path) {
  writeCreatedFolders([...new Set([...readCreatedFolders(), path])]);
  folderBrowse.data = addEmptyFolder(folderBrowse.data, path);
}

export function ensureCollections() {
  if (!collectionBrowse.loading && collectionBrowse.revision !== libraryFilter.browseRevision) {
    revalidate(collectionBrowse, async () => (await libraryCollectionCards()) || []);
  }
}

let collectionTreeLoad = Promise.resolve();

/// Settles once the load it started, or the one in flight, has landed in
/// `collectionTreeBrowse` (or failed).
export function ensureCollectionTree() {
  if (
    !collectionTreeBrowse.loading &&
    collectionTreeBrowse.revision !== libraryFilter.browseRevision
  ) {
    collectionTreeLoad = revalidate(collectionTreeBrowse, async () => (await libraryCollectionTree()) || []);
  }
  return collectionTreeLoad;
}
