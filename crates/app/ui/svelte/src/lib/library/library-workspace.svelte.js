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
  libraryWorkspaceAutoImport,
  libraryWorkspaceCollections,
  libraryWorkspaceCreate,
  libraryWorkspaceDelete,
  libraryWorkspaceFolders,
  libraryWorkspaceFromSource,
  libraryWorkspaceImport,
  libraryWorkspaceList,
  libraryWorkspaceUpdate,
  pickWorkspaceFile,
  setFacetScope,
  showToast,
  t,
} from '../library-bridge.js';
import { bumpLibraryScope } from './library-filter.svelte.js';
import { librarySettings, setTargetCollection } from './library-settings.svelte.js';

const ACTIVE_KEY = 'redlnx.library.workspace';

// The active workspace is a lens: the library shows what it names, every query
// carries its id. None active = the whole catalog.
export const libraryWorkspace = $state({
  list: [],
  activeId: localStorage.getItem(ACTIVE_KEY) || '',
  loaded: false,
});

setFacetScope((facets) => {
  const id = libraryWorkspace.activeId;
  if (!id || facets?.workspace_id) return facets;
  return { ...(facets || {}), workspace_id: id };
});

export function activeWorkspace() {
  return libraryWorkspace.list.find((workspace) => workspace.id === libraryWorkspace.activeId) || null;
}

// From this many workspaces on, their lists offer a search.
export const WORKSPACE_SEARCH_FROM = 6;

export function workspacesNamed(query) {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return libraryWorkspace.list;
  return libraryWorkspace.list.filter((workspace) => workspace.name.toLocaleLowerCase().includes(needle));
}

// The tree nodes a workspace names, as roots: a named folder or collection
// brings its subtree, anything above it stays out.
export function scopeTree(roots, keep) {
  const kept = [];
  const walk = (nodes) => {
    for (const node of nodes) {
      if (keep(node)) kept.push(node);
      else if (node.children?.length) walk(node.children);
    }
  };
  walk(roots);
  return kept;
}

// Workspace folders under their disks: a named folder brings its subtree;
// ancestors stay as the path and count only what the workspace holds.
export function scopeFolderTree(roots, keep) {
  const walk = (nodes) =>
    nodes.flatMap((node) => {
      if (keep(node)) return [node];
      const children = walk(node.children || []);
      if (!children.length) return [];
      const count = children.reduce((sum, child) => sum + (child.count || 0), 0);
      return [{ ...node, own: 0, count, children }];
    });
  return walk(roots);
}

export function setActiveWorkspace(id) {
  if ((id || '') === libraryWorkspace.activeId) return;
  libraryWorkspace.activeId = id || '';
  localStorage.setItem(ACTIVE_KEY, libraryWorkspace.activeId);
  bumpLibraryScope();
}

// The workspace file leaves empty lists out; the UI always reads them.
function normalized(workspace) {
  return {
    ...workspace,
    folders: workspace.folders ?? [],
    collections: workspace.collections ?? [],
    auto_import: workspace.auto_import ?? [],
  };
}

export async function loadWorkspaces() {
  libraryWorkspace.list = ((await libraryWorkspaceList()) || []).map(normalized);
  libraryWorkspace.loaded = true;
  if (libraryWorkspace.activeId && !activeWorkspace()) setActiveWorkspace('');
}

function replace(raw) {
  const workspace = normalized(raw);
  const others = libraryWorkspace.list.filter((entry) => entry.id !== workspace.id);
  libraryWorkspace.list = [...others, workspace].sort((left, right) =>
    Number(right.pinned) - Number(left.pinned) || left.sort_index - right.sort_index ||
    left.name.localeCompare(right.name),
  );
  if (workspace.id === libraryWorkspace.activeId) bumpLibraryScope();
  return workspace;
}

export async function createWorkspace(name) {
  return replace(await libraryWorkspaceCreate(name));
}

