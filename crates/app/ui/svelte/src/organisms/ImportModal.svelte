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
  import { onMount, untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import AutoCullDialog from '../molecules/AutoCullDialog.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import ImportDestination from '../molecules/ImportDestination.svelte';
  import ImportGrid from '../molecules/ImportGrid.svelte';
  import ImportHelpModal from '../molecules/ImportHelpModal.svelte';
  import ImportProgressModal from '../molecules/ImportProgressModal.svelte';
  import ImportSourceTree from '../molecules/ImportSourceTree.svelte';
  import ImportViewerModal from '../molecules/ImportViewerModal.svelte';
  import LibraryWorkspaceTransferModal from '../molecules/LibraryWorkspaceTransferModal.svelte';
  import { catalogPath, openLibraryCollection, openLibraryFolder } from '../lib/library/library-navigate.js';
  import { folderBrowse } from '../lib/library/library-browse.svelte.js';
  import { libraryBrowser, setBrowserLocation } from '../lib/library/library-browser.svelte.js';
  import { libraryView } from '../lib/library/library-view.svelte.js';
  import { hasFolder } from '../lib/library/folder-tree.js';
  import { core } from '../lib/store-bridge.js';
  import { importCatalogPaths } from '../lib/library/catalog-import.svelte.js';
  import {
    autoCullAssist,
    importDirExists,
    importThumbnail,
    importThumbnailUrl,
    lastDir,
    libraryCollectionCreate,
    libraryCollectionTree,
    libraryImportDates,
    libraryImportDeveloped,
    libraryImportDuplicateScan,
    libraryImportInspect,
    libraryImportJobPhotos,
    libraryImportPause,
    libraryImportResume,
    libraryImportStart,
    libraryWorkspaceImport,
    listAvailableStyles,
    onImportDates,
    onImportDuplicateProgress,
    onImportJobProgress,
    onImportScanProgress,
    rememberDir,
    selectFolder,
    selectPhotoSources,
    showToast,
    suppressMediaDevice,
    t,
    listen,
  } from '../lib/library-bridge.js';
  import { openBatchApply } from '../lib/batch-apply-flow.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import {
    applyCandidateDates,
    applyDuplicateProgress,
    applyScanProgress,
    cancelScan,
    candidateFlag,
    candidateGrading,
    gradingPayload,
    setCandidateGrading,
    clearPreflight,
    forgetSelection,
    duplicateScanFailed,
    importPreflight,
    isCandidateSelected,
    loadMoreCandidates,
    reorderCandidates,
    scanSources,
    selectAllCandidates,
    selectCandidateRange,
    rememberSelection,
    selectCandidateDay,
    selectedCandidateBytes,
    selectedCandidateCount,
    selectedDuplicateCount,
    selectionPayload,
    setCandidateFlag,
    toggleCandidate,
  } from '../lib/library/import-preflight.svelte.js';
  import { importGridView } from '../lib/library/import-view.svelte.js';
  import { importIngress } from '../lib/library/library-ingress.svelte.js';
  import { iptcTemplate, iptcTemplates, writeIptcTemplate } from '../lib/iptc.svelte.js';
  import { catalogFolder } from '../lib/catalog-folder.svelte.js';
  import { bumpLibraryData, bumpLibraryLive, libraryFilter } from '../lib/library/library-filter.svelte.js';
  import {
    librarySettings,
    setImportApplyStyle,
    setImportDefaults,
    setImportDestination,
    setImportIptcTemplate,
  } from '../lib/library/library-settings.svelte.js';
  import {
    libraryWorkspace,
    loadWorkspaces,
    rememberInWorkspace,
    setActiveWorkspace,
    workspaceDefault,
  } from '../lib/library/library-workspace.svelte.js';

  const FLAG_SHORTCUTS = [
    ['cull.pick', 'pick'],
    ['cull.reject', 'reject'],
    ['cull.unflag', 'none'],
  ];

  let starting = $state(false);
  let error = $state('');
  let selectedFolder = $state('');
  // A multi-folder pick is one scope: the folder the sources share, so the
  // header and the post-import view name it instead of the first source.
  const sourceScope = $derived.by(() => {
    const paths = importPreflight.sources.map((source) => source.path).filter(Boolean);
    if (paths.length < 2) return selectedFolder;
    const separator = paths[0].includes('\\') ? '\\' : '/';
    let common = paths[0].split(/[\\/]/);
    for (const parts of paths.slice(1).map((path) => path.split(/[\\/]/))) {
      let same = 0;
      while (same < common.length && common[same].toLowerCase() === parts[same]?.toLowerCase()) same += 1;
      common = common.slice(0, same);
    }
    return common.join(separator) || selectedFolder;
  });
  let mode = $state(librarySettings.importMode);
  let destination = $state(librarySettings.importDestination);
  let collectionId = $state(librarySettings.importCollectionId);
  let destinationMissing = $state(false);
  let skipDuplicates = $state(true);
  let collections = $state([]);
  let completedJobs = new Set();
  let sourceLabel = $state('');
  let sourceCapacity = $state('');
  let deviceId = $state('');
  let styles = $state([]);
  let applyStyleId = $state(librarySettings.importApplyStyleId);
  let autoCull = $state(false);
  // Photos of the scan that already carry an edit (XMP or RedLnx sidecar), for
  // the BEFORE IMPORT line; counted after the scan.
  let developed = $state(0);
  let helpOpen = $state(false);
  // A workspace clash waiting for the photographer's answer.
  let clash = $state(null);
  let transfer = $state(null);

  // An import inside a workspace starts from what was last chosen in it.
  $effect(() => {
    void libraryWorkspace.activeId;
    void libraryWorkspace.loaded;
    untrack(() => {
      destination = workspaceDefault('import_dir', librarySettings.importDestination);
      collectionId = workspaceDefault('import_collection_id', librarySettings.importCollectionId);
      applyStyleId = workspaceDefault('style_id', librarySettings.importApplyStyleId);
    });
  });
  let viewerIndex = $state(null);
  let cursor = $state(0);
  let cullReport = $state(null);
  let cullPaths = $state([]);
  // The IPTC fields each running job's photos get when it ends.
  const pendingIptc = new Map();
  const pendingApply = new Map();
  const pendingCull = new Set();
  // A folder new to the catalog is not in the tree yet when the import opens
  // it, so the browser falls back to the root. Once the tree read after the
  // job has it, the folder opens, unless the library was left meanwhile.
  const pendingLanding = new Map();
  let reopenLanding = $state('');
  const atFolderRoot = () =>
    core.getState().currentSection === 'catalog' && libraryView.mode === 'folders' && !libraryBrowser.folderPath;
  $effect(() => {
    const path = reopenLanding;
    if (!path || folderBrowse.revision !== libraryFilter.browseRevision) return;
    reopenLanding = '';
    if (atFolderRoot() && hasFolder(folderBrowse.data, path)) setBrowserLocation('folder', path);
  });
  // The job just started from this modal: its progress panel, until it ends
  // or the photographer sends it to the background.
  let importRun = $state(null);

  async function launchCullAssist(jobId) {
    try {
      const photos = await libraryImportJobPhotos(jobId);
      if (!photos.length) return;
      cullPaths = photos;
      cullReport = await autoCullAssist(photos);
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  let thumbRevision = $state(0);
  const pendingThumbs = new Set();
  const failedThumbs = new Set();

  function thumbOf(path) {
    void thumbRevision;
    return importThumbnailUrl(path);
  }

  // A card scrolled past and unmounted drops its request from the queue, so
  // the cards on screen are not decoded behind every card passed on the way.
  async function requestThumb(path, isCurrent) {
    if (!path || pendingThumbs.has(path) || failedThumbs.has(path) || thumbOf(path)) return;
    pendingThumbs.add(path);
    try {
      await importThumbnail(path, 'visible', isCurrent);
      thumbRevision += 1;
    } catch (_) {
      failedThumbs.add(path);
    } finally {
      pendingThumbs.delete(path);
    }
  }

  async function launchIptc(jobId, fields) {
    try {
      const photos = await libraryImportJobPhotos(jobId);
      if (!photos.length) return;
      const failed = await writeIptcTemplate(photos, fields);
      if (failed.size) {
        const [path, reason] = failed.entries().next().value;
        showToast(`${t('iptc.failed', { count: failed.size })} ${path}: ${reason}`, 'error');
      }
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  async function launchApply(jobId, styleId) {
    try {
      const photos = await libraryImportJobPhotos(jobId);
      if (!photos.length) {
        showToast(t('catalog.importApplyNothing'), 'info');
        return;
      }
      const styleName = styles.find((style) => style.id === styleId)?.name || '';
      openBatchApply({ photos, styleId, styleName, intensity: 100, source: 'import' });
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  const availableItems = $derived(importPreflight.items);
  const selectedCount = $derived(selectedCandidateCount());
  const selectedBytes = $derived(selectedCandidateBytes());
  const duplicatesSelected = $derived(selectedDuplicateCount());
  const work = $derived(importPreflight.work);
  const carried = $derived(
    importPreflight.id
      ? [
          developed > 0 && t('catalog.importDeveloped', { count: developed }),
          work?.collections > 0 && t('catalog.importWorkCollections', { count: work.collections }),
          work?.workspaces > 0 && t('catalog.importWorkWorkspaces', { count: work.workspaces }),
        ]
          .filter(Boolean)
          .join(', ')
      : '',
  );
  const canStart = $derived(
    selectedCount > 0 &&
      !importPreflight.loading &&
      !importPreflight.selectingDay &&
      !starting &&
      (mode === 'inplace' || Boolean(destination.trim())),
  );

  $effect(() => {
    const probed = mode === 'inplace' ? '' : destination.trim();
    if (!probed) {
      destinationMissing = false;
      return;
    }
    importDirExists(probed)
      .then((exists) => {
        if (probed === destination.trim()) destinationMissing = !exists;
      })
      .catch(() => {});
  });

  function flattenCollections(rows) {
    const byParent = new Map();
    const roots = [];
    for (const row of rows || []) {
      if (row.parent_id) {
        if (!byParent.has(row.parent_id)) byParent.set(row.parent_id, []);
        byParent.get(row.parent_id).push(row);
      } else {
        roots.push(row);
      }
    }
    const flattened = [];
    const walk = (items, trail) => {
      items.sort((a, b) => a.name.localeCompare(b.name));
      for (const item of items) {
        const path = [...trail, item.name];
        flattened.push({
          id: item.id,
          name: item.name,
          parents: trail.join(' / '),
          label: path.join(' / '),
        });
        walk(byParent.get(item.id) || [], path);
      }
    };
    walk(roots, []);
    return flattened;
  }

  async function loadCollections() {
    collections = flattenCollections(await libraryCollectionTree());
    // A persisted default naming a deleted collection shows as none but would
    // trip collection_parent_id_fkey / the member FK: drop it, on disk too.
    if (collectionId && !collections.some((collection) => collection.id === collectionId)) {
      collectionId = '';
      if (!rememberInWorkspace({ import_collection_id: '' })) setImportDefaults(mode, '');
    }
  }

  async function createCollection({ name, parentId }) {
    try {
      const id = await libraryCollectionCreate(name, parentId);
      bumpLibraryData({ folders: false });
      await loadCollections();
      collectionId = id;
      return true;
    } catch (failure) {
      error = String(failure);
      return false;
    }
  }

  async function openRequest(detail = {}) {
    // The onboarding takes a card in its own photos step.
    if (catalogFolder.onboarding) return;
    let paths = detail.paths || [];
    if (!paths.length && detail.mountPath) paths = [detail.mountPath];
    sourceLabel = detail.label || detail.mountPath || paths[0] || '';
    sourceCapacity = detail.capacity ? formatBytes(detail.capacity) : '';
    deviceId = detail.deviceId || '';
    viewerIndex = null;
    importIngress.open = true;
    if (!paths.length) {
      error = '';
      developed = 0;
      clearPreflight();
      return;
    }
    await openPaths(paths);
  }

  // Every pick or drop: the backend classifies the path (photos and folders
  // scan, an lrcat opens its setup, an exported workspace imports). Only the
  // newest inspect lands.
  let openToken = 0;
  async function openPaths(paths, folder = '') {
    const token = ++openToken;
    error = '';
    Object.assign(importPreflight, { loading: true, found: 0 });
    const doors = [];
    for (const path of paths) {
      let door;
      try {
        door = await libraryImportInspect(path);
      } catch (failure) {
        if (token !== openToken) return;
        error = String(failure);
        importPreflight.loading = false;
        return;
      }
      if (!door || token !== openToken) return;
      doors.push(door);
    }
    const scans = doors.filter((door) => door.route === 'scan');
    const catalogs = doors.filter((door) => door.route === 'lrcat').map((door) => door.path);
    const workspaces = doors.filter((door) => door.route === 'workspace').map((door) => door.path);
    if (catalogs.length) void importCatalogPaths(catalogs);
    if (workspaces.length) importWorkspaces(workspaces);
    if (scans.length) {
      await loadPreflight(scans.flatMap((door) => door.scan), folder);
      return;
    }
    importPreflight.loading = false;
    if (catalogs.length || workspaces.length) closeModal();
    else error = t('catalog.importNothing', { path: paths[0] });
  }

  function importWorkspaces(paths) {
    transfer = {
      kicker: t('catalog.workspaceImport'),
      working: t('catalog.workspaceImporting'),
      run: async () => {
        const lines = [];
        let last = null;
        for (const path of paths) {
          last = await libraryWorkspaceImport(path);
          lines.push(t('catalog.workspaceImported', { name: last.name }));
          if (last.unmatched_members > 0) {
            lines.push(t('catalog.workspaceImportUnmatched', { count: last.unmatched_members }));
          }
        }
        await loadWorkspaces();
        if (last) setActiveWorkspace(last.workspace_id);
        return { lines };
      },
    };
  }

  async function loadPreflight(paths, folder = '') {
    error = '';
    viewerIndex = null;
    cursor = 0;
    selectedFolder = folder;
    developed = 0;
    failedThumbs.clear();
    const scan = await scanSources(paths, importGridView.sort);
    if (!scan) return;
    if (!selectedFolder) selectedFolder = scan.sources?.[0]?.path || '';
    void loadCollections().catch((failure) => {
      if (importPreflight.id === scan.id) error = String(failure);
    });
    void libraryImportDuplicateScan(scan.id).catch((failure) => {
      if (importPreflight.id !== scan.id) return;
      duplicateScanFailed(failure);
    });
    void libraryImportDates(scan.id).catch((failure) => {
      if (importPreflight.id === scan.id) error = String(failure);
    });
    void libraryImportDeveloped(scan.id)
      .then((count) => {
        if (importPreflight.id === scan.id) developed = count ?? 0;
      })
      .catch((failure) => {
        if (importPreflight.id === scan.id) error = String(failure);
      });
  }

  function chooseFolder(path) {
    if (!path) return;
    void openPaths([path], path);
  }

  function closeModal() {
    cancelScan();
    rememberSelection();
    importIngress.open = false;
  }

  async function browseSources(directory) {
    try {
      const paths = await selectPhotoSources(directory, lastDir('import.source'));
      if (!paths?.length) return;
      if (directory) rememberDir('import.source', paths[0]);
      sourceLabel = paths[0] || '';
      await openPaths(paths);
    } catch (failure) {
      error = String(failure);
    }
  }

  onMount(() => {
    const openListener = (event) => openRequest(event.detail);
    const mediaListener = (event) => openRequest(event.detail);
    const exitListener = () => rememberSelection();
    window.addEventListener('redlnx:open-import', openListener);
    window.addEventListener('redlnx:media-inserted', mediaListener);
    window.addEventListener('beforeunload', exitListener);
    let unlistenJob;
    let unlistenDuplicates;
    let unlistenDates;
    let unlistenScan;
    onImportJobProgress((progress) => {
      if (!progress?.jobId || completedJobs.has(progress.jobId)) return;
      if (importRun?.jobId === progress.jobId) {
        importRun = ['done', 'attention', 'error'].includes(progress.phase)
          ? null
          : { ...importRun, progress };
      }
      if (progress.phase === 'done') {
        completedJobs.add(progress.jobId);
        bumpLibraryData();
        showToast(t('catalog.importJobDone', { count: progress.done }), 'success');
      } else if (progress.phase === 'attention') {
        completedJobs.add(progress.jobId);
        bumpLibraryData();
        showToast(t('catalog.importJobAttention', { count: progress.failed }), 'warning');
      } else {
        bumpLibraryLive();
        return;
      }
      if (progress.work) reportWork(progress.work);
      const landed = pendingLanding.get(progress.jobId);
      pendingLanding.delete(progress.jobId);
      if (landed && atFolderRoot()) reopenLanding = landed;
      const iptcFields = pendingIptc.get(progress.jobId);
      if (iptcFields) {
        pendingIptc.delete(progress.jobId);
      }
      // A style leaves out a photo whose sidecar changes under it: the IPTC
      // fields go in first.
      const written = iptcFields ? launchIptc(progress.jobId, iptcFields) : Promise.resolve();
      const styleId = pendingApply.get(progress.jobId);
      if (styleId) {
        pendingApply.delete(progress.jobId);
        void written.then(() => launchApply(progress.jobId, styleId));
      }
      if (pendingCull.has(progress.jobId)) {
        pendingCull.delete(progress.jobId);
        void launchCullAssist(progress.jobId);
      }
    }).then((dispose) => (unlistenJob = dispose));
    onImportDuplicateProgress(applyDuplicateProgress).then(
      (dispose) => (unlistenDuplicates = dispose),
    );
    onImportDates((payload) => applyCandidateDates(payload, importGridView.sort)).then(
      (dispose) => (unlistenDates = dispose),
    );
    onImportScanProgress(applyScanProgress).then((dispose) => (unlistenScan = dispose));
    listAvailableStyles()
      .then((rows) => {
        styles = rows || [];
        // A stored default naming a deleted style shows as none but would be
        // carried; drop it. Only a successful load decides.
        if (applyStyleId && !styles.some((style) => style.id === applyStyleId)) {
          applyStyleId = '';
          if (!rememberInWorkspace({ style_id: '' })) setImportApplyStyle('');
        }
      })
      .catch(() => (styles = []));
    return () => {
      window.removeEventListener('redlnx:open-import', openListener);
      window.removeEventListener('redlnx:media-inserted', mediaListener);
      window.removeEventListener('beforeunload', exitListener);
      unlistenJob?.();
      unlistenDuplicates?.();
      unlistenDates?.();
      unlistenScan?.();
    };
  });

  $effect(() => {
    if (!importIngress.open) return;
    return () => cancelScan();
  });

  $effect(() => {
    const sort = importGridView.sort;
    untrack(() => void reorderCandidates(sort));
  });

  $effect(() => {
    if (!importIngress.open) return;
    let disposed = false;
    let unlistenDrop;
    listen('tauri://drag-drop', (event) => {
      const paths = event?.payload?.paths || [];
      if (!paths.length) return;
      sourceLabel = paths[0] || '';
      void openPaths(paths);
    }).then((dispose) => {
      if (disposed) dispose();
      else unlistenDrop = dispose;
    });
    return () => {
      disposed = true;
      unlistenDrop?.();
    };
  });

  function openViewer(index) {
    viewerIndex = index;
  }

  function flagTarget() {
    return availableItems[viewerIndex ?? cursor] ?? null;
  }

  $effect(() => {
    if (!importIngress.open) return;
    const open = () => importIngress.open;
    const enabled = () => Boolean(flagTarget()) && !importPreflight.selectingDay;
    const cleanups = [
      ...FLAG_SHORTCUTS.map(([id, flag]) =>
        registerShortcutHandler(id, {
          when: open,
          enabled,
          run: () => setCandidateFlag(flagTarget()?.path, flag),
        }),
      ),
      registerShortcutHandler('cull.selectAll', {
        when: open,
        enabled: () => Boolean(importPreflight.id) && !importPreflight.selectingDay,
        run: () => selectAllCandidates(true),
      }),
      registerShortcutHandler('global.dismiss', {
        when: open,
        enabled: () => !starting && !helpOpen && !clash,
        run: () => {
          if (viewerIndex !== null) viewerIndex = null;
          else closeModal();
        },
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });

  function formatBytes(bytes) {
    const gb = bytes / (1024 * 1024 * 1024);
    if (gb >= 1) return t('catalog.importSizeGb', { value: gb.toFixed(2) });
    return t('catalog.importSizeMb', { value: (bytes / (1024 * 1024)).toFixed(1) });
  }

  async function chooseDestination() {
    try {
      const startDir = destination.trim() || librarySettings.importDestination;
      const selectedFolderPath = await selectFolder(startDir);
      if (selectedFolderPath) {
        destination = selectedFolderPath;
        if (!rememberInWorkspace({ import_dir: selectedFolderPath })) setImportDestination(selectedFolderPath);
      }
    } catch (failure) {
      error = String(failure);
    }
  }

  async function suppressDevice() {
    if (!deviceId) return;
    try {
      await suppressMediaDevice(deviceId);
      deviceId = '';
      showToast(t('catalog.mediaDoNotShowAgain'), 'success');
    } catch (failure) {
      error = String(failure);
    }
  }

  // Resolves true (merge), false (keep both) or null (the import is not started).
  function askClash(found) {
    return new Promise((resolve) => (clash = { ...found, resolve }));
  }

  function answerClash(answer) {
    const pending = clash;
    clash = null;
    pending?.resolve(answer);
  }

  function reportWork(work) {
    if (work.error) {
      showToast(t('catalog.importWorkFailed', { error: work.error }), 'error', { persistent: true });
      return;
    }
    if (work.collections || work.workspaces) {
      showToast(
        t('catalog.importWorkDone', { collections: work.collections, workspaces: work.workspaces }),
        'success',
      );
    }
    if (work.developedHereToo) {
      showToast(t('catalog.importWorkExternal', { count: work.developedHereToo }), 'info');
    }
  }

  async function startImport() {
    if (!canStart) return;
    const mergeWorkspaces = [];
    for (const found of importPreflight.work?.clashes || []) {
      const answer = await askClash(found);
      if (answer === null) return;
      if (answer) mergeWorkspaces.push(found.incomingId);
    }
    starting = true;
    error = '';
    try {
      const effectiveCollection = collectionId || null;
      const jobId = await libraryImportStart({
        preflightId: importPreflight.id,
        selection: selectionPayload(),
        grading: gradingPayload(),
        mode,
        destination: mode === 'inplace' ? null : destination,
        collectionId: effectiveCollection,
        skipDuplicates,
        mergeWorkspaces,
      });
      const template = iptcTemplate(librarySettings.importIptcTemplate);
      if (template && jobId) pendingIptc.set(jobId, $state.snapshot(template.fields));
      if (applyStyleId && jobId) pendingApply.set(jobId, applyStyleId);
      if (autoCull && jobId) pendingCull.add(jobId);
      const landing = mode === 'inplace' ? sourceScope : destination.trim();
      const remembered = rememberInWorkspace({
        import_collection_id: effectiveCollection,
        style_id: applyStyleId,
        ...(mode !== 'inplace' && { import_dir: destination }),
      });
      setImportDefaults(mode, remembered ? librarySettings.importCollectionId : effectiveCollection || '');
      if (!remembered) {
        if (mode !== 'inplace') setImportDestination(destination);
        setImportApplyStyle(applyStyleId);
      }
      forgetSelection();
      cancelScan();
      clearPreflight();
      importIngress.open = false;
      // Land on the import's own scope right away, so the live refresh fills a
      // view of just these photos instead of the whole library.
      if (jobId && effectiveCollection) openLibraryCollection(effectiveCollection);
      else if (jobId && landing) {
        openLibraryFolder(landing);
        pendingLanding.set(jobId, catalogPath(landing));
      }
      if (jobId) importRun = { jobId, progress: null, background: false };
    } catch (failure) {
      error = String(failure);
    } finally {
      starting = false;
    }
  }
</script>

{#if importIngress.open}
  <div class="import-overlay" role="presentation">
    <div
      class="import-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="import-modal-title"
      data-shortcut-context="cull"
      tabindex="-1"
    >
      <header class="import-header">
        <div>
          <h2 id="import-modal-title">{t('catalog.importModalTitle')}</h2>
        </div>
        <CloseButton label={t('common.close')} disabled={starting} onclick={closeModal} />
      </header>

      <div class="import-workspace">
        <ImportSourceTree
          {sourceLabel}
          {sourceCapacity}
          {deviceId}
          selectedPath={selectedFolder}
          onfolder={chooseFolder}
          onbrowse={browseSources}
          onsuppress={suppressDevice}
        />

        <ImportGrid
          items={availableItems}
          selectedOf={isCandidateSelected}
          rejected={importPreflight.rejected}
          gradingOf={candidateGrading}
          ongrading={setCandidateGrading}
          thumbUrl={thumbOf}
          folder={sourceScope}
          totalCount={importPreflight.availableCount}
          failedCount={importPreflight.failedCount}
          cloudOnlyCount={importPreflight.cloudOnlyCount}
          loading={importPreflight.loading}
          selectingDay={importPreflight.selectingDay}
          found={importPreflight.found}
          hasPreflight={Boolean(importPreflight.id)}
          active={viewerIndex === null}
          {cursor}
          ontoggle={toggleCandidate}
          onvisible={requestThumb}
          onall={() => selectAllCandidates(true)}
          onnone={() => selectAllCandidates(false)}
          onday={selectCandidateDay}
          oncursor={(index) => (cursor = index)}
          onpreview={openViewer}
          onflag={setCandidateFlag}
          onrange={selectCandidateRange}
          onmore={() => loadMoreCandidates(importGridView.sort)}
          oncancel={cancelScan}
          onbrowse={browseSources}
          onhelp={() => (helpOpen = true)}
        />

        <div class="import-options" class:idle={!importPreflight.id}>
          <ImportDestination
          {mode}
          {destination}
          {destinationMissing}
          {collections}
          {collectionId}
          duplicateCount={duplicatesSelected}
          duplicatesPending={importPreflight.duplicatesPending}
          movedCount={importPreflight.movedCount}
          {skipDuplicates}
          {styles}
          {applyStyleId}
          {autoCull}
          iptcTemplates={iptcTemplates.list}
          iptcTemplate={iptcTemplate(librarySettings.importIptcTemplate)?.name ?? ''}
          oniptctemplate={setImportIptcTemplate}
          onmode={(value) => (mode = value)}
          ondestination={(value) => (destination = value)}
          onpickdestination={chooseDestination}
          oncollection={(value) => (collectionId = value)}
          oncreatecollection={createCollection}
          onduplicates={(value) => (skipDuplicates = value)}
          onapplystyle={(value) => (applyStyleId = value)}
          onautocull={(value) => (autoCull = value)}
          />
        </div>
      </div>

      <footer class="import-footer">
        <div class="import-estimate">
          <strong>{t('catalog.importEstimate')}</strong>
          <span>
            {t('catalog.importEstimateValue', {
              count: selectedCount,
              size: formatBytes(selectedBytes),
            })}
          </span>
          {#if carried}<small>{carried}</small>{/if}
        </div>
        {#if error || importPreflight.error}<span class="import-footer-error">{error || importPreflight.error}</span>{/if}
        <div class="import-footer-actions">
          <Button variant="ghost" disabled={starting} onclick={closeModal}>
            {t('catalog.importCancel')}
          </Button>
          <Button variant="primary" disabled={!canStart} onclick={startImport}>
            {starting ? t('catalog.importStarting') : importPreflight.selectingDay ? t('catalog.importSelectingDay') : t('catalog.importAction')}
          </Button>
        </div>
      </footer>
    </div>
  </div>

  <ImportViewerModal
    open={viewerIndex !== null}
    items={availableItems}
    index={viewerIndex ?? 0}
    flag={candidateFlag(availableItems[viewerIndex ?? 0]?.path)}
    grading={candidateGrading(availableItems[viewerIndex ?? 0]?.path)}
    ongrading={(change) => setCandidateGrading(flagTarget()?.path, change)}
    onflag={(flag) => setCandidateFlag(flagTarget()?.path, flag)}
    placeholderFor={thumbOf}
    onclose={() => (viewerIndex = null)}
    onnavigate={(next) => {
      viewerIndex = next;
      cursor = next;
    }}
  />
{/if}

<ImportHelpModal open={helpOpen} onclose={() => (helpOpen = false)} />

<EditDialog
  open={Boolean(clash)}
  title={t('catalog.importClashTitle', { name: clash?.name || '' })}
  compact
  onclose={() => answerClash(null)}
>
  <p class="import-clash">{t('catalog.importClashBody')}</p>
  {#snippet footer()}
    <Button variant="ghost" onclick={() => answerClash(false)}>{t('catalog.importClashKeep')}</Button>
    <Button variant="primary" onclick={() => answerClash(true)}>{t('catalog.importClashMerge')}</Button>
  {/snippet}
</EditDialog>

<LibraryWorkspaceTransferModal task={transfer} onclose={() => (transfer = null)} />

<AutoCullDialog report={cullReport} paths={cullPaths} onclose={() => (cullReport = null)} />

<ImportProgressModal
  open={Boolean(importRun && !importRun.background)}
  progress={importRun?.progress}
  onbackground={() => importRun && (importRun = { ...importRun, background: true })}
  onreopen={() => importRun && (importRun = { ...importRun, background: false })}
  onpause={() => libraryImportPause().catch((failure) => showToast(String(failure), 'error'))}
  onresume={() =>
    libraryImportResume(importRun?.jobId).catch((failure) => showToast(String(failure), 'error'))}
/>

<style>
  .import-overlay {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 1);
    display: grid;
    padding: var(--space-md);
    place-items: center;
    background: var(--modal-scrim);
  }

  .import-modal {
    display: grid;
    width: min(calc(var(--space-xl) * 64), calc(100vw - var(--space-xl)));
    height: min(calc(var(--space-xl) * 38), calc(100vh - var(--space-xl)));
    grid-template-rows: auto minmax(0, 1fr) auto;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    color: var(--text);
    font-family: var(--mono);
    overflow: hidden;
  }

  .import-header,
  .import-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    padding: var(--space-sm) var(--space-md);
    background: var(--bg-elevated);
  }

  .import-header {
    border-bottom: 1px solid var(--border);
  }

  .import-estimate strong {
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .import-header h2 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
  }

  .import-options {
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    min-height: 0;
    min-width: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }

  .import-options.idle {
    opacity: 0.4;
    pointer-events: none;
  }

  .import-workspace {
    display: grid;
    min-height: 0;
    grid-template-columns:
      minmax(calc(var(--space-xl) * 6), calc(var(--space-xl) * 8))
      minmax(calc(var(--space-xl) * 10), 1fr)
      minmax(calc(var(--space-xl) * 8), calc(var(--space-xl) * 10));
  }

  .import-footer {
    border-top: 1px solid var(--border);
  }

  .import-estimate {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }

  .import-estimate span {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .import-estimate small {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .import-clash {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-sm);
  }

  .import-footer-error {
    flex: 1;
    overflow: hidden;
    color: var(--error);
    font-size: var(--fs-xs);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .import-footer-actions {
    display: flex;
    gap: var(--space-2xs);
  }

  @media (max-width: 68rem) {
    .import-workspace {
      grid-template-columns: minmax(calc(var(--space-xl) * 5), 1fr) 2fr;
      grid-template-rows: minmax(0, 1fr) auto;
    }

    .import-options {
      grid-column: 1 / -1;
      max-height: calc(var(--space-xl) * 7);
    }

    .import-workspace :global(.import-destination) {
      border-top: 1px solid var(--border);
      border-left: 0;
    }
  }
</style>
