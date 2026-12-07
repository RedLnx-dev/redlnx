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

import { invoke, listen, showToast, t } from './settings-bridge.js';

// The catalog folder of this run and the gestures that change it. Each change
// ends in a restart of the app, done by the backend.
export const catalogFolder = $state({
  // { path, name, missing, defaultParent, backupsDir, backupsBesideCatalog };
  // `path` null when none is open.
  status: null,
  // The "New catalog" dialog is open.
  creating: false,
  // { id, name } when the new catalog is made from a workspace.
  fromWorkspace: null,
  // A move: { parent, done, total, running, error } from its confirmation on.
  move: null,
  // The onboarding is open: it holds the catalog and the .lrcat setup in its
  // own steps, so neither opens as a window over it.
  onboarding: false,
});

export async function loadCatalogStatus() {
  catalogFolder.status = await invoke('catalog_status');
  return catalogFolder.status;
}

export const pickFolder = (startDir = null) => invoke('select_folder', { startDir }).catch(() => null);

// What a folder risks as a catalog's home (cloud sync, Controlled Folder
// Access, a disk format the database cannot use); null when it cannot be told.
export const placementOf = (path) =>
  invoke('catalog_status', { candidate: path })
    .then((status) => status?.candidate ?? null)
    .catch(() => null);

// One translation key per risk, the refused network share first.
export function placementNotes(placement) {
  if (!placement) return [];
  return [
    placement.network && { key: 'settings.catalogPlaceNetwork' },
    placement.fileSystem && { key: 'settings.catalogPlaceFileSystem', params: { format: placement.fileSystem } },
    placement.cloud && { key: 'settings.catalogPlaceCloud', params: { service: placement.cloud } },
    placement.protected && { key: 'settings.catalogPlaceProtected' },
  ].filter(Boolean);
}

async function openCatalogAt(path) {
  try {
    await invoke('catalog_open', { path });
  } catch (error) {
    showToast(String(error), 'error', { persistent: true });
  }
}

// A risky folder is said first, in a toast that can still open it.
export async function openCatalog() {
  const path = await pickFolder();
  if (!path) return;
  const [note] = placementNotes(await placementOf(path));
  if (!note) return openCatalogAt(path);
  const suggested = catalogFolder.status?.defaultParent ?? '';
  // The backend refuses a network folder: its note offers no way to open it.
  const refused = note.key === 'settings.catalogPlaceNetwork';
  showToast(t(note.key, { ...note.params, suggested }), 'warning', {
    title: t('settings.libraryRestartKicker'),
    duration: 20000,
    ...(refused ? {} : { action: t('settings.catalogOpenAnyway'), onaction: () => openCatalogAt(path) }),
  });
}

export const DEFAULT_CATALOG_NAME = 'RedLnx';

export const createCatalog = (parent, name) =>
  catalogFolder.fromWorkspace
    ? invoke('catalog_from_workspace', { workspaceId: catalogFolder.fromWorkspace.id, parent, name })
    : invoke('catalog_create', { parent, name });

export function newCatalogFromWorkspace(workspace) {
  catalogFolder.fromWorkspace = { id: workspace.id, name: workspace.name };
  catalogFolder.creating = true;
}

// The next end of the fingerprint pass a registration starts. Listening
// begins before the registration, which starts the pass as it returns.
function fingerprintsDone() {
  let stop = () => {};
  let finish = () => {};
  const done = new Promise((resolve) => {
    finish = resolve;
    listen('library-fingerprint-progress', (event) => {
      if (['done', 'paused', 'error'].includes(event.payload?.phase)) resolve();
    }).then((unlisten) => (stop = unlisten));
  }).finally(() => stop());
  return { done, cancel: finish };
}

// A catalog made from a workspace takes it in at its first open: the
// workspace, then its folders where they are; once their photos have their
// fingerprints, the collections are read again so their members are found.
export async function adoptPendingWorkspace() {
  const path = await invoke('catalog_pending_workspace');
  if (!path) return null;
  const report = await invoke('library_workspace_import', { path });
  const workspaces = await invoke('library_workspace_list');
  const folders = workspaces.find((workspace) => workspace.id === report.workspace_id)?.folders ?? [];
  let added = 0;
  if (folders.length) {
    const fingerprinted = fingerprintsDone();
    try {
      added = (await invoke('library_import_paths', { paths: folders })).added ?? 0;
    } finally {
      if (!added) fingerprinted.cancel();
    }
    await fingerprinted.done;
  }
  await invoke('library_collections_rebuild');
  await invoke('catalog_pending_workspace_done');
  return { name: report.name, added };
}

// Asks where first; the move itself starts from the confirmation.
export async function chooseMoveTarget() {
  const parent = await pickFolder();
  if (parent) catalogFolder.move = { parent, done: 0, total: 0, running: false, error: '' };
}

export async function runMove() {
  const move = catalogFolder.move;
  if (!move || move.running) return;
  catalogFolder.move = { ...move, running: true, error: '' };
  const unlisten = await listen('catalog-move-progress', (event) => {
    if (catalogFolder.move) catalogFolder.move = { ...catalogFolder.move, ...event.payload };
  });
  try {
    await invoke('catalog_move', { parent: move.parent });
  } catch (error) {
    catalogFolder.move = { ...catalogFolder.move, running: false, error: String(error) };
  } finally {
    unlisten();
  }
}

export const restartApp = () => invoke('restart_app');