// An lrcat catalog already imported becomes a workspace of its own, shown
// at once.
export async function workspaceFromSource(sourceId) {
  const workspace = replace(await libraryWorkspaceFromSource(sourceId));
  setActiveWorkspace(workspace.id);
  return workspace;
}

export async function pickWorkspaceImportTask() {
  const path = await pickWorkspaceFile().catch(() => null);
  if (!path) return null;
  return {
    kicker: t('catalog.workspaceImport'),
    working: t('catalog.workspaceImporting'),
    run: async () => {
      const report = await libraryWorkspaceImport(path);
      const lines = [t('catalog.workspaceImported', { name: report.name })];
      if (report.unmatched_members > 0) {
        lines.push(t('catalog.workspaceImportUnmatched', { count: report.unmatched_members }));
      }
      await loadWorkspaces();
      setActiveWorkspace(report.workspace_id);
      return { lines };
    },
  };
}

export async function updateWorkspace(workspace) {
  return replace(await libraryWorkspaceUpdate(workspace));
}

export async function deleteWorkspace(id) {
  await libraryWorkspaceDelete(id);
  libraryWorkspace.list = libraryWorkspace.list.filter((workspace) => workspace.id !== id);
  if (libraryWorkspace.activeId === id) setActiveWorkspace('');
}

export async function setWorkspaceFolders(id, dirs, add) {
  return replace(await libraryWorkspaceFolders(id, dirs, add));
}

export async function setWorkspaceCollections(id, collectionIds, add) {
  return replace(await libraryWorkspaceCollections(id, collectionIds, add));
}

export async function setWorkspaceAutoImport(id, dir, on) {
  return replace(await libraryWorkspaceAutoImport(id, dir, on));
}

// Per-workspace defaults: collections are its own (none until chosen); folder
// and style fall back to the catalog's.
const OWN_KEYS = new Set(['import_collection_id', 'target_collection_id', 'favourites_collection_id']);

export function workspaceDefault(key, catalogValue) {
  const workspace = activeWorkspace();
  if (!workspace) return catalogValue || '';
  return workspace[key] || (OWN_KEYS.has(key) ? '' : catalogValue || '');
}

// Stores `patch` in the active workspace and returns the pending write; false
// when none is active, so the caller keeps the catalog's value instead.
export function rememberInWorkspace(patch) {
  const workspace = activeWorkspace();
  if (!workspace) return false;
  const next = { ...workspace };
  for (const [key, value] of Object.entries(patch)) next[key] = value || null;
  if (Object.keys(patch).every((key) => (workspace[key] || null) === next[key])) return Promise.resolve();
  libraryWorkspace.list = libraryWorkspace.list.map((entry) => (entry.id === next.id ? next : entry));
  return libraryWorkspaceUpdate(next).catch((error) => showToast(String(error), 'error'));
}

export function targetCollectionId() {
  return workspaceDefault('target_collection_id', librarySettings.targetCollectionId);
}

export function setTarget(collectionId) {
  if (!rememberInWorkspace({ target_collection_id: collectionId })) setTargetCollection(collectionId);
}

// Organize mode: the sidebar shows the whole catalog with checkboxes on each
// row for the workspace named by `focusId`.
export const workspaceOrganize = $state({ open: false, focusId: '' });

export function startOrganizing(focusId = '') {
  workspaceOrganize.focusId = focusId || activeWorkspace()?.id || libraryWorkspace.list[0]?.id || '';
  workspaceOrganize.open = true;
}

export function setOrganizeTarget(id) {
  workspaceOrganize.focusId = id || '';
}

export function stopOrganizing() {
  workspaceOrganize.open = false;
  workspaceOrganize.focusId = '';
}

export async function toggleWorkspaceItem(id, { dir = null, collectionId = null }) {
  const workspace = libraryWorkspace.list.find((entry) => entry.id === id);
  if (!workspace) return;
  try {
    if (dir) {
      await setWorkspaceFolders(workspace.id, [dir], !workspace.folders.includes(dir));
    } else if (collectionId) {
      await setWorkspaceCollections(
        workspace.id,
        [collectionId],
        !workspace.collections.includes(collectionId),
      );
    }
  } catch (error) {
    showToast(String(error), 'error');
  }
}

