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

// Catalog source picker state (Latest, Folders, Collections, Workspaces, plus
// dropped/handed file lists) shared by Export and Styles (Apply mode).
import { untrack } from 'svelte';
import { buildCollectionTree } from './library/collection-tree.js';
import { filterFlat } from './library/folder-tree.js';
import {
  collectionTreeBrowse,
  ensureCollectionTree,
  ensureFolders,
  folderBrowse,
} from './library/library-browse.svelte.js';
import { libraryFilter } from './library/library-filter.svelte.js';
import { activeWorkspace, libraryWorkspace, loadWorkspaces } from './library/library-workspace.svelte.js';
import { scopeAssets } from './library/scope-actions.js';
import { folderSummary } from './library-bridge.js';
import { recentFolders } from './console-recent-folders.js';
import { readCollectionHistory } from '../../features/recent-collections.js';
import { readResume } from '../../features/home-resume.js';
import { core } from './store-bridge.js';
import { basename, dirname, onBatchData, showToast } from './batch-bridge.js';

const LATEST_ROWS = 6;
// Folders and collections a search shows at most, as the library sidebar.
const SEARCH_CAP = 200;

export function createCatalogSources({ isOpen, getQuery }) {
  let version = $state(0);
  $effect(() => onBatchData(() => (version += 1)));

  let records = $state({ resume: null, visits: [], imports: [], ready: false });
  let scope = $state(null);
  let externalFiles = $state(null);
  let loading = $state(false);

  const folders = $derived(folderBrowse.data || []);
  const collections = $derived(buildCollectionTree(collectionTreeBrowse.data || []));
  const shownFolders = $derived(getQuery().trim() ? filterFlat(folders, getQuery(), SEARCH_CAP).matches : folders);
  const shownCollections = $derived(
    getQuery().trim() ? filterFlat(collections, getQuery(), SEARCH_CAP).matches : collections,
  );
  const workspaces = $derived(
    libraryWorkspace.list.map((workspace) => ({ key: `ws:${workspace.id}`, label: workspace.name, count: null, workspace })),
  );

  const collectionsById = $derived.by(() => {
    const byId = new Map();
    const walk = (nodes) =>
      nodes.forEach((node) => {
        byId.set(node.id, node);
        walk(node.children || []);
      });
    walk(collections);
    return byId;
  });

  async function readRecords() {
    const imports = await folderSummary()
      .then((rows) => recentFolders(rows, LATEST_ROWS))
      .catch(() => []);
    records = { resume: readResume(), visits: readCollectionHistory(), imports, ready: true };
  }

  // Only while the page is visible: hidden, it would reload the folder tree,
  // every disk and the workspaces on each library change, from any page.
  $effect(() => {
    void libraryFilter.browseRevision;
    if (!isOpen()) return;
    untrack(() => {
      ensureFolders();
      ensureCollectionTree();
      void loadWorkspaces().catch(() => {});
    });
  });

  $effect(() => {
    if (isOpen()) untrack(readRecords);
  });

  const latest = $derived.by(() => {
    const { resume, visits, imports } = records;
    const facets = libraryFilter.facets || {};
    const dated = [
      resume?.path && { kind: 'folder', key: dirname(resume.path), ts: resume.ts },
      ...visits.map((visit) => ({ kind: 'collection', key: visit.id, ts: visit.ts })),
      ...imports.map((row) => ({ kind: 'folder', key: row.dir, count: row.count, ts: Date.parse(row.last_import_ts) })),
    ]
      .filter(Boolean)
      .sort((left, right) => (right.ts || 0) - (left.ts || 0));
    const entries = [
      facets.folder && { kind: 'folder', key: facets.folder },
      facets.collection_id && { kind: 'collection', key: facets.collection_id, label: libraryFilter.label },
      ...dated,
    ].filter(Boolean);
    const rows = [];
    for (const entry of entries) {
      const key = `latest:${entry.kind}:${entry.key}`;
      if (rows.length === LATEST_ROWS || rows.some((row) => row.key === key)) continue;
      if (entry.kind === 'folder') {
        rows.push({ key, label: basename(entry.key), title: entry.key, count: entry.count ?? null, section: 'folder', path: entry.key });
        continue;
      }
      const node = collectionsById.get(entry.key);
      if (node || entry.label) {
        rows.push({ key, label: node?.label || entry.label, count: node?.count ?? null, section: 'collection', id: entry.key });
      }
    }
    const workspace = activeWorkspace();
    if (workspace) rows.push({ key: `latest:ws:${workspace.id}`, label: workspace.name, count: null, section: 'workspace', workspace });
    return rows;
  });

  // Adopt a drop or folder-pick while this surface is on screen.
  const hostFiles = $derived.by(() => {
    void version;
    return core.getState().foundFiles || [];
  });
  let hostSignature = '';
  $effect(() => {
    void version;
    const files = hostFiles;
    const signature = files.length ? `${files.length}\u0000${files[0]}\u0000${files[files.length - 1]}` : '';
    untrack(() => {
      if (isOpen() && signature && signature !== hostSignature) {
        externalFiles = { paths: [...files], label: '' };
        scope = null;
      }
      hostSignature = signature;
    });
  });

  const fromFiles = $derived(externalFiles !== null);
  const photos = $derived(externalFiles ? externalFiles.paths : scope?.assets || []);
  const photoPaths = $derived(photos.map((photo) => (typeof photo === 'string' ? photo : photo?.path)).filter(Boolean));
  const sourceLabel = $derived(externalFiles?.label || scope?.label || basename(dirname(photoPaths[0] || '')));

  function setFiles(paths, label = '') {
    externalFiles = { paths: [...paths], label };
    scope = null;
  }

  async function chooseScope(section, node) {
    loading = true;
    try {
      let assets = [];
      if (section === 'workspace') {
        const workspace = node.workspace;
        const parts = await Promise.all([
          ...workspace.folders.map((dir) => scopeAssets('folder', dir)),
          ...workspace.collections.map((id) => scopeAssets('collection', id)),
        ]);
        const seen = new Set();
        assets = parts.flat().filter((asset) => asset && !seen.has(asset.path) && seen.add(asset.path));
      } else {
        assets = (await scopeAssets(section, section === 'folder' ? node.path : node.id)) || [];
      }
      scope = { key: node.key, label: node.label, assets };
      externalFiles = null;
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      loading = false;
    }
  }

  // Opened with nothing loaded, take the first of Latest once per opening.
  let autoPicked = false;
  $effect(() => {
    if (!isOpen()) {
      autoPicked = false;
      return;
    }
    const first = latest[0];
    if (autoPicked || !records.ready || scope || externalFiles || !first) return;
    autoPicked = true;
    untrack(() => void chooseScope(first.section, first));
  });

  return {
    get folders() { return shownFolders; },
    get collections() { return shownCollections; },
    get workspaces() { return workspaces; },
    get latest() { return latest; },
    get scope() { return scope; },
    get fromFiles() { return fromFiles; },
    get photos() { return photos; },
    get photoPaths() { return photoPaths; },
    get sourceLabel() { return sourceLabel; },
    get loading() { return loading; },
    chooseScope,
    setFiles,
  };
}
