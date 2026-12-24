<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { tick, untrack } from 'svelte';
  import { coreStore, readCollectionHistory } from '../lib/store-bridge.js';
  import SidebarTree from '../molecules/SidebarTree.svelte';
  import LibrarySidebarActions from '../molecules/LibrarySidebarActions.svelte';
  import SidebarSearch from '../molecules/SidebarSearch.svelte';
  import LibrarySortSelect from '../molecules/LibrarySortSelect.svelte';
  import VolumeMeter from '../molecules/VolumeMeter.svelte';
  import Modal from '../molecules/Modal.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import FolderCreateDialog from '../molecules/FolderCreateDialog.svelte';
  import Input from '../atoms/Input.svelte';
  import Button from '../atoms/Button.svelte';
  import CollectionIcon from '../atoms/CollectionIcon.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import {
    t,
    libraryCollectionCreate,
    libraryCollectionRename,
    libraryCollectionDelete,
    libraryCollectionReorder,
    libraryCollectionSetStyle,
    libraryTrainIncludeSet,
    libraryVolumeSpace,
    showToast,
  } from '../lib/library-bridge.js';
  import { findPeople } from '../lib/library/people.svelte.js';
  import {
    libraryFilter,
    resetLibraryQuery,
    bumpLibraryData,
  } from '../lib/library/library-filter.svelte.js';
  import { editSmartRules } from '../lib/library/smart-rules-edit.svelte.js';
  import {
    libraryBrowser,
    setBrowserLocation,
    setBrowserRoot,
  } from '../lib/library/library-browser.svelte.js';
  import { filterFlat } from '../lib/library/folder-tree.js';
  import {
    collectionTreeBrowse,
    collectionBrowse,
    ensureCollections,
    ensureCollectionTree,
    ensureFolders,
    folderBrowse,
  } from '../lib/library/library-browse.svelte.js';
  import {
    buildCollectionTree,
    findCollection,
    openPathTo,
    pinnedCollections,
    siblingsOf,
    subtreeIds,
  } from '../lib/library/collection-tree.js';
  import { startReorder } from '../lib/library/sidebar-reorder.svelte.js';
  import { nestCollection } from '../lib/library/collection-nesting.js';
  import {
    COLLECTION_ROOT_KEY,
    dndTarget,
    libraryDrag,
    startCollectionDrag,
    startFolderDrag,
  } from '../lib/library/library-dnd.svelte.js';
  import { folderBusyReason, renameFolder } from '../lib/library/fileops-move.svelte.js';
  import {
    collectionSelection,
    folderSelection,
    pruneSelections,
    selectCollectionNode,
    selectCollectionRange,
    selectedCollectionIds,
    selectFolderNode,
    selectFolderRange,
  } from '../lib/library/folder-selection.svelte.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { queueScope } from '../lib/library/map-placement.svelte.js';
  import {
    WORKSPACE_NEW_KEY,
    WORKSPACE_PREFIX,
    WORKSPACE_SEARCH_FROM,
    activeWorkspace,
    isEmptyWorkspace,
    libraryWorkspace,
    scopeFolderTree,
    scopeTree,
    setTarget,
    startOrganizing,
    stopOrganizing,
    targetCollectionId,
    workspaceDots,
    workspaceOrganize,
    workspaceRows,
    workspacesNamed,
  } from '../lib/library/library-workspace.svelte.js';
  import { collectionColorToken } from '../lib/collection-style.js';
  import { reveal } from '../lib/motion-transitions.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import { sendToBatch } from '../lib/library/scope-actions.js';

  let { onautoCull } = $props();

  const FILTER_DEBOUNCE_MS = 160;
  const FILTER_CAP = 200;
  const FOLDER_OPEN_PATH_KEY = 'redlnx.library.sidebar.folder-open-path';
  const COLLECTION_OPEN_PATH_KEY = 'redlnx.library.sidebar.collection-open-path';
  const OPEN_SECTION_KEY = 'redlnx.library.sidebar.open-section';
  const COLLECTION_SORT_KEY = 'redlnx.library.sidebar.collection-sort';
  const COLLECTION_SORT_OPTIONS = [
    { value: 'manual', label: 'catalog.sortManual' },
    { value: 'recent', label: 'catalog.sortRecentlyOpened' },
    { value: 'imports', label: 'catalog.sortRecentImports' },
    { value: 'name:asc', label: 'catalog.sortNameAsc' },
    { value: 'name:desc', label: 'catalog.sortNameDesc' },
    { value: 'date:desc', label: 'catalog.sortCollectionDateDesc' },
    { value: 'date:asc', label: 'catalog.sortCollectionDateAsc' },
    { value: 'count:desc', label: 'catalog.sortCountDesc' },
  ];
  const SECTIONS = ['folder', 'collection'];

  function readOpenPath(key) {
    try {
      const stored = JSON.parse(localStorage.getItem(key) || '[]');
      return Array.isArray(stored) ? stored : [];
    } catch {
      return [];
    }
  }

  function storeOpenPath(key, path) {
    try {
      localStorage.setItem(key, JSON.stringify(path));
    } catch {
      // The tree still works when persisted browser storage is unavailable.
    }
  }

  function readOpenSections() {
    try {
      const stored = (localStorage.getItem(OPEN_SECTION_KEY) || '').split(',');
      return SECTIONS.filter((section) => stored.includes(section));
    } catch {
      return [];
    }
  }

  // An empty workspace keeps the whole tree: it is where its folders and
  // collections are dragged from.
  const workspace = $derived.by(() => {
    const active = activeWorkspace();
    return workspaceOrganize.open || isEmptyWorkspace(active) ? null : active;
  });
  const addable = $derived.by(() => {
    const active = activeWorkspace();
    return active && !isEmptyWorkspace(active) && !workspaceOrganize.open ? active : null;
  });
  const dragging = $derived(libraryDrag.kind === 'folder' || libraryDrag.kind === 'collection');
  let organizeQuery = $state('');
  let organizeTargets = $state(null);
  $effect(() => {
    if (!workspaceOrganize.open) organizeQuery = '';
    else if (workspaceOrganize.focusId) {
      void tick().then(() => organizeTargets?.querySelector('.focus')?.scrollIntoView({ block: 'nearest' }));
    }
  });
  const folders = $derived(
    workspace
      ? scopeFolderTree(folderBrowse.data, (node) => workspace.folders.includes(node.path))
      : folderBrowse.data,
  );
  const collections = $derived.by(() => {
    const tree = buildCollectionTree(collectionTreeBrowse.data);
    return workspace ? scopeTree(tree, (node) => workspace.collections.includes(node.id)) : tree;
  });
  let collectionSort = $state(readCollectionSort());
  const collectionDates = $derived(new Map(collectionBrowse.data.map((row) => [row.id, row.latest_capture_ts])));
  const collectionImports = $derived(new Map(collectionBrowse.data.map((row) => [row.id, Date.parse(row.latest_import_ts) || 0])));
  const recentCollections = $derived.by(() => {
    void libraryBrowser.collectionId;
    void $coreStore.currentSection;
    return new Map(readCollectionHistory().map((entry) => [entry.id, entry.ts]));
  });
  const sortedCollections = $derived(sortCollections(collections));
  let folderInput = $state('');
  let collectionInput = $state('');
  let folderQuery = $state('');
  let collectionQuery = $state('');
  let folderOpenPath = $state(readOpenPath(FOLDER_OPEN_PATH_KEY));
  let collectionOpenPath = $state(readOpenPath(COLLECTION_OPEN_PATH_KEY));
  let openSections = $state(readOpenSections());

  const folderMatches = $derived(filterFlat(folders, folderQuery, FILTER_CAP));
  const collectionMatches = $derived.by(() => {
    const all = sortCollections(filterFlat(collections, collectionQuery, Infinity).matches);
    return { matches: all.slice(0, FILTER_CAP), overflow: Math.max(0, all.length - FILTER_CAP) };
  });
  const folderFiltering = $derived(Boolean(folderQuery.trim()));
  const collectionFiltering = $derived(Boolean(collectionQuery.trim()));
  const selectedFolderKey = $derived(libraryBrowser.folderPath);
  const selectedFolderKeys = $derived(folderSelection.items.map((item) => item.path));
  const selectedCollectionKey = $derived(libraryBrowser.collectionId);
  const visibleFolders = $derived(
    folderFiltering
      ? folderMatches.matches.map((node) => ({ ...node, children: [], title: node.path }))
      : folders,
  );

  let volumeSpace = $state({});

  // Primitives: a write to any other core field, or a folder reload with the
  // same roots, leaves them equal and the effects below at rest.
  const inCatalog = $derived($coreStore.currentSection === 'catalog');
  const rootKey = $derived(folders.map((node) => node.path).join('\n'));

  $effect(() => {
    if (!inCatalog || !rootKey) return;
    const roots = rootKey.split('\n');
    let live = true;
    void libraryVolumeSpace(roots)
      .then((rows) => {
        if (!live) return;
        volumeSpace = Object.fromEntries(rows.map((row) => [row.path, row]));
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const folderGroups = $derived.by(() => {
    if (folderFiltering) return [{ id: 'matches', labelKey: '', roots: visibleFolders }];
    const detachable = (node) => {
      const kind = volumeSpace[node.path]?.kind;
      return kind === 'external' || kind === 'removable' || kind === 'network';
    };
    const groups = [
      {
        id: 'internal',
        labelKey: '',
        roots: folders.filter((node) => !detachable(node)),
      },
      {
        id: 'external',
        labelKey: 'catalog.volumeGroupExternal',
        roots: folders.filter(detachable),
      },
    ];
    return groups.filter((group) => group.roots.length);
  });
  const visibleCollections = $derived(
    collectionFiltering
      ? collectionMatches.matches.map((node) => ({ ...node, children: [] }))
      : sortedCollections,
  );
  const pinned = $derived(collectionFiltering ? [] : sortCollections(pinnedCollections(collections)));
  // What the tree holds: inside a workspace, its collections and their subtrees.
  const collectionCount = $derived(collectionFiltering
    ? collectionMatches.matches.length + collectionMatches.overflow : everyNode(collections).length);

  function readCollectionSort() {
    try {
      const value = localStorage.getItem(COLLECTION_SORT_KEY);
      return COLLECTION_SORT_OPTIONS.some((option) => option.value === value) ? value : 'manual';
    } catch { return 'manual'; }
  }

  function setCollectionSort(value) {
    collectionSort = value;
    try { localStorage.setItem(COLLECTION_SORT_KEY, value); } catch { /* The order still applies for this session. */ }
  }

  function sortCollections(nodes) {
    if (collectionSort === 'manual') return nodes;
    const recentOf = (node) => Math.max(recentCollections.get(node.id) || 0, ...(node.children || []).map(recentOf));
    const value = (node) => collectionSort === 'recent' ? recentOf(node)
      : collectionSort === 'imports' ? collectionImports.get(node.id) || 0
      : collectionSort.startsWith('date:') ? Date.parse(collectionDates.get(node.id)) || 0
      : node.count;
    const direction = collectionSort.endsWith(':asc') ? 1 : -1;
    return nodes.map((node) => ({ ...node, children: sortCollections(node.children || []) })).sort((a, b) => {
      const nameOrder = a.label.localeCompare(b.label, undefined, { numeric: true });
      if (collectionSort.startsWith('name:')) return nameOrder * direction;
      const left = value(a), right = value(b);
      if (collectionSort.startsWith('date:') && (!left || !right)) return left ? -1 : right ? 1 : nameOrder;
      return (left - right) * direction || nameOrder;
    });
  }

  $effect(() => {
    if (inCatalog && (collectionSort.startsWith('date:') || collectionSort === 'imports')) {
      void libraryFilter.browseRevision;
      ensureCollections();
    }
  });

  $effect(() => {
    const value = folderInput;
    const timer = setTimeout(() => (folderQuery = value), FILTER_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    const value = collectionInput;
    const timer = setTimeout(() => (collectionQuery = value), FILTER_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  let editor = $state(null);
  let confirmDelete = $state(null);
  let collectionsError = $state('');
  let newFolderParent = $state(null);
  const editorTitle = $derived(
    editor?.mode === 'rename'
      ? t(editor.kind === 'folder' ? 'catalog.importRenameFolder' : 'catalog.collectionsRename')
      : editor?.node
        ? t('catalog.collectionsNewChild')
        : t('catalog.collectionsNew'),
  );
  const editorKicker = $derived(editor?.node?.label ?? null);
  const editorPlaceholder = $derived(
    t(
      editor?.kind === 'folder'
        ? 'catalog.importFolderNamePlaceholder'
        : 'catalog.collectionsNamePlaceholder',
    ),
  );

  $effect(() => {
    if (!inCatalog) return;
    void libraryFilter.browseRevision;
    ensureFolders();
    ensureCollectionTree();
  });

  // The rows as the tree shows them, top to bottom: a node's children only
  // while it is open.
  function shownRows(roots, openPath) {
    const rows = [];
    const walk = (nodes) => {
      for (const node of nodes) {
        rows.push(node);
        if (openPath.includes(node.key)) walk(node.children || []);
      }
    };
    walk(roots);
    return rows;
  }

  // Ctrl/Cmd + click and Shift + click shape the selection without opening.
  function selectFolder(node, event) {
    if (event?.shiftKey) {
      selectFolderRange(node, shownRows(folderGroups.flatMap((group) => group.roots), folderOpenPath));
      return;
    }
    const additive = Boolean(event?.ctrlKey || event?.metaKey);
    selectFolderNode(node, additive);
    if (!additive) setBrowserLocation('folder', node.path);
  }

  const collectionParent = $derived(
    new Map(collectionTreeBrowse.data.map((row) => [row.id, row.parent_id || null])),
  );

  function everyNode(roots) {
    const nodes = [];
    const walk = (level) => {
      for (const node of level) {
        nodes.push(node);
        walk(node.children || []);
      }
    };
    walk(roots);
    return nodes;
  }

  // Drop selected rows gone from the tree, so drags and menus never act on
  // them.
  $effect(() => {
    const nodes = new Map(everyNode(folders).map((node) => [node.path, node]));
    const ids = new Set(everyNode(collections).map((node) => node.id));
    untrack(() => pruneSelections(nodes, ids));
  });

  function setFolderOpenPath(path) {
    folderOpenPath = path;
    storeOpenPath(FOLDER_OPEN_PATH_KEY, path);
  }

  function revealCreatedFolder() {
    const parent = newFolderParent;
    if (!parent) return;
    const trail = [];
    const visit = (nodes) => {
      for (const node of nodes) {
        trail.push(node.key);
        if (node.path === parent || visit(node.children || [])) return true;
        trail.pop();
      }
      return false;
    };
    if (visit(folders)) setFolderOpenPath([...new Set([...folderOpenPath, ...trail])]);
  }

  function setCollectionOpenPath(path) {
    collectionOpenPath = path;
    storeOpenPath(COLLECTION_OPEN_PATH_KEY, path);
  }

  // A long tree scrolls the other section's header out of view: it docks at
  // the sidebar's edge it left from until the section scrolls back in.
  let sidebarScroll = $state();
  let folderSection = $state();
  let collectionSection = $state();
  let foldersAbove = $state(false);
  let collectionsBelow = $state(false);

  $effect(() => {
    if (!sidebarScroll || !folderSection || !collectionSection) return;
    const folderHead = folderSection.querySelector('.lib-sidebar-section-toggle');
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          const box = entry.boundingClientRect;
          const root = entry.rootBounds;
          if (entry.target === folderHead) foldersAbove = !entry.isIntersecting && box.bottom <= (root?.top ?? 0);
          else collectionsBelow = !entry.isIntersecting && box.top >= (root?.bottom ?? 0);
        }
      },
      { root: sidebarScroll },
    );
    observer.observe(folderHead);
    observer.observe(collectionSection.querySelector('.lib-sidebar-headrow'));
    return () => observer.disconnect();
  });

  async function revealSection(section, element) {
    if (!openSections.includes(section)) toggleSection(section);
    await tick();
    const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
    sidebarScroll.scrollTo({
      top: element.offsetTop - sidebarScroll.offsetTop,
      behavior: reduce ? 'auto' : 'smooth',
    });
  }

  function toggleSection(section) {
    openSections = openSections.includes(section)
      ? openSections.filter((open) => open !== section)
      : [...openSections, section];
    try {
      localStorage.setItem(OPEN_SECTION_KEY, openSections.join(','));
    } catch {
      // The sections still open and close when persisted storage is unavailable.
    }
  }

  function selectCollection(node, event) {
    if (event?.shiftKey) {
      const shown = [...pinned, ...shownRows(visibleCollections, collectionOpenPath)];
      selectCollectionRange(node.id, shown.map((entry) => entry.id));
      return;
    }
    const additive = Boolean(event?.ctrlKey || event?.metaKey);
    selectCollectionNode(node.id, additive);
    if (!additive) setBrowserLocation('collection', node.id);
  }

  async function scopeToBatch(kind, key, label) {
    try {
      const outcome = await sendToBatch(kind, key, label);
      if (outcome.error) collectionsError = t(`catalog.${outcome.error}`);
    } catch (failure) {
      collectionsError = String(failure);
    }
  }

  function collectionRows(node) {
    const smart = node.kind === 'smart';
    return scopeMenu({
      autoCull: () => onautoCull?.('collection', node.id),
      editInBatch: () => scopeToBatch('collection', node.id, node.label),
      setLocation: () => queueScope('collection', node.id, node.label),
      findPeople: smart ? null : () => startFindPeople({ collections: [node.id] }),
      trainIncluded: node.trainInclude,
      toggleTrain: smart ? null : () => toggleTrainInclude('collection', node),
      newChild: smart ? null : () => startEditor('create', node),
      editRules: smart ? () => editSmartRules(node) : null,
      targeted: targetCollectionId() === node.id,
      toggleTarget: smart ? null : () => setTarget(targetCollectionId() === node.id ? '' : node.id),
      rename: () => startEditor('rename', node),
      pinned: node.pinned,
      color: node.color,
      icon: node.icon,
      togglePin: () => applyStyle(node, { pinned: !node.pinned }),
      setColor: (color) => applyStyle(node, { color }),
      setIcon: (icon) => applyStyle(node, { icon }),
      remove: () => (confirmDelete = node),
    }).concat([workspaceRows({ collectionIds: rowCollections(node) })]);
  }

  // Right-click on a selected row acts on the whole selection, nested rows
  // included.
  function rowCollections(node) {
    return collectionSelection.ids.includes(node.id) ? collectionSelection.ids : [node.id];
  }

  function rowFolders(node) {
    return folderSelection.items.some((item) => item.path === node.path)
      ? folderSelection.items.map((item) => item.path)
      : [node.path];
  }

  async function applyStyle(node, change) {
    collectionsError = '';
    const style = { pinned: node.pinned, color: node.color, icon: node.icon, ...change };
    try {
      await libraryCollectionSetStyle(node.id, style);
      bumpLibraryData({ folders: false });
    } catch (failure) {
      collectionsError = String(failure);
    }
  }

  function reorderCollection(event, node) {
    if (collectionFiltering) return;
    const blocked = new Set(subtreeIds(node));
    const targets = [];
    const visit = (nodes) => {
      for (const target of nodes) {
        if (!blocked.has(target.id)) targets.push(target);
        visit(target.children || []);
      }
    };
    visit(collections);
    startReorder(event, node, {
      siblings: siblingsOf(collections, node),
      targets: [node, ...targets],
      commit: commitCollectionOrder,
      reparent: async (target, edge) => {
        if (!await nestCollection(node.id, target.parentId, target.label)) return;
        const siblings = siblingsOf(collections, target).filter((entry) => entry.id !== node.id);
        const at = siblings.findIndex((entry) => entry.id === target.id);
        const ids = siblings.map((entry) => entry.id);
        ids.splice(at + Number(edge === 'after'), 0, node.id);
        await commitCollectionOrder(ids);
      },
    });
  }

  // No subtree of the dragged collections is a target, nor its siblings (the
  // reorder handles those) unless the list is filtered.
  function dragCollection(event, node) {
    const siblings = collectionFiltering ? [] : siblingsOf(collections, node);
    const items = selectedCollectionIds(node.id, collectionParent)
      .map((id) => findCollection(collections, id))
      .filter(Boolean);
    startCollectionDrag(event, {
      items: items.map((item) => ({ id: item.id, parentId: item.parentId })),
      label: items.length > 1 ? t('catalog.sidebarCollectionCount', { count: items.length }) : node.label,
      count: items.reduce((total, item) => total + (item.count ?? 0), 0),
      blocked: [
        ...items.flatMap((item) => subtreeIds(item)),
        ...(siblings.length > 1 ? siblings.map((sibling) => sibling.id) : []),
      ],
    });
  }

  async function commitCollectionOrder(orderedIds) {
    collectionsError = '';
    try {
      await libraryCollectionReorder(orderedIds);
      setCollectionSort('manual');
      bumpLibraryData({ folders: false });
    } catch (failure) {
      collectionsError = String(failure);
    }
  }

  async function startFindPeople(scope) {
    try {
      await findPeople(scope);
      showToast(t('people.finding'), 'info');
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  function folderRows(node) {
    return scopeMenu({
      autoCull: () => onautoCull?.('folder', node.path),
      editInBatch: () => scopeToBatch('folder', node.path, node.label),
      setLocation: () => queueScope('folder', node.path, node.label),
      findPeople: () => startFindPeople({ folders: [node.path] }),
      newFolder: () => (newFolderParent = node.path),
      rename: () => startEditor('rename', node, 'folder'),
      trainIncluded: node.trainInclude,
      toggleTrain: () => toggleTrainInclude('folder', node),
      reveal: () => revealInFileManager(node.path),
    }).concat([workspaceRows({ dirs: rowFolders(node) })]);
  }

  async function toggleTrainInclude(kind, node) {
    collectionsError = '';
    try {
      await libraryTrainIncludeSet(
        kind,
        kind === 'collection' ? node.id : node.path,
        !node.trainInclude,
      );
      bumpLibraryData({ folders: kind === 'folder' });
    } catch (failure) {
      collectionsError = String(failure);
    }
  }

  function startEditor(mode, node, kind = 'collection') {
    if (mode === 'rename' && !(kind === 'folder' ? node?.path : node?.id)) return;
    collectionsError = '';
    if (kind === 'collection' && !openSections.includes('collection')) toggleSection('collection');
    editor = {
      mode,
      kind,
      node: node ?? null,
      value: mode === 'rename' ? node.label : '',
    };
  }

  async function submitEditor(event) {
    event.preventDefault();
    const name = editor?.value.trim();
    if (!name) return;
    collectionsError = '';
    const onFolder = editor.kind === 'folder';
    try {
      if (editor.mode === 'rename' && onFolder) {
        await renameFolder(editor.node.path, name);
      } else if (editor.mode === 'rename') {
        if (!editor.node?.id) return;
        await libraryCollectionRename(editor.node.id, name);
      } else {
        const parent = editor.node;
        const created = await libraryCollectionCreate(name, parent?.id ?? null);
        if (parent) setCollectionOpenPath(openPathTo(collections, parent.id));
        if (created) setBrowserLocation('collection', created);
      }
      editor = null;
      bumpLibraryData({ folders: onFolder });
    } catch (failure) {
      collectionsError = String(failure);
    }
  }

  async function performDelete() {
    const node = confirmDelete;
    confirmDelete = null;
    collectionsError = '';
    try {
      await libraryCollectionDelete(node.id);
      if (libraryFilter.facets?.collection_id === node.id) resetLibraryQuery();
      if (libraryBrowser.collectionId === node.id) setBrowserRoot('collection');
      bumpLibraryData({ folders: false });
    } catch (failure) {
      collectionsError = String(failure);
    }
  }
</script>

<aside class="lib-sidebar">
  {#if workspaceOrganize.open}
    <div class="lib-sidebar-organize">
      <div class="lib-sidebar-organize-head">
        <span class="lib-sidebar-head">{t('catalog.workspaceOrganize')}</span>
        <Button variant="primary" size="sm" onclick={stopOrganizing}>{t('common.done')}</Button>
      </div>
      <p class="lib-sidebar-organize-hint">{t('catalog.workspaceOrganizeHint')}</p>
      {#if libraryWorkspace.list.length >= WORKSPACE_SEARCH_FROM}
        <SidebarSearch bind:value={organizeQuery} placeholder={t('catalog.workspaceSearch')} />
      {/if}
      {@render workspaceTargets()}
    </div>
  {:else if dragging}
    <!-- Over the tree, not above it: the rows under the pointer do not move. -->
    <div class="lib-sidebar-drop" transition:reveal>{@render workspaceTargets()}</div>
  {/if}
  {#if foldersAbove}
    {@render dock('folder', folderSection, 'catalog.sidebarFolders', 'top')}
  {/if}
  <div class="lib-sidebar-scroll" bind:this={sidebarScroll}>
    <section class="lib-sidebar-section lib-sidebar-folders" bind:this={folderSection}>
      <button
        type="button"
        class="lib-sidebar-section-toggle"
        class:open={openSections.includes('folder')}
        aria-expanded={openSections.includes('folder')}
        onclick={() => toggleSection('folder')}
      >
        {@render sectionTitle('folder', 'catalog.sidebarFolders')}
      </button>
      {#if openSections.includes('folder')}
        <SidebarSearch
          bind:value={folderInput}
          placeholder={t('catalog.sidebarSearchFolders')}
        />
        {#each folderGroups as group (group.id)}
          {#if group.labelKey && folderGroups.length > 1}
            <p class="lib-sidebar-volume-group">{t(group.labelKey)}</p>
          {/if}
          {#each group.roots as node (node.key)}
            <SidebarTree
              {node}
              selectedKey={selectedFolderKey}
              selectedKeys={selectedFolderKeys}
              openPath={folderOpenPath}
              onopenchange={setFolderOpenPath}
              onselect={selectFolder}
              onaction={(target) => startEditor('rename', target, 'folder')}
              ondrag={startFolderDrag}
              dropKey={(target) => `folder:${target.path}`}
              busy={(target) => folderBusyReason(target.path)}
              contextRows={folderRows}
              actionLabel={t('catalog.importRenameFolder')}
              icon="folder"
              dots={(target) => workspaceDots({ dir: target.path })}
            >
              {#snippet badge(root)}
                {#if volumeSpace[root.path]}
                  {@const space = volumeSpace[root.path]}
                  <VolumeMeter
                    kind={space.kind}
                    totalBytes={space.totalBytes}
                    freeBytes={space.freeBytes}
                    online={space.online}
                  />
                {/if}
              {/snippet}
            </SidebarTree>
          {/each}
        {/each}
        {#if folderFiltering && folderMatches.overflow > 0}
          <p class="lib-sidebar-more">
            {t('catalog.sidebarMoreMatches', { count: folderMatches.overflow })}
          </p>
        {/if}
      {/if}
    </section>

    <section class="lib-sidebar-section lib-sidebar-collections" bind:this={collectionSection} use:contextTarget={() => [
      { label: t('catalog.collectionsNew'), icon: 'collection-add', onselect: () => startEditor('create', null) },
    ]}>
      <div class="lib-sidebar-collection-tools">
      <div
        class="lib-sidebar-headrow"
        class:drop-hover={libraryDrag.overKey === COLLECTION_ROOT_KEY}
        use:dndTarget={{ key: COLLECTION_ROOT_KEY, label: t('catalog.collectionsRoot') }}
      >
        <button
          type="button"
          class="lib-sidebar-section-toggle"
          class:open={openSections.includes('collection')}
          aria-expanded={openSections.includes('collection')}
          onclick={() => toggleSection('collection')}
        >
          {@render sectionTitle('collection', 'catalog.sidebarCollections')}
        </button>
        <Button
          variant="ghost"
          size="sm"
          aria-label={t('catalog.collectionsNew')}
          onclick={() => {
            startEditor('create', null);
          }}
        >
          <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
            <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.6" />
          </svg>
        </Button>
      </div>
      {#if openSections.includes('collection')}
        {#if collections.length}
          <SidebarSearch
            bind:value={collectionInput}
            placeholder={t('catalog.sidebarSearchCollections')}
          />
          <div class="lib-sidebar-collection-order">
            <span>{t('catalog.sidebarCollectionCount', { count: collectionCount })}</span>
            <LibrarySortSelect options={COLLECTION_SORT_OPTIONS} value={collectionSort} onchange={setCollectionSort} compact />
          </div>
        {/if}
      {/if}
      </div>
      {#if openSections.includes('collection')}
        {#if collectionsError}
          <p class="lib-sidebar-error">{collectionsError}</p>
        {/if}
        {#if pinned.length}
          <div class="lib-sidebar-pinned">
            <span class="lib-sidebar-subhead">{t('catalog.collectionsPinned')}</span>
            {#each pinned as node (node.key)}
              <SidebarTree
                {node}
                selectedKey={selectedCollectionKey}
                selectedKeys={collectionSelection.ids}
                onselect={selectCollection}
                dropKey={(target) => (target.kind === 'smart' ? null : `collection:${target.id}`)}
                contextRows={collectionRows}
                icon="collection"
                dots={(target) => workspaceDots({ collectionId: target.id })}
                markedKey={targetCollectionId()}
                markLabel={t('catalog.collectionsTarget')}
              />
            {/each}
          </div>
        {/if}
        {#each visibleCollections as node (node.key)}
          <SidebarTree
            {node}
            selectedKey={selectedCollectionKey}
            selectedKeys={collectionSelection.ids}
            openPath={collectionOpenPath}
            onopenchange={setCollectionOpenPath}
            onselect={selectCollection}
            onaction={() => startEditor('rename', node)}
            onreorder={reorderCollection}
            ondrag={dragCollection}
            dropKey={(target) => (target.kind === 'smart' ? null : `collection:${target.id}`)}
            contextRows={collectionRows}
            actionLabel={t('catalog.collectionsRename')}
            icon="collection"
            dots={(target) => workspaceDots({ collectionId: target.id })}
            markedKey={targetCollectionId()}
            markLabel={t('catalog.collectionsTarget')}
          />
        {/each}
        {#if collectionFiltering && collectionMatches.overflow > 0}
          <p class="lib-sidebar-more">
            {t('catalog.sidebarMoreMatches', { count: collectionMatches.overflow })}
          </p>
        {/if}
      {/if}
    </section>
    {#if addable}
      <Button variant="ghost" size="sm" onclick={() => startOrganizing(addable.id)}>
        <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
          <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.6" />
        </svg>
        {t('catalog.workspaceAddContent')}
      </Button>
    {/if}
  </div>
  {#if collectionsBelow}
    {@render dock('collection', collectionSection, 'catalog.sidebarCollections', 'bottom')}
  {/if}
  <div class="lib-sidebar-actions"><LibrarySidebarActions /></div>
</aside>

{#snippet workspaceTargets()}
  <div class="lib-sidebar-drop-list" bind:this={organizeTargets}>
    {#each workspacesNamed(organizeQuery) as entry (entry.id)}
      <div
        class="lib-sidebar-drop-target"
        class:over={libraryDrag.overKey === WORKSPACE_PREFIX + entry.id}
        class:focus={workspaceOrganize.focusId === entry.id}
        use:dndTarget={{ key: WORKSPACE_PREFIX + entry.id, label: entry.name }}
      >
        <span class="lib-sidebar-drop-dot" style:background={collectionColorToken(entry.color)}></span>
        <span class="lib-sidebar-head">{entry.name}</span>
      </div>
    {/each}
  </div>
  <div
    class="lib-sidebar-drop-target new"
    class:over={libraryDrag.overKey === WORKSPACE_NEW_KEY}
    use:dndTarget={{ key: WORKSPACE_NEW_KEY, label: t('catalog.workspaceNew') }}
  >
    <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
      <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.6" />
    </svg>
    <span class="lib-sidebar-head">{t('catalog.workspaceNew')}</span>
  </div>
{/snippet}

{#snippet dock(section, element, labelKey, edge)}
  <div class="lib-sidebar-dock {edge}">
    <button
      type="button"
      class="lib-sidebar-section-toggle"
      class:open={openSections.includes(section)}
      onclick={() => revealSection(section, element)}
    >
      {@render sectionTitle(section, labelKey)}
    </button>
  </div>
{/snippet}

{#snippet sectionTitle(section, labelKey)}
  <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
    <path d="M2 1l4 3-4 3z" fill="currentColor" />
  </svg>
  <span class="lib-sidebar-section-icon">
    {#if section === 'folder'}<FolderIcon size={14} />{:else}<CollectionIcon size={14} />{/if}
  </span>
  <span class="lib-sidebar-head">{t(labelKey)}</span>
{/snippet}

<FolderCreateDialog
  parent={newFolderParent}
  oncreated={revealCreatedFolder}
  onclose={() => (newFolderParent = null)}
/>

{#if editor}
  <EditDialog
    open={true}
    compact
    title={editorTitle}
    kicker={editorKicker}
    onclose={() => (editor = null)}
  >
    <form onsubmit={submitEditor}>
      <Input bind:value={editor.value} placeholder={editorPlaceholder} autofocus />
    </form>
    {#if collectionsError}
      <p class="lib-sidebar-error">{collectionsError}</p>
    {/if}
    {#snippet footer()}
      <Button variant="primary" size="sm" onclick={submitEditor}>
        {t('catalog.collectionsSave')}
      </Button>
    {/snippet}
  </EditDialog>
{/if}

{#if confirmDelete}
  <Modal
    open={true}
    kicker={t('catalog.collectionsDeleteKicker')}
    title={confirmDelete.label}
    message={t('catalog.collectionsDeleteMessage', { count: confirmDelete.count })}
    confirmLabel={t('catalog.collectionsDelete')}
    cancelLabel={t('catalog.collectionsDeleteCancel')}
    onconfirm={performDelete}
    oncancel={() => (confirmDelete = null)}
  />
{/if}

<style>
  .lib-sidebar {
    position: relative;
    display: grid;
    grid-template-rows: auto auto minmax(0, 1fr) auto auto;
    flex: 1;
    min-height: 0;
    overflow: visible;
    padding: var(--space-xs);
    border: 0;
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .lib-sidebar::before {
    content: '';
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--space-3xs);
    border-radius: var(--radius) var(--radius) 0 0;
    background: linear-gradient(90deg, var(--primary), var(--bg-subtle));
    opacity: 0.9;
    pointer-events: none;
  }

  .lib-sidebar-scroll {
    grid-row: 3;
    display: flex;
    min-height: 0;
    flex-direction: column;
    gap: var(--space-md);
    overflow-x: hidden;
    overflow-y: auto;
  }

  .lib-sidebar-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }

  .lib-sidebar-folders,
  .lib-sidebar-collections {
    padding: var(--space-2xs);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }


  .lib-sidebar-collections {
    background: var(--bg-elevated);
  }

  .lib-sidebar-section + .lib-sidebar-section:not(.lib-sidebar-collections) {
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .lib-sidebar-head {
    margin: 0;
    color: var(--text);
    font: 700 var(--fs-sm) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-sidebar-section-toggle {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .lib-sidebar-section-toggle > svg {
    flex: none;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .lib-sidebar-section-toggle.open > svg {
    transform: rotate(90deg);
  }

  .lib-sidebar-section-toggle:hover {
    background: var(--surface-hover);
  }

  /* The two section heads read first: brighter text, the section's own icon. */
  .lib-sidebar-section-toggle .lib-sidebar-head {
    color: var(--text-bright);
  }

  .lib-sidebar-section-icon {
    display: inline-flex;
    flex: none;
    color: var(--primary);
  }

  /* A docked header is the section card's own header row, in the sidebar's
     flow; the end margin, about the scroll column's 8px scrollbar (base.css),
     keeps it the width of the cards. */
  .lib-sidebar-dock {
    display: flex;
    flex-direction: column;
    margin-inline-end: var(--space-xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .lib-sidebar-dock.top {
    grid-row: 2;
    margin-bottom: var(--space-md);
  }

  .lib-sidebar-dock.bottom {
    grid-row: 4;
    margin-top: var(--space-md);
  }

  .lib-sidebar-actions {
    grid-row: 5;
    margin-top: var(--space-md);
  }

  .lib-sidebar-drop {
    position: absolute;
    inset: var(--space-xs) var(--space-xs) auto;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  /* However many the workspaces, the tree they take from stays in reach. */
  .lib-sidebar-drop-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    max-height: 30vh;
    overflow-y: auto;
  }

  .lib-sidebar-drop-target {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-xs);
    min-height: var(--space-xl);
    padding: 0 var(--space-xs);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-sm);
    color: var(--text);
  }

  .lib-sidebar-organize {
    grid-row: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-bottom: var(--space-md);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .lib-sidebar-organize-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-3xs) var(--space-2xs) var(--space-2xs);
  }

  .lib-sidebar-organize-hint {
    margin: 0;
    padding: 0 var(--space-2xs) var(--space-2xs);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.4 var(--mono);
  }

  .lib-sidebar-drop-target.focus {
    border-color: var(--text-muted);
  }

  .lib-sidebar-drop-target.new {
    color: var(--text-muted);
  }

  .lib-sidebar-drop-target.over {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--text-bright);
  }

  .lib-sidebar-drop-dot {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: var(--border-light);
  }

  .lib-sidebar-pinned {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }

  .lib-sidebar-subhead {
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-sidebar-headrow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    border-radius: var(--radius-sm);
  }

  .lib-sidebar-headrow.drop-hover {
    background: var(--primary-bg);
    outline: 1px solid var(--primary);
    outline-offset: -1px;
  }

  .lib-sidebar-collection-tools {
    position: sticky;
    top: 0;
    z-index: 1;
    display: grid;
    gap: var(--space-3xs);
    padding-bottom: var(--space-2xs);
    background: var(--bg-elevated);
  }

  .lib-sidebar :global(.sidebar-search) {
    margin-bottom: var(--space-xs);
  }

  .lib-sidebar-collection-order {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }

  .lib-sidebar-collection-order > span { flex: none; }

  .lib-sidebar-more {
    margin: 0;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
  }

  .lib-sidebar :global(.count-chip) {
    font-size: var(--lib-sidebar-fs-meta);
  }

  .lib-sidebar-volume-group {
    margin: var(--space-xs) 0 var(--space-3xs);
    padding: 0 var(--space-2xs);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .lib-sidebar-volume-group:first-child {
    margin-top: var(--space-3xs);
  }

  .lib-sidebar-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }

</style>