// Drop targets of the sidebar's folder and collection drags: a workspace, or a
// new one named after what is dropped.
export const WORKSPACE_PREFIX = 'workspace:';
export const WORKSPACE_NEW_KEY = 'workspace-new';

export function isWorkspaceKey(key) {
  return key === WORKSPACE_NEW_KEY || key.startsWith(WORKSPACE_PREFIX);
}

export function isEmptyWorkspace(workspace) {
  return Boolean(workspace) && !workspace.folders.length && !workspace.collections.length;
}

export async function dropIntoWorkspace(key, { name, folders = [], collections = [] }) {
  try {
    let workspace =
      key === WORKSPACE_NEW_KEY
        ? await createWorkspace(name)
        : libraryWorkspace.list.find((entry) => WORKSPACE_PREFIX + entry.id === key);
    if (!workspace) return;
    if (folders.length) workspace = await setWorkspaceFolders(workspace.id, folders, true);
    if (collections.length) workspace = await setWorkspaceCollections(workspace.id, collections, true);
    showToast(t('catalog.workspaceAddedTo', { name: workspace.name }), 'success');
  } catch (error) {
    showToast(String(error), 'error');
  }
}

async function removeFromWorkspace(id, { folders, collections }) {
  try {
    if (folders.length) await setWorkspaceFolders(id, folders, false);
    if (collections.length) await setWorkspaceCollections(id, collections, false);
  } catch (error) {
    showToast(String(error), 'error');
  }
}

// The workspaces a context menu names: the active one, then the first of the
// list, where the pinned ones are. Organize reaches every other.
const MENU_WORKSPACES = 5;

// Context-menu rows for folders (`dirs`) or collections (`collectionIds`): add
// to a workspace missing them; inside one, remove those it names, or watch a
// single named folder for new photos.
export function workspaceRows({ dirs = [], collectionIds = [] }) {
  const named = (workspace) => ({
    folders: dirs.filter((dir) => workspace.folders.includes(dir)),
    collections: collectionIds.filter((id) => workspace.collections.includes(id)),
  });
  const count = (items) => items.folders.length + items.collections.length;
  const all = dirs.length + collectionIds.length;
  const active = activeWorkspace();
  const inActive = active ? named(active) : null;
  const single = dirs.length === 1 && !collectionIds.length ? dirs[0] : null;
  const watched = Boolean(single && active?.auto_import.includes(single));
  const missing = libraryWorkspace.list.filter((workspace) => count(named(workspace)) < all);
  const isActive = (workspace) => workspace.id === active?.id;
  return [
    ...[...missing.filter(isActive), ...missing.filter((workspace) => !isActive(workspace))]
      .slice(0, MENU_WORKSPACES)
      .map((workspace) => ({
        id: `workspace-add-${workspace.id}`,
        icon: 'collection-add',
        label: t('catalog.workspaceAddTo', { name: workspace.name }),
        onselect: () =>
          dropIntoWorkspace(WORKSPACE_PREFIX + workspace.id, { folders: dirs, collections: collectionIds }),
      })),
    single && inActive?.folders.length && {
      id: 'workspace-auto-import',
      label: t('catalog.workspaceAutoImport'),
      selected: watched,
      onselect: () =>
        setWorkspaceAutoImport(active.id, single, !watched).catch((error) =>
          showToast(String(error), 'error'),
        ),
    },
    inActive && count(inActive) && {
      id: 'workspace-remove',
      icon: 'remove',
      label: t('catalog.workspaceRemove'),
      onselect: () => removeFromWorkspace(active.id, inActive),
    },
    !workspaceOrganize.open && libraryWorkspace.list.length > (active ? 1 : 0) && {
      id: 'workspace-organize',
      icon: 'folder',
      label: t('catalog.workspaceOrganize'),
      onselect: () => startOrganizing(active?.id ?? ''),
    },
  ];
}
