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
  // Develop filmstrip of the open photo's scope. Contents come from the edit
  // context, never from the tray marks (lib/tray-selection.svelte.js): the
  // library selection doubles as the list, so marking would rewrite the strip
  // under the cursor. The filter goes into the catalog query, so it covers the
  // whole scope and re-seeds from offset 0.
  import { tick, untrack } from 'svelte';
  import { librarySelectionStore } from './lib/library-selection-bridge.js';
  import {
    invoke,
    librarySearch,
    libraryScopePosition,
    libraryPreviewLarge,
    libraryPreviewLargeUrl,
    libraryThumbnail,
    libraryThumbnailUrl,
    previewVariantId,
  } from './lib/library-bridge.js';
  import {
    FILMSTRIP_PAGE_SIZE,
    filmstripFacets,
    filmstripNeighbours,
    filmstripPageRequest,
    filmstripRowIndex,
    filmstripRowKey,
    isPagedScope,
    mergeFilmstripAssets,
    reuseFilmstripCells,
    isFilmstripCopy,
    reuseFilmstripGroups,
    sortFilmstripAssets,
  } from './lib/filmstrip-scope.js';
  import { coreStore, manualEdit, photoEdit } from './lib/store-bridge.js';
  import { beginPointerDrag } from './lib/pointer-drag.js';
  import { scrollStripOnWheel } from './lib/wheel-scroll.js';
  import { t } from './lib/i18n.js';
  import { keyboardCaptured, registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { openContextMenu } from './lib/context-menu.svelte.js';
  import {
    activeVariant,
    askDeleteVariant,
    chooseVariant,
    hasUnsavedAdjustments,
    openVariantPrompt,
    requestVariant,
    saveActiveVariant,
    variantState,
  } from './lib/photo-variants.svelte.js';
  import { photoMenu } from './lib/context-menu-rows.js';
  import { showDevelopPhoto } from './lib/second-window.svelte.js';
  import { canEditExternally, editExternally, externalEditEntries } from './lib/external-editor.svelte.js';
  import { openIptcEditor } from './lib/iptc.svelte.js';
  import { openPhotoRename } from './lib/photo-rename.svelte.js';
  import { atPathsNow, onPhotosMoved } from './lib/moved-photos.js';
  import { openPrintSheet } from './lib/print-sheet.svelte.js';
  import { isEditablePhoto, photoMenuTargets } from './lib/library/photo-menu.js';
  import {
    canMergePhotos,
    canStackPhotos,
    createStack,
    isMergeRole,
    isPairRole,
    mergeHdr,
    mergePanorama,
    mergeStacks,
    setMergeStacked,
  } from './lib/library/photo-merge.js';
  import LibraryMergeStack from './molecules/LibraryMergeStack.svelte';
  import { revealInFileManager } from './lib/reveal-action.js';
  import { bumpLibraryData, gradedAssets, gradingOf } from './lib/library/library-filter.svelte.js';
  import { setSelected } from './lib/library/library-selection.svelte.js';
  import { loadCompleteAssetScope } from './lib/library/scoped-assets.js';
  import { deleteReportLine } from './lib/library/delete-report.js';
  import { PHOTO_SORT_OPTIONS, parsePhotoSort } from './lib/library/photo-sort.js';
  import {
    commonGrading,
    gradingChange,
    saveAssetGrading,
    toggledGrading,
  } from './lib/library/library-grading.js';
  import ColumnResizeHandle from './atoms/ColumnResizeHandle.svelte';
  import FilmstripBar from './molecules/FilmstripBar.svelte';
  import FilmstripCell from './molecules/FilmstripCell.svelte';
  import { ensureFavouritePhotos, isFavouritePhoto, toggleFavouritePhoto } from './lib/library/favourite-photos.svelte.js';
  import LibraryDeleteFromDiskModal from './molecules/LibraryDeleteFromDiskModal.svelte';
  import PasteSettingsModal from './molecules/PasteSettingsModal.svelte';
  import {
    clearTraySelection,
    extendTraySelection,
    isTraySelected,
    pruneTraySelection,
    restoreTraySelection,
    selectTrayAssets,
    setTrayAnchor,
    toggleTraySelected,
    traySelectionAssets,
    traySelectionCount,
    traySelectionSnapshot,
    updateTrayAssets,
  } from './lib/tray-selection.svelte.js';
  import { isSideDock, trayDock } from './lib/tray-dock.svelte.js';
  import { setTrayScope } from './lib/tray-scope.svelte.js';
  import { createTrayLayout } from './lib/tray-layout.svelte.js';
  import { createFilmstripPaste } from './lib/filmstrip-paste.svelte.js';
  import {
    matchesTrayFilter,
    trayFilter,
    trayFilterActive,
    trayFilterFacets,
  } from './lib/tray-filter.svelte.js';
  import { prefetchNeighbours } from '../../features/manual-edit/renderSession.js';
  import { denoiseHoldRelease, denoisePrecomputeProbe } from './lib/jobs-bridge.js';
  import { jobsStore } from './lib/jobs-store.svelte.js';
  import { startAiDenoisePreparation } from './lib/ai-denoise-prepare.js';
  import { denoiseTimeLabel } from './lib/denoise-estimate.js';
  import Modal from './molecules/Modal.svelte';
  import { showToast } from '../../shared/toast.js';
  import { userMessage } from '../../shared/user-error.js';

  const GRADING_SHORTCUTS = [
    ['develop.rating0', 'rating', 0],
    ['develop.rating1', 'rating', 1],
    ['develop.rating2', 'rating', 2],
    ['develop.rating3', 'rating', 3],
    ['develop.rating4', 'rating', 4],
    ['develop.rating5', 'rating', 5],
    ['develop.colorRed', 'color', 1],
    ['develop.colorYellow', 'color', 2],
    ['develop.colorGreen', 'color', 3],
    ['develop.colorBlue', 'color', 4],
    ['develop.pick', 'flag', 1],
    ['develop.reject', 'flag', -1],
    ['develop.unflag', 'flag', 0],
  ];

  let { onresizestart, onresizeend, onsettle, mood = false } = $props();
  let tray = $state(null);
  const sizing = createTrayLayout({
    element: () => tray,
    onsettle: () => onsettle?.(),
    onresizeend: () => onresizeend?.(),
  });
  const layout = sizing.layout;
  let resizing = $state(false);
  const side = $derived(isSideDock(trayDock.position));
  let thumbRevision = $state(0);
  let strip = $state(null);
  let activeEl = $state(null);
  let observer = $state(null);
  let pagedAssets = $state([]);
  let total = $state(0);
  let totalKnown = $state(false);
  let beforeOffset = $state(0);
  let afterOffset = $state(0);
  let loadingBefore = $state(false);
  let loadingAfter = $state(false);
  let gradingBusy = $state(false);
  let selectingAll = false;
  let deleteOpen = $state(false);
  let deleteTargets = $state([]);
  let navigationPath = $state(null);
  let committedPath = null;
  let seededContext = null;
  let seededFilter = -1;
  const sortOptions = PHOTO_SORT_OPTIONS.filter((option) => !['relevance:desc', 'random:desc'].includes(option.value));
  // The strip's own order is a preference: it outlives the edit context and the session.
  const FILMSTRIP_SORT_KEY = 'redlnx.manualEdit.filmstripSort';
  function storedFilmstripSort() {
    try {
      const value = localStorage.getItem(FILMSTRIP_SORT_KEY) || '';
      return sortOptions.some((option) => option.value === value) ? value : '';
    } catch {
      return '';
    }
  }
  let sortOverride = $state(storedFilmstripSort());
  let pageRevision = 0;
  const pending = new Set();
  // A failed thumbnail is asked again after this long, on its next sighting.
  const FAILED_RETRY_MS = 60_000;
  const failed = new Map();
  const recentlyFailed = (key) => Date.now() - (failed.get(key) ?? -Infinity) < FAILED_RETRY_MS;
  const observed = new Map();
  const pageDirections = new Map();
  // Read once, not per cell: the store republishes on every slider tick.
  const openPhotoPath = $derived(photoEdit.photoPath || null);
  const activeVariantId = $derived(photoEdit.activeVariantId || null);
  const selected = $derived(Object.values($librarySelectionStore.assets));
  const scope = $derived($librarySelectionStore.editContext?.scope || null);
  const paged = $derived(isPagedScope(scope));
  const loaded = $derived(paged ? pagedAssets : sortFilmstripAssets(
    selected.length ? selected : pagedAssets, sortOverride ? parsePhotoSort(sortOverride) : null,
  ));
  let previousCells = [];
  let previousGroups = [];
  // Cell number = place in the scope (page offset + row), matching the counter.
  // A photo re-graded out of a live filter stays until the next re-seed.
  const cells = $derived.by(() => {
    previousCells = reuseFilmstripCells(
      loaded,
      paged ? beforeOffset : 0,
      (asset) =>
        !trayFilterActive() || matchesTrayFilter(asset) || asset.path === navigationPath,
      previousCells,
    );
    return previousCells;
  });
  const assets = $derived(cells.map((cell) => cell.asset));
  const denoiseCurrentPath = $derived(jobsStore.denoiseCurrentPath ??
    (jobsStore.rows.find((row) => row.def.key === 'denoise-precompute')?.progress?.currentPath || ''));
  const foregroundNrPending = $derived(Boolean(photoEdit.denoisePending));
  const DENOISE_PROMPT_CLOSED = { open: false, path: '', paths: [], scope: '', key: '' };
  let denoisePrompt = $state(DENOISE_PROMPT_CLOSED);
  let denoisePromptBusy = $state(false);
  let denoiseNeverAsk = $state(false);
  let denoiseProbeBusy = $state(false);
  let denoiseScope = '';
  let denoiseScopeGeneration = 0;
  // Per session, by scope (or by photo outside one): asked once, and a Start
  // there lets its other photos run on open.
  const denoiseAsked = new Set();
  const denoiseConfirmed = new Set();
  const DENOISE_SUPPRESSED_KEY = 'redlnx.aiDenoiseSuppressedScopes';
  // "Don't ask again" keys on the collection or folder, with or without its
  // descendants; older stored entries carry the longer key.
  const denoiseSuppressionKey = (key) => String(key).replace(/^folder-tree:/, 'folder:').replace(/:(true|false)$/, '');
  const denoiseSuppressed = new Set((() => {
    try {
      const stored = JSON.parse(localStorage.getItem(DENOISE_SUPPRESSED_KEY) || '[]');
      return Array.isArray(stored) ? stored.map(denoiseSuppressionKey) : [];
    } catch (_) { return []; }
  })());
  const denoiseAverageMs = $derived(jobsStore.rows.find((row) => row.def.key === 'denoise-precompute')?.progress?.averageMillisPerPhoto);
  const DENOISE_SCOPE_LIMIT = 2000;

  void ensureFavouritePhotos();

  $effect(() => {
    const pasted = () => denoiseAsked.delete(denoiseScope);
    window.addEventListener('redlnx:ai-denoise-settings-pasted', pasted);
    return () => window.removeEventListener('redlnx:ai-denoise-settings-pasted', pasted);
  });

  async function probeDenoiseScope(facets, sort, generation, openPath) {
    let offset = 0;
    let total = null;
    let found = false;
    const missing = [];
    do {
      const page = await librarySearch('', facets, FILMSTRIP_PAGE_SIZE, sort, offset, offset === 0);
      if (generation !== denoiseScopeGeneration) return null;
      if (offset === 0 && page?.total != null) total = Number(page.total);
      const rows = page?.hits || [];
      found ||= rows.some((asset) => asset.path === openPath);
      const paths = [...new Set(rows.filter((asset) =>
        isEditablePhoto(asset) && !isFilmstripCopy(asset) && asset.path,
      ).map((asset) => asset.path))];
      if (paths.length) {
        missing.push(...await denoisePrecomputeProbe(paths));
        if (generation !== denoiseScopeGeneration) return null;
      }
      const pagePhotos = new Set(rows.map((asset) => String(asset.asset_id))).size;
      offset += pagePhotos;
      if (!pagePhotos || pagePhotos < FILMSTRIP_PAGE_SIZE) break;
    } while ((total == null || offset < total) && missing.length <= DENOISE_SCOPE_LIMIT);
    // Past the limit of photos still missing the plane, the scope is not
    // offered, and nothing is said about it.
    return missing.length > DENOISE_SCOPE_LIMIT ? { paths: [], found: false } : { found, paths: missing };
  }

  // Derived, so the effect below wakes on these facts, not on every store write.
  const editingSection = $derived(['manual-edit-svelte', 'mood'].includes($coreStore.currentSection));
  const denoiseHeld = $derived(Boolean(photoEdit.denoiseHeld));
  // Sensor Denoise waits for a yes on a photo opened without it computed
  // (`denoiseHeld`). Asked only in the editor, over that photo, counting its
  // scope's photos still missing it when the photo is one of them.
  $effect(() => {
    const path = openPhotoPath;
    const held = denoiseHeld;
    const key = ['folder', 'folder-tree', 'collection'].includes(scope?.kind)
      ? `${scope.kind}:${scope.key || ''}:${scope.direct || false}` : '';
    if (key !== denoiseScope) {
      denoiseScope = key;
      denoiseScopeGeneration += 1;
      denoisePrompt = DENOISE_PROMPT_CLOSED;
    }
    if (denoisePrompt.open && (!editingSection || path !== denoisePrompt.path)) denoisePrompt = DENOISE_PROMPT_CLOSED;
    if (!held || !path || !editingSection || denoisePrompt.open || denoiseProbeBusy) return;
    if (denoiseConfirmed.has(key) || denoiseConfirmed.has(path)) {
      void denoiseHoldRelease(path).catch((error) => showToast(String(error), 'error'));
      return;
    }
    if (denoiseAsked.has(key) || denoiseAsked.has(path) ||
        (key && denoiseSuppressed.has(denoiseSuppressionKey(key)))) return;
    denoiseAsked.add(path);
    const generation = denoiseScopeGeneration;
    const probeScope = scope;
    let shown = false;
    denoiseProbeBusy = true;
    const probe = key
      ? probeDenoiseScope(filmstripFacets(probeScope), probeScope.sort || null, generation, path)
      : Promise.resolve({ found: false, paths: [] });
    void probe
      .catch((error) => {
        console.warn('[ai-denoise] collateral probe failed', error);
        return { found: false, paths: [] };
      })
      .then((result) => {
        if (!result || generation !== denoiseScopeGeneration || path !== openPhotoPath || !editingSection) return;
        const inScope = Boolean(key && result.found);
        denoisePrompt = {
          open: true,
          path,
          paths: [...new Set([path, ...(inScope ? result.paths : [])])],
          scope: probeScope?.kind === 'collection' ? 'collection' : 'folder',
          key: inScope ? key : path,
        };
        if (inScope) denoiseAsked.add(key);
        denoiseNeverAsk = false;
        shown = true;
      })
      .finally(() => {
        if (!shown) denoiseAsked.delete(path);
        denoiseProbeBusy = false;
      });
  });

  function dismissDenoisePrompt() {
    saveDenoiseSuppression();
    denoisePrompt = { ...denoisePrompt, open: false };
  }

  function saveDenoiseSuppression() {
    const { key, path } = denoisePrompt;
    if (!denoiseNeverAsk || !key || key === path) return;
    denoiseSuppressed.add(denoiseSuppressionKey(key));
    try { localStorage.setItem(DENOISE_SUPPRESSED_KEY, JSON.stringify([...denoiseSuppressed])); }
    catch (_) { /* The current session still respects the choice. */ }
  }

  async function startDenoisePrompt() {
    if (denoisePromptBusy) return;
    denoisePromptBusy = true;
    try {
      const { path, paths, key } = denoisePrompt;
      await denoiseHoldRelease(path);
      await startAiDenoisePreparation(paths.filter((other) => other !== path));
      denoiseConfirmed.add(key);
      saveDenoiseSuppression();
      denoisePrompt = { ...denoisePrompt, open: false };
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      denoisePromptBusy = false;
    }
  }
  // The count is of photos: a virtual copy is one more row, not one more photo.
  const photoCount = (rows) => new Set(rows.map((asset) => String(asset.asset_id))).size;
  const loadedPhotos = $derived(photoCount(assets));
  const displayedTotal = $derived((!paged && photoCount(selected)) || total || loadedPhotos);
  const displayedTotalKnown = $derived((!paged && selected.length > 0) || totalKnown);
  const selectableAssets = $derived(assets.filter(isEditablePhoto));
  const markedCount = $derived(traySelectionCount());
  const activeStrip = $derived(
    mood ? $coreStore.currentSection === 'mood' : $coreStore.currentSection === 'manual-edit-svelte',
  );

  async function resolveAllScopeAssets() {
    const revision = pageRevision;
    const result = paged
      ? await loadCompleteAssetScope({
          batchSize: 5000,
          fetchPage: (offset, limit) => librarySearch(
            '', { ...filmstripFacets(scope), ...trayFilterFacets() }, limit, pageSort(), offset, true,
          ),
          isCurrent: () => revision === pageRevision,
        })
      : { hits: selectableAssets };
    const seen = new Set();
    const out = [];
    for (const asset of result?.hits || []) {
      if (!isEditablePhoto(asset) || isFilmstripCopy(asset) || !asset.path || seen.has(asset.path)) continue;
      seen.add(asset.path);
      out.push(asset);
    }
    return out;
  }

  $effect(() => {
    if (!activeStrip) return;
    const count = paged ? displayedTotal : photoCount(selectableAssets);
    setTrayScope({ total: count, filtered: trayFilterActive(), resolveAll: resolveAllScopeAssets });
  });
  // The index label scales with the tray height.
  const indexSize = $derived(Math.round(Math.min(18, Math.max(10, (layout.height || 150) * 0.1))));
  const hasPhoto = $derived(Boolean(photoEdit.adjustments));
  // With nothing marked, paste lands on the open photo, merged in the store
  // (no catalog id needed, no sidecar write).
  const openTarget = $derived(
    hasPhoto && openPhotoPath
      ? { ...(assets.find((asset) => asset.path === openPhotoPath &&
          (activeVariantId ? asset.variant_id === activeVariantId : !asset.variant_kind || asset.variant_kind === 'master')) || {}),
          path: openPhotoPath, kind: 'raw',
          ...(activeVariantId ? { variant_id: activeVariantId, variant_kind: activeVariant(photoEdit)?.kind } : {}) }
      : null,
  );
  const pasteScope = $derived(
    markedCount ? traySelectionAssets() : openTarget ? [openTarget] : [],
  );
  // Tied to the edited photo, which may have no row (filter, unpaged scope,
  // opened from the console).
  const gradingTarget = $derived(markedCount > 0 || Boolean(openTarget));
  const variants = $derived(variantState.available ? photoEdit.photoVariants || [] : []);
  const pasting = createFilmstripPaste({ scope: () => pasteScope, variants: () => variants, element: () => tray });
  $effect(() => {
    const apply = () => void pasting.pasteAiDenoise();
    window.addEventListener('redlnx:ai-denoise-apply-marked', apply);
    return () => window.removeEventListener('redlnx:ai-denoise-apply-marked', apply);
  });
  const countLabel = $derived(t(
    displayedTotalKnown ? 'manualEdit.selectionTray.count' : 'manualEdit.selectionTray.countPending',
    { loaded: loadedPhotos, total: displayedTotal },
  ));
  let collapsed = $state({});
  // HDR and panorama results stand for their sources, which the scope query
  // leaves out; the badge opens them. Asked once per loaded DNG.
  let mergeSources = $state({});
  let mergeStackItems = $state([]);
  let mergeStackKind = $state('hdr');
  let mergeStackStacked = $state(true);

  function openMergeStack(asset) {
    const stack = mergeSources[asset.asset_id];
    mergeStackKind = stack.role;
    mergeStackStacked = stack.stacked;
    mergeStackItems = [asset, ...stack.sources];
  }

  async function setStacked(result, stacked) {
    try {
      await setMergeStacked(result.asset_id, stacked);
      applyStacked(result, stacked);
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  // Unstacked sources go right after their result, where the next scope query
  // puts them. Offsets count photos.
  function applyStacked(result, stacked) {
    const stack = mergeSources[result.asset_id];
    const sources = stack?.sources || [];
    const dissolved = !stacked && !isMergeRole(stack?.role);
    if (mergeStackItems[0]?.asset_id === result.asset_id) {
      if (dissolved) mergeStackItems = [];
      else mergeStackStacked = stacked;
    }
    mergeSources = { ...mergeSources, [result.asset_id]: dissolved ? null : { ...stack, stacked } };
    bumpLibraryData();
    if (!paged) return;
    const ids = new Set(sources.map((source) => String(source.asset_id)));
    const rest = pagedAssets.filter((row) => !ids.has(String(row.asset_id)));
    const left = photoCount(pagedAssets.filter((row) => ids.has(String(row.asset_id))));
    const at = rest.findLastIndex((row) => String(row.asset_id) === String(result.asset_id));
    const back = stacked || at < 0 ? [] : sources;
    pagedAssets = rest.toSpliced(at + 1, 0, ...back);
    const change = back.length - left;
    afterOffset += change;
    if (totalKnown) total += change;
  }

  // Grouped photos leave the strip behind the one clicked, with their copies.
  async function groupStack(top, photos) {
    try {
      await createStack(top, photos);
    } catch (error) {
      showToast(String(error), 'error');
      return;
    }
    const ids = new Set(photos.map((photo) => String(photo.asset_id)));
    ids.delete(String(top.asset_id));
    if (paged) {
      const left = photoCount(pagedAssets.filter((row) => ids.has(String(row.asset_id))));
      pagedAssets = pagedAssets.filter((row) => !ids.has(String(row.asset_id)));
      afterOffset -= left;
      if (totalKnown) total -= left;
    }
    const stacks = await mergeStacks([top]).catch(() => ({}));
    mergeSources = { ...mergeSources, ...stacks };
    bumpLibraryData();
  }
  const askedStacks = new Set();
  $effect(() => {
    const unknown = assets.filter((asset) => !askedStacks.has(asset.asset_id));
    if (!unknown.length) return;
    for (const asset of unknown) askedStacks.add(asset.asset_id);
    void mergeStacks(unknown).then((stacks) => { mergeSources = { ...mergeSources, ...stacks }; }).catch(() => {});
  });

  function toggleStack(assetId) {
    collapsed = { ...collapsed, [assetId]: !collapsed[assetId] };
  }

  function variantRowsOf(base, rows, held) {
    return rows.map((variant) => {
      const before = held.get(variant.variantId);
      if (before?.variant_kind === variant.kind && before?.variant_label === variant.label) {
        return before;
      }
      return {
        ...(before || base),
        variant_id: variant.variantId,
        variant_kind: variant.kind,
        variant_label: variant.label,
      };
    });
  }

  // Write the new alternative back into the page in memory, or the stack
  // vanishes once the photo closes.
  $effect(() => {
    const path = openPhotoPath;
    const rows = variants;
    if (!path || !rows.length) return;
    untrack(() => {
      const base = pagedAssets.find((asset) => asset.path === path);
      if (!base) return;
      const held = pagedAssets
        .filter((asset) => asset.path === path)
        .map((asset) => `${asset.variant_id}:${asset.variant_label || ''}`)
        .join('|');
      const built = variantRowsOf(
        base,
        rows,
        new Map(pagedAssets.filter((asset) => asset.path === path).map((asset) => [asset.variant_id, asset])),
      );
      if (held === built.map((asset) => `${asset.variant_id}:${asset.variant_label || ''}`).join('|'))
        return;
      const next = [];
      let done = false;
      for (const asset of pagedAssets) {
        if (asset.path !== path) next.push(asset);
        else if (!done) {
          next.push(...built);
          done = true;
        }
      }
      pagedAssets = next;
    });
  });

  const groups = $derived.by(() => {
    previousGroups = reuseFilmstripGroups(cells, previousGroups);
    return previousGroups;
  });
  const gradingShown = $derived(commonGrading(gradedTargets().filter(Boolean)));

  $effect(() => {
    const photoPath = openPhotoPath;
    if (photoPath === committedPath) return;
    committedPath = photoPath;
    navigationPath = photoPath;
  });

  // The edit context keeps its identity across other selection-store changes,
  // so this guard stops a mark or a grading write from rebuilding the strip.
  $effect(() => {
    const context = $librarySelectionStore.editContext;
    const fallback = $librarySelectionStore.context;
    const revision = trayFilter.revision;
    if (context === seededContext && revision === seededFilter) return;
    seededContext = context;
    seededFilter = revision;
    untrack(() => reseed(context, fallback));
  });

  function changeSort(value) {
    sortOverride = value;
    try {
      if (value) localStorage.setItem(FILMSTRIP_SORT_KEY, value);
      else localStorage.removeItem(FILMSTRIP_SORT_KEY);
    } catch {
      void 0;
    }
    reseed($librarySelectionStore.editContext, $librarySelectionStore.context);
    if (strip) { strip.scrollLeft = 0; strip.scrollTop = 0; }
    if (paged && !totalKnown) void loadPage('after');
  }

  function reseed(context, fallback) {
    pageRevision += 1;
    loadingBefore = false;
    loadingAfter = false;
    // A filter re-queries from the start: the gallery seed is unfiltered.
    const seed = paged && (trayFilterActive() || sortOverride) ? [] : context?.seed || fallback || [];
    pagedAssets = seed.map((asset) => ({ ...asset }));
    if (paged) pruneTraySelection(pagedAssets);
    beforeOffset = seed.length ? Math.max(0, Number(context?.seedOffset) || 0) : 0;
    afterOffset = Math.max(
      beforeOffset,
      Number.isFinite(Number(context?.seedEndOffset)) && seed.length
        ? Number(context.seedEndOffset)
        : beforeOffset + seed.length,
    );
    total = seed.length ? Math.max(seed.length, Number(context?.total) || 0) : 0;
    totalKnown = seed.length ? Boolean(context?.totalKnown) : false;
    failed.clear();
    thumbRevision += 1;
  }

  function openAsset(asset) {
    if (!isEditablePhoto(asset) || !asset.path) return;
    const key = filmstripRowKey(asset);
    navigationKey = key;
    if (asset.path === openPhotoPath && asset.variant_id) {
      // The photo's variants are still being listed: the row is adopted when
      // they land instead of being refused and bouncing the arrows back.
      if (variantState.loading) {
        deferredKey = key;
        requestVariant(asset.variant_id);
        return;
      }
      void chooseVariant(asset.variant_id).then(() => {
        // A refused switch leaves the store where it was, so the arrows
        // resume from the row on screen. One still running reports itself.
        if (!variantState.busy && navigationKey === key) {
          navigationKey = manualEdit.getState().activeVariantId || '';
        }
      });
      return;
    }
    requestVariant(asset.variant_id);
    navigationPath = asset.path;
    // A copy names itself so the open adopts its settings before the first
    // render; the master opens as the photo always has.
    const variantId = asset.variant_kind && asset.variant_kind !== 'master' ? asset.variant_id : null;
    window.dispatchEvent(new CustomEvent('redlnx:develop-photo', { detail: { path: asset.path, variantId } }));
  }

  // Own menu instead of a native select, whose OS list ignores the app theme.
  function openSortMenu(event) {
    const anchor = event.currentTarget;
    const rows = [
      { value: '', label: t('manualEdit.selectionTray.currentOrder') },
      ...sortOptions.map((option) => ({ value: option.value, label: t(option.label) })),
    ].map((option) => ({
      id: `sort:${option.value || 'current'}`,
      label: option.label,
      selected: (sortOverride || '') === option.value,
      onselect: () => changeSort(option.value),
    }));
    openContextMenu({ currentTarget: anchor, preventDefault() {}, stopPropagation() {} }, [rows]);
  }

  // A photo dragged from the strip onto the viewer becomes the locked
  // reference. The click that ends the drag does not open it.
  let draggedReference = false;
  function startReferenceDrag(event, asset) {
    if (!isEditablePhoto(asset) || asset.path === openPhotoPath || !asset.asset_id) return;
    const area = document.getElementById('me-svelte-preview-area');
    if (!area) return;
    const over = (motion) => {
      const box = area.getBoundingClientRect();
      return motion.clientX >= box.left && motion.clientX < box.right
        && motion.clientY >= box.top && motion.clientY < box.bottom;
    };
    beginPointerDrag(event, {
      threshold: 8,
      onstart: () => {
        draggedReference = true;
        area.classList.add('is-reference-drop');
      },
      onmove: (motion) => area.classList.toggle('is-reference-target', over(motion)),
      onfinish: (end, { dragging, cancelled }) => {
        area.classList.remove('is-reference-drop', 'is-reference-target');
        if (!dragging) return;
        if (!cancelled && over(end)) {
          manualEdit.setReferencePhoto({ assetId: String(asset.asset_id), path: asset.path });
        }
        setTimeout(() => (draggedReference = false), 0);
      },
    });
  }

  // As in organisms/LibraryGrid.svelte: ctrl/cmd-click marks; a bare click
  // opens without clearing the marks, so its settings can be pushed onto them.
  function onItemClick(event, asset) {
    if (draggedReference) return;
    // Drop focus after a pointer click (detail > 0), or :focus-visible lights
    // this cell after the arrows move on. Keyboard activation keeps it.
    if (event.detail > 0) event.currentTarget?.blur?.();
    if (!isEditablePhoto(asset)) return;
    if (event.shiftKey) {
      extendTraySelection(selectableAssets, asset, currentAsset());
      return;
    }
    if (event.ctrlKey || event.metaKey) {
      toggleTraySelected(asset, currentAsset());
      return;
    }
    setTrayAnchor(asset);
    openAsset(asset);
  }

  // A new edit context drops marks from the previous scope (stale paste
  // targets). Marks on unloaded pages (select-all) are pruned at reseed.
  $effect(() => {
    const list = assets;
    if (paged) return;
    untrack(() => pruneTraySelection(list));
  });

  // The strip holds copies of grading rows; re-read them from the shared store.
  $effect(() => {
    if (!gradedAssets.revision) return;
    const updated = Object.values(gradedAssets.byId);
    untrack(() => reflectGrading(updated));
  });

  // Only changed rows are patched, only in their grading fields: a new array
  // re-renders every cell, and a replaced row loses its variant identity.
  function reflectGrading(updated) {
    updateTrayAssets(updated);
    const byId = new Map(
      updated.map((asset) => [String(asset.variant_id || asset.asset_id), asset]),
    );
    if (!byId.size) return;
    let changed = false;
    const next = pagedAssets.map((asset) => {
      const graded = byId.get(String(asset.variant_id || asset.asset_id));
      if (!graded) return asset;
      const fields = gradingOf(graded);
      if (
        fields.rating === asset.rating &&
        fields.pick === asset.pick &&
        fields.reject === asset.reject &&
        fields.color_label === asset.color_label
      ) {
        return asset;
      }
      changed = true;
      return { ...asset, ...fields };
    });
    if (changed) pagedAssets = next;
  }

  // An unmarked grade goes to the lit row: the store still names the previous
  // row until the open or copy switch settles.
  function gradedTargets(asset = null) {
    const marked = traySelectionAssets();
    if (asset) return marked.length && isTraySelected(asset) ? marked : [asset];
    if (marked.length) return marked;
    if (liveRow?.path === navigationPath && isEditablePhoto(liveRow)) return [liveRow];
    return openTarget ? [openTarget] : [];
  }

  async function grade(change, asset = null) {
    const targets = gradedTargets(asset).filter(Boolean);
    if (!targets.length || gradingBusy) return;
    gradingBusy = true;
    try {
      await saveAssetGrading(targets, toggledGrading(targets, change));
    } catch (error) {
      showToast(userMessage(error, t('catalog.gradingSaveFailed'), 'grading'), 'error', { persistent: true });
    } finally {
      gradingBusy = false;
    }
  }

  // A photo stacked on `sources` takes their place in the strip, as the scope
  // query will.
  function placeOver(asset, sources) {
    const ids = new Set(sources.map((source) => String(source.asset_id)));
    if (paged) {
      const first = pagedAssets.findIndex((row) => ids.has(String(row.asset_id)));
      const rest = pagedAssets.filter((row) => !ids.has(String(row.asset_id)));
      // Offsets count photos: a source's virtual copies leave with it.
      const gone = new Set(pagedAssets.filter((row) => ids.has(String(row.asset_id))).map((row) => String(row.asset_id)));
      const change = 1 - gone.size;
      pagedAssets = rest.toSpliced(first < 0 ? rest.length : first, 0, asset);
      afterOffset += change;
      if (totalKnown) total += change;
    } else if (selected.length) setSelected(asset, true);
    else pagedAssets = [...pagedAssets, asset];
  }

  // The copy handed to an outside editor: its marks and the viewer follow it,
  // unless another photo was opened while it rendered.
  function placeEditorCopy(copy, original) {
    placeOver(copy, [original]);
    const isOriginal = (row) => String(row.asset_id) === String(original.asset_id);
    const marks = traySelectionAssets();
    if (marks.some(isOriginal)) selectTrayAssets([...marks.filter((row) => !isOriginal(row)), copy]);
    if (original.path === openPhotoPath) openAsset(copy);
  }

  // A merged photo becomes the only mark and opens; the toast's restore puts
  // the marks back.
  function placeMerged(sources) {
    return (asset) => {
      const marks = traySelectionSnapshot();
      placeOver(asset, sources);
      selectTrayAssets([asset]);
      openAsset(asset);
      return () => restoreTraySelection(marks);
    };
  }

  $effect(() => onPhotosMoved((pathNow) => {
    pagedAssets = atPathsNow(pagedAssets, pathNow);
    const marked = traySelectionAssets();
    const moved = atPathsNow(marked, pathNow);
    if (moved !== marked) updateTrayAssets(moved);
    navigationPath = pathNow(navigationPath) ?? navigationPath;
  }));

  function thumbMenu(asset) {
    if (!isEditablePhoto(asset)) return null;
    const targets = photoMenuTargets(asset, traySelectionAssets());
    // The menu acts on the right-clicked row, not the active variant; the row
    // is the fallback target while the session list loads.
    const mine = asset.path === openPhotoPath;
    const row = asset.variant_id
      ? {
          variantId: asset.variant_id,
          kind: asset.variant_kind,
          label: asset.variant_label,
        }
      : null;
    const live =
      variants.find((variant) => variant.variantId === asset.variant_id) ||
      row ||
      (mine ? activeVariant() : null);
    const copy = Boolean(live) && live.kind !== 'master';
    return photoMenu({
      mergeHdr: canMergePhotos(targets) ? () => mergeHdr(targets, placeMerged(targets)) : null,
      mergePanorama: canMergePhotos(targets) ? () => mergePanorama(targets, placeMerged(targets)) : null,
      groupStack: canStackPhotos(targets) ? () => void groupStack(asset, targets) : null,
      unstackMerge: mergeSources[asset.asset_id]?.stacked ? () => void setStacked(asset, false) : null,
      unstackPair: isPairRole(mergeSources[asset.asset_id]?.role),
      restackMerge: mergeSources[asset.asset_id]?.stacked === false ? () => void setStacked(asset, true) : null,
      shortcutContext: 'develop',
      develop: asset.path === navigationPath ? null : () => openAsset(asset),
      pick: () => grade(gradingChange('flag', 1), asset),
      reject: () => grade(gradingChange('flag', -1), asset),
      unflag: () => grade(gradingChange('flag', 0), asset),
      flag: commonGrading(targets).flag,
      favourite: isFavouritePhoto(asset.asset_id),
      toggleFavourite:
        asset.asset_id && !isFilmstripCopy(asset) ? () => toggleFavouritePhoto(asset.asset_id, asset.path) : null,
      rating: commonGrading(targets).rating,
      setRating: (value) => grade(gradingChange('rating', value), asset),
      colorLabel: commonGrading(targets).color,
      setColorLabel: (value) => grade(gradingChange('color', value), asset),
      copySettings: () => void pasting.copyFrom(asset),
      pasteSettings: () => pasting.openPaste(targets),
      hasClipboard: pasting.paste.hasClipboard,
      newVariant: mine ? () => openVariantPrompt('create') : null,
      duplicateVariant: mine && live ? () => openVariantPrompt('duplicate', live) : null,
      renameVariant: mine && copy ? () => openVariantPrompt('rename', live) : null,
      saveVariant: mine && live && hasUnsavedAdjustments() ? () => void saveActiveVariant() : null,
      deleteVariant: mine && copy ? () => askDeleteVariant(live) : null,
      selectAll: selectableAssets.length ? () => void selectAll() : null,
      clearSelection: markedCount ? clearMarks : null,
      useAsReference: mine
        ? null
        : () => manualEdit.setReferencePhoto({ assetId: String(asset.asset_id), path: asset.path }),
      editIptc: () => openIptcEditor(targets),
      renamePhotos: () => openPhotoRename(targets),
      editExternally: copy ? null : externalEditEntries(targets, placeEditorCopy),
      printSheet: () => openPrintSheet(targets, resolveAllScopeAssets),
      reveal: () => revealInFileManager(asset.path),
      deleteFromDisk: targets.some((target) => !isFilmstripCopy(target)) ? () => deletePhotos(targets) : null,
      deleteCount: targets.filter((target) => !isFilmstripCopy(target)).length,
    });
  }

  // The photo developed before this one is the reference view's default.
  let developedBefore = null;
  $effect(() => {
    const path = openPhotoPath;
    const previous = developedBefore;
    developedBefore = path;
    if (!previous || previous === path) return;
    const asset = assets.find((row) => row.path === previous);
    if (asset?.asset_id) manualEdit.setReferenceCandidate({ assetId: String(asset.asset_id), path: previous });
  });

  // The row an arrow asked for (`filmstripRowIndex`), adopted from the store
  // once it settles on the photo being navigated to. `deferredKey` is a copy
  // asked for while the photo's variants were still loading.
  let navigationKey = $state('');
  let deferredKey = '';

  $effect(() => {
    const id = activeVariantId;
    if (!id || openPhotoPath !== untrack(() => navigationPath)) return;
    const asked = deferredKey;
    deferredKey = '';
    if (asked && asked !== id && untrack(() => variants).some((row) => row.variantId === asked)) {
      void chooseVariant(asked).then((switched) => {
        if (!switched && navigationKey === asked) navigationKey = manualEdit.getState().activeVariantId || '';
      });
      return;
    }
    navigationKey = id;
  });

  function currentRow() {
    const row = filmstripRowIndex(assets, {
      key: navigationKey,
      path: navigationPath,
      openPath: openPhotoPath,
      variantId: activeVariantId,
    });
    if (row >= 0 || !navigationPath) return row;
    // A merge source has no row: the arrows carry on from its result.
    return assets.findIndex((asset) =>
      mergeSources[asset.asset_id]?.sources.some((source) => source.path === navigationPath));
  }

  // The single lit row, even while all variant rows share the path.
  const liveRow = $derived(assets[currentRow()] ?? null);
  $effect(() => { if (activeStrip) showDevelopPhoto(liveRow ?? (openPhotoPath ? { path: openPhotoPath } : null)); });

  // A closed stack shows one row: the one being edited, else the photo.
  function shownRows(group) {
    if (!collapsed[group.assetId] || group.rows.length < 2) return group.rows;
    return [group.rows.find(({ asset }) => asset === liveRow) || group.rows[0]];
  }

  // The arrows walk the rows on screen, so a closed stack is one stop.
  const visibleAssets = $derived(groups.flatMap((group) => shownRows(group).map(({ asset }) => asset)));

  function visibleRow() {
    if (!liveRow) return -1;
    const at = visibleAssets.indexOf(liveRow);
    return at >= 0 ? at : visibleAssets.findIndex((asset) => asset.asset_id === liveRow.asset_id);
  }

  function currentAsset() {
    const asset = assets[currentRow()];
    return asset && isEditablePhoto(asset) ? asset : null;
  }

  // The live cell hands its anchor over for the scroll below; a cell leaving
  // clears it only if no other cell has taken over.
  function anchorCell(node) {
    activeEl = node;
    return {
      destroy() {
        if (activeEl === node) activeEl = null;
      },
    };
  }

  function stepAsset(delta) {
    const next = visibleAssets[visibleRow() + delta];
    if (next) openAsset(next);
  }

  // Keep the live row in view as the arrows move it (a virtual copy keeps the
  // path and moves only the row).
  $effect(() => {
    void liveRow;
    const anchor = activeEl;
    if (!anchor) return;
    anchor.scrollIntoView(
      side ? { block: 'center', inline: 'nearest' } : { block: 'nearest', inline: 'center' },
    );
  });

  // Prefetch only on a changed neighbour set: re-issuing bumps the backend
  // generation, drops the decode in flight and pays the settle delay again.
  let prefetchedNeighbours = '';
  $effect(() => {
    const photo = openPhotoPath;
    const list = visibleAssets;
    if (!photo) {
      prefetchedNeighbours = '';
      return;
    }
    const rows = filmstripNeighbours(list.filter(isEditablePhoto), photo, 2) ?? [];
    const neighbours = rows
      .map((asset) => asset?.path)
      .filter(Boolean);
    const key = neighbours.join('\u0000');
    if (key === prefetchedNeighbours) return;
    prefetchedNeighbours = key;
    untrack(() => void prefetchNeighbours(neighbours));
  });

  // Registered once; guards read state at keypress, so repagination never
  // churns the handlers.
  $effect(() => {
    const visible = () => Boolean(tray?.offsetParent) && !keyboardCaptured(tray);
    const cleanups = [
      registerShortcutHandler('develop.previous', {
        when: visible,
        enabled: () => visibleRow() > 0,
        run: () => stepAsset(-1),
      }),
      registerShortcutHandler('develop.next', {
        when: visible,
        enabled: () => {
          const index = visibleRow();
          return index >= 0 && index < visibleAssets.length - 1;
        },
        run: () => stepAsset(1),
      }),
      registerShortcutHandler('develop.selectAll', {
        when: visible,
        enabled: () => selectableAssets.length > 0,
        run: () => void selectAll({ toggle: true }),
      }),
      registerShortcutHandler('develop.editExternal', {
        when: visible,
        enabled: () => canEditExternally(gradedTargets().filter(Boolean)),
        run: () => void editExternally(gradedTargets().filter(Boolean), { onplaced: placeEditorCopy }),
      }),
      registerShortcutHandler('global.print', {
        when: () => activeStrip,
        enabled: () => gradedTargets().some(Boolean),
        run: () => openPrintSheet(gradedTargets().filter(Boolean), resolveAllScopeAssets),
      }),
      registerShortcutHandler('develop.newVariant', {
        when: visible,
        enabled: () => Boolean(openPhotoPath),
        run: () => openVariantPrompt('create'),
      }),
      ...GRADING_SHORTCUTS.map(([id, kind, value]) =>
        registerShortcutHandler(id, {
          when: visible,
          enabled: () => !gradingBusy && gradedTargets().filter(Boolean).length > 0,
          run: () => void grade(gradingChange(kind, value)),
        }),
      ),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });

  $effect(() => {
    const swap = (event) => {
      const id = String(event.detail?.assetId ?? '');
      const variantId = event.detail?.variantId ? String(event.detail.variantId) : '';
      failed.delete(variantId ? `${id}:${variantId}` : id);
      thumbRevision += 1;
    };
    window.addEventListener('redlnx:library-preview-updated', swap);
    return () => window.removeEventListener('redlnx:library-preview-updated', swap);
  });

  // A cell past this device size (zoomed strip, 4K screen) upscales the 360px
  // thumbnail; the viewer tier replaces it once loaded, thumbnail first.
  const LARGE_FROM_PX = 640;

  function thumbOf(asset) {
    void thumbRevision;
    const variantId = previewVariantId(asset);
    return (
      libraryPreviewLargeUrl(asset.asset_id, variantId) ||
      libraryThumbnailUrl(asset.asset_id, variantId)
    );
  }

  async function loadThumb(asset, devicePx = 0) {
    const assetId = String(asset?.asset_id ?? '');
    const variantId = previewVariantId(asset);
    const key = variantId ? `${assetId}:${variantId}` : assetId;
    if (!assetId || pending.has(key) || recentlyFailed(key)) return;
    const needThumb = !libraryThumbnailUrl(asset.asset_id, variantId);
    const needLarge =
      devicePx > LARGE_FROM_PX && !libraryPreviewLargeUrl(asset.asset_id, variantId);
    if (!needThumb && !needLarge) return;
    pending.add(key);
    try {
      if (needThumb) {
        await libraryThumbnail(asset.asset_id, 'visible', undefined, variantId);
        thumbRevision += 1;
      }
      if (needLarge) {
        await libraryPreviewLarge(asset.asset_id, 'background', undefined, variantId);
        thumbRevision += 1;
      }
    } catch (_) {
      if (!libraryThumbnailUrl(asset.asset_id, variantId)) failed.set(key, Date.now());
    } finally {
      pending.delete(key);
    }
  }

  function observe(node, asset) {
    observed.set(node, asset);
    observer?.observe(node);
    return {
      destroy() {
        observer?.unobserve(node);
        observed.delete(node);
        onScreen.delete(node);
      },
    };
  }

  // The photos on screen: background thumbnail work makes theirs first.
  const onScreen = new Set();
  let reportedOnScreen = '';
  function reportOnScreen() {
    // Manual and Mood each mount a strip; only the one on screen speaks.
    if (!tray?.offsetParent) return;
    const paths = [...new Set([...onScreen].map((node) => observed.get(node)?.path).filter(Boolean))];
    const key = paths.join('\n');
    if (key === reportedOnScreen) return;
    reportedOnScreen = key;
    void invoke('mood_visible', { paths }).catch(() => {});
  }

  function observePage(node, direction) {
    pageDirections.set(node, direction);
    observer?.observe(node);
    return {
      destroy() {
        observer?.unobserve(node);
        pageDirections.delete(node);
      },
    };
  }

  async function loadPage(direction) {
    if (!paged) return;
    const request = filmstripPageRequest(direction, {
      scope,
      beforeOffset,
      afterOffset,
      total,
      totalKnown,
    });
    if (!request) return;
    const { before, limit, offset } = request;
    const revision = pageRevision;
    if ((before && loadingBefore) || (!before && loadingAfter)) return;
    if (before) loadingBefore = true;
    else loadingAfter = true;
    const previousWidth = strip?.scrollWidth || 0;
    try {
      const response = await librarySearch(
        '',
        { ...filmstripFacets(scope), ...trayFilterFacets() },
        limit,
        pageSort(),
        offset,
        !totalKnown,
      );
      if (revision !== pageRevision) return;
      const rows = response?.hits || [];
      if (response?.total !== null && response?.total !== undefined) {
        total = Number(response.total);
        totalKnown = true;
      }
      if (before) {
        pagedAssets = mergeFilmstripAssets(rows, pagedAssets);
        beforeOffset = offset;
        await tick();
        if (strip) strip.scrollLeft += strip.scrollWidth - previousWidth;
      } else {
        pagedAssets = mergeFilmstripAssets(pagedAssets, rows);
        // The offset counts photos; a photo with copies is several rows.
        afterOffset = Math.max(afterOffset, offset + new Set(rows.map((row) => String(row.asset_id))).size);
      }
    } catch (_) {
      return;
    } finally {
      if (revision === pageRevision) {
        if (before) loadingBefore = false;
        else loadingAfter = false;
      }
    }
  }

  // A photo opened without a seed (console) is looked up in its scope and the
  // strip pages from there, so the arrows have a row to step from.
  let soughtKey = '';
  $effect(() => {
    const path = openPhotoPath;
    if (!paged || !path || liveRow || !pagedAssets.length || loadingAfter) return;
    if (totalKnown && beforeOffset === 0 && afterOffset >= total) return;
    const key = `${pageRevision}:${path}`;
    if (key === soughtKey) return;
    soughtKey = key;
    untrack(() => void seekOpenPhoto(path));
  });

  async function seekOpenPhoto(path) {
    const revision = pageRevision;
    let position = null;
    try {
      position = await libraryScopePosition({ ...filmstripFacets(scope), ...trayFilterFacets() }, pageSort(), path);
    } catch {
      return;
    }
    if (revision !== pageRevision || position === null || position === undefined || liveRow) return;
    const start = Math.max(0, position - Math.floor(FILMSTRIP_PAGE_SIZE / 2));
    pageRevision += 1;
    soughtKey = `${pageRevision}:${path}`;
    loadingBefore = false;
    loadingAfter = false;
    pagedAssets = [];
    beforeOffset = start;
    afterOffset = start;
    await loadPage('after');
  }

  function pageSort() {
    return sortOverride ? { ...parsePhotoSort(sortOverride), seed: 0 } : scope.sort || null;
  }

  // Select-all means the whole scope, not the pages scrolled into memory so
  // far; pressed again over a fully marked scope it clears the marks.
  async function selectAll({ toggle = false } = {}) {
    if (selectingAll) return;
    selectingAll = true;
    try {
      const revision = pageRevision;
      const result = paged
        ? await loadCompleteAssetScope({
            batchSize: 5000,
            fetchPage: (offset, limit) => librarySearch(
              '', { ...filmstripFacets(scope), ...trayFilterFacets() }, limit, pageSort(), offset, true,
            ),
            isCurrent: () => revision === pageRevision,
          })
        : { hits: selectableAssets };
      const list = result?.hits.filter(isEditablePhoto) ?? [];
      if (!list.length) return;
      if (toggle && list.every(isTraySelected)) clearMarks();
      else selectTrayAssets(list);
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      selectingAll = false;
    }
  }

  // Ctrl+Z restores cleared marks until a mark, edit or photo change; as the
  // newest undo handler it wins.
  let markUndo = null;
  function clearMarks() {
    if (!markedCount) return;
    const snapshot = traySelectionSnapshot();
    const state = manualEdit.getState();
    const owner = { photoPath: state.photoPath, variantId: state.activeVariantId, adjustments: state.adjustments };
    clearTraySelection();
    forgetMarkUndo();
    markUndo = registerShortcutHandler('develop.undo', {
      when: () => Boolean(tray?.offsetParent) && !keyboardCaptured(tray),
      enabled: () => {
        const now = manualEdit.getState();
        return !traySelectionCount() && now.photoPath === owner.photoPath &&
          now.activeVariantId === owner.variantId && now.adjustments === owner.adjustments;
      },
      run: () => {
        forgetMarkUndo();
        restoreTraySelection(snapshot);
      },
    });
  }

  function forgetMarkUndo() {
    markUndo?.();
    markUndo = null;
  }

  $effect(() => {
    if (markedCount) untrack(forgetMarkUndo);
  });

  $effect(() => forgetMarkUndo);

  // Library hold-to-confirm. A photo row deletes the file and all its copies;
  // the open photo's virtual copy is removed as a copy only.
  function deletePhotos(targets) {
    const seen = new Set();
    const photos = targets.filter((asset) => {
      const id = String(asset?.asset_id ?? '');
      if (!id || isFilmstripCopy(asset) || seen.has(id)) return false;
      seen.add(id);
      return true;
    });
    if (photos.length) {
      deleteTargets = photos;
      deleteOpen = true;
      return;
    }
    const copy = targets.length === 1 && isFilmstripCopy(targets[0]) && targets[0].path === openPhotoPath
      ? targets[0]
      : null;
    if (copy) {
      askDeleteVariant(variants.find((variant) => variant.variantId === copy.variant_id) ||
        { variantId: copy.variant_id, kind: copy.variant_kind, label: copy.variant_label });
    }
  }

  function onDeleted(report) {
    showToast(deleteReportLine(report), report.stopped ? 'warning' : 'success');
    bumpLibraryData();
    if (report.stopped) return;
    const gone = new Set(deleteTargets.map((asset) => String(asset.asset_id)));
    const isGone = (asset) => gone.has(String(asset.asset_id));
    if (assets.some((asset) => isGone(asset) && asset.path === openPhotoPath)) {
      const row = currentRow();
      const next = assets.slice(row + 1).find((asset) => !isGone(asset) && isEditablePhoto(asset)) ||
        assets.slice(0, Math.max(0, row)).reverse().find((asset) => !isGone(asset) && isEditablePhoto(asset));
      if (next) openAsset(next);
    }
    for (const asset of selected) if (isGone(asset)) setSelected(asset, false);
    pagedAssets = pagedAssets.filter((asset) => !isGone(asset));
    if (totalKnown) total = Math.max(0, total - gone.size);
    pruneTraySelection(traySelectionAssets().filter((asset) => !isGone(asset)));
  }

  // Esc and Delete reach the marks only after the whole dispatch, when no
  // menu, popover, tool or mask stack took the key.
  $effect(() => {
    const onKey = (event) => {
      if (event.repeat || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
      if (event.key !== 'Escape' && event.key !== 'Delete') return;
      if (event.target instanceof Element &&
        event.target.closest('input, textarea, select, [contenteditable="true"], [role="textbox"]')) return;
      setTimeout(() => {
        if (event.defaultPrevented || !tray?.offsetParent || keyboardCaptured(tray)) return;
        if (event.key === 'Escape') clearMarks();
        else deletePhotos(gradedTargets());
      });
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  // After a seek or scope change, fetch the page at the offsets even while
  // closed; once per offset so an empty answer cannot loop.
  let unfetchedTried = '';
  $effect(() => {
    if (!paged) return;
    const unfetched = !pagedAssets.length && !(totalKnown && afterOffset >= total);
    if (totalKnown && !unfetched) return;
    if (unfetched) {
      const key = `${pageRevision}:${afterOffset}`;
      if (key === unfetchedTried) return;
      unfetchedTried = key;
    }
    untrack(() => void loadPage('after'));
  });

  // A closed strip has no sentinel scrolling into view: the rows the arrows
  // reach next are paged in as the live row nears either end, once per
  // offsets so an empty answer cannot loop.
  let closedPagedAt = '';
  $effect(() => {
    if (!paged || layout.open) return;
    const row = visibleRow();
    const after = row >= 0 && row >= visibleAssets.length - 3;
    const before = row >= 0 && row <= 2;
    if (!after && !before) return;
    const key = `${pageRevision}:${beforeOffset}:${afterOffset}`;
    if (key === closedPagedAt) return;
    closedPagedAt = key;
    untrack(() => {
      if (after) void loadPage('after');
      if (before) void loadPage('before');
    });
  });

  // Keyed on the scroll container, which is created with the first photo: an
  // observer built at mount would root on the viewport.
  $effect(() => {
    const root = strip;
    const instance = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (observed.has(entry.target)) {
            if (entry.isIntersecting) onScreen.add(entry.target);
            else onScreen.delete(entry.target);
          }
          if (!entry.isIntersecting) continue;
          const direction = pageDirections.get(entry.target);
          // Scrolling pages a strip on screen only; a closed one pages from the arrows.
          if (direction) {
            if (layout.open) void loadPage(direction);
          } else {
            const { width, height } = entry.boundingClientRect;
            void loadThumb(
              observed.get(entry.target),
              Math.max(width, height) * (globalThis.devicePixelRatio || 1),
            );
          }
        }
        reportOnScreen();
      },
      { root },
    );
    for (const node of [...observed.keys(), ...pageDirections.keys()]) instance.observe(node);
    observer = instance;
    return () => {
      instance.disconnect();
      if (observer === instance) observer = null;
    };
  });

</script>

<section
  bind:this={tray}
  class="selection-tray dock-{trayDock.position}"
  class:open={layout.open}
  class:is-docking={trayDock.dragging}
  class:is-resizing={resizing}
  style:--selection-tray-height={layout.height ? `${layout.height}px` : undefined}
  style:--tray-index-fs={`${indexSize}px`}
  ontransitionend={sizing.settle}
>
  {#if layout.open}
    <span class="selection-resize">
      <ColumnResizeHandle
        axis={side ? 'x' : 'y'}
        invert={trayDock.position === 'right'}
        grip
        value={layout.height ?? layout.limits.minimum}
        min={layout.limits.minimum}
        max={layout.limits.maximum}
        defaultValue={Math.round(sizing.space('--space-xl', 35) * 4.25)}
        label={t('manualEdit.selectionTray.resize')}
        onstart={() => {
          resizing = true;
          onresizestart?.();
        }}
        onpress={sizing.toggle}
        oninput={(value) => (layout.height = value)}
        oncommit={(value) => {
          resizing = false;
          sizing.commitHeight(value);
        }}
      />
    </span>

    <FilmstripBar
      {side}
      docking={trayDock.dragging}
      {countLabel}
      sortLabel={sortOverride ? t(sortOptions.find((option) => option.value === sortOverride)?.label ?? '') : ''}
      grading={gradingTarget ? gradingShown : null}
      {gradingBusy}
      {markedCount}
      {hasPhoto}
      hasClipboard={pasting.paste.hasClipboard}
      canPaste={pasting.canPaste()}
      pasteBusy={pasting.paste.busy}
      ondockstart={sizing.beginDock}
      ondockmove={sizing.moveDock}
      ondockend={sizing.endDock}
      ondockkey={sizing.dockKey}
      onsort={openSortMenu}
      ongrade={(change) => void grade(change)}
      onclear={clearMarks}
      oncopy={pasting.copyActive}
      onpaste={pasting.pasteDirect}
      onpasteoptions={() => pasting.openPaste(pasteScope)}
      {mood}
    />
  {:else}
    <!-- Open, the strip closes from its resize grip; closed, the sliver left of
         it is the way back in. -->
    <button
      class="selection-toggle"
      type="button"
      aria-expanded="false"
      aria-label={t('manualEdit.selectionTray.show')}
      onclick={sizing.toggle}
    >
      <svg class="chevron" viewBox="0 0 16 16" aria-hidden="true">
        <path d="m4 10 4-4 4 4" />
      </svg>
      <span class="selection-count">{countLabel}</span>
    </button>
  {/if}

  <div class="selection-content" inert={!layout.open} aria-hidden={!layout.open}>
    {#if assets.length}
      <div class="selection-strip" bind:this={strip} onwheel={(event) => scrollStripOnWheel(event, strip)}>
        {#if paged && beforeOffset > 0}
          <span class="page-sentinel" use:observePage={'before'} aria-hidden="true"></span>
        {/if}
        {#each groups as group (group.assetId)}
          {@const open = !collapsed[group.assetId] && group.rows.length > 1}
          <div class="stack-group" class:open>
            {#each shownRows(group) as { asset, n }, index (asset.variant_id || asset.asset_id)}
              <FilmstripCell
                {asset}
                {n}
                stack={index === 0 ? group.rows.length : 0}
                merge={index === 0 ? mergeSources[asset.asset_id] : null}
                onmerge={() => openMergeStack(asset)}
                expanded={!collapsed[asset.asset_id]}
                live={asset === liveRow}
                marked={isTraySelected(asset)}
                thumb={thumbOf(asset)}
                denoiseLoading={(!isFilmstripCopy(asset) && asset.path === denoiseCurrentPath) ||
                  (asset === liveRow && foregroundNrPending)}
                {side}
                stacked={open}
                anchor={anchorCell}
                {observe}
                onpointerdown={(event) => startReferenceDrag(event, asset)}
                onclick={(event) => onItemClick(event, asset)}
                oncontextmenu={(event) => openContextMenu(event, thumbMenu(asset))}
                ontogglestack={() => toggleStack(asset.asset_id)}
              />
            {/each}
          </div>
        {/each}
        {#if paged && (!totalKnown || afterOffset < total)}
          <span class="page-sentinel" use:observePage={'after'} aria-hidden="true"></span>
        {/if}
      </div>
    {:else if trayFilterActive()}
      <p class="selection-empty">{t('manualEdit.selectionTray.filterEmpty')}</p>
    {/if}
  </div>
</section>

<LibraryDeleteFromDiskModal
  open={deleteOpen}
  targets={deleteTargets}
  onclose={() => (deleteOpen = false)}
  onapplied={onDeleted}
/>

<LibraryMergeStack items={mergeStackItems} kind={mergeStackKind} stacked={mergeStackStacked}
  onstacked={(stacked) => applyStacked(mergeStackItems[0], stacked)} onclose={() => { mergeStackItems = []; }}
  onopen={(asset) => { mergeStackItems = []; openAsset(asset); }} />

<PasteSettingsModal
  open={pasting.paste.open}
  mode={pasting.paste.mode}
  targetCount={pasting.paste.targets.length}
  busy={pasting.paste.busy}
  report={pasting.paste.report}
  onconfirm={pasting.confirm}
  oncancel={pasting.close}
/>

<Modal
  open={denoisePrompt.open}
  usePortal
  variant="squircle"
  tone="primary"
  kicker={t('manualEdit.denoiseBatch.kicker')}
  title={t('manualEdit.denoiseBatch.title')}
  checkboxLabel={denoisePrompt.key !== denoisePrompt.path ? t('manualEdit.denoiseBatch.neverAsk', { scope: t(`manualEdit.denoiseBatch.${denoisePrompt.scope || 'folder'}`) }) : ''}
  checkboxChecked={denoiseNeverAsk}
  oncheckboxchange={(event) => (denoiseNeverAsk = event.currentTarget.checked)}
  confirmLabel={t('manualEdit.denoiseBatch.start')}
  cancelLabel={t('manualEdit.denoiseBatch.later')}
  onconfirm={startDenoisePrompt}
  oncancel={dismissDenoisePrompt}
>
  {#snippet body()}
    <p>{t('manualEdit.denoiseBatch.intro', { scope: t(`manualEdit.denoiseBatch.${denoisePrompt.scope || 'folder'}`) })} <strong>{t('manualEdit.denoiseBatch.photoCount', { count: denoisePrompt.paths.length })}</strong> {t('manualEdit.denoiseBatch.outro')}<br />{t('manualEdit.denoiseBatch.estimated')} <strong>{denoiseTimeLabel(denoisePrompt.paths.length, denoiseAverageMs)}</strong></p>
  {/snippet}
</Modal>

<style>
  .selection-tray {
    container: filmstrip / inline-size;
    position: relative;
    display: flex;
    flex: 0 0 auto;
    flex-direction: column;
    height: var(--space-lg);
    overflow: hidden;
    background: var(--bg);
    transition: height var(--dur-base) var(--ease-in-out);
  }
  /* Only when closed: open, the resize handle draws that edge. */
  .selection-tray:not(.open) {
    box-shadow: inset 0 1px 0 var(--border);
  }
  .selection-tray.open {
    height: var(--selection-tray-height, calc(var(--space-xl) * 4.25));
  }
  .selection-tray.is-docking {
    transition: none;
  }
  /* Side docks: the tray becomes a column, so the measurement that varies is the
     width and the height is the whole area. */
  .selection-tray.dock-left,
  .selection-tray.dock-right {
    height: 100%;
    width: var(--space-lg);
    transition: width var(--dur-base) var(--ease-in-out);
  }
  .selection-tray.dock-left.open,
  .selection-tray.dock-right.open {
    width: var(--selection-tray-height, calc(var(--space-xl) * 4.25));
  }
  /* The drag sets the size: the tray follows the pointer, never eases. */
  .selection-tray.is-resizing {
    transition: none;
  }
  .selection-tray.dock-left:not(.open) {
    box-shadow: inset -1px 0 0 var(--border);
  }
  .selection-tray.dock-right:not(.open) {
    box-shadow: inset 1px 0 0 var(--border);
  }

  /* The closed strip, whole: a flat row that opens it. */
  .selection-toggle {
    position: absolute;
    inset: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-2xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }
  .selection-toggle:hover,
  .selection-toggle:focus-visible {
    color: var(--text-bright);
    background: var(--bg-subtle);
    outline: none;
  }
  .chevron {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .selection-count {
    flex: none;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
  }
  /* Closed on a side dock the tray is a sliver the counter has no room in. */
  .dock-left .selection-toggle,
  .dock-right .selection-toggle {
    align-items: flex-start;
    padding-top: var(--space-xs);
  }
  .dock-left .selection-toggle .selection-count,
  .dock-right .selection-toggle .selection-count {
    display: none;
  }

  .selection-content {
    display: flex;
    flex: 1 1 auto;
    min-height: 0;
    padding: var(--space-2xs) var(--space-xs) var(--space-xs);
    opacity: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .selection-tray.open .selection-content {
    opacity: 1;
  }
  .selection-empty {
    margin: auto;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  /* Placement only: the handle is the shared atom the sidebars use. */
  .selection-resize {
    position: absolute;
    top: 0;
    right: 0;
    left: 0;
    z-index: 2;
    display: flex;
    height: var(--space-xs);
  }
  /* On a side dock the grab edge is the one facing the photo. */
  .dock-left .selection-resize,
  .dock-right .selection-resize {
    top: 0;
    bottom: 0;
    width: var(--space-xs);
    height: auto;
  }
  .dock-left .selection-resize {
    right: 0;
    left: auto;
  }
  .dock-right .selection-resize {
    right: auto;
    left: 0;
  }

  .selection-strip {
    display: flex;
    flex: 1 1 auto;
    align-items: stretch;
    gap: var(--space-2xs);
    min-width: 0;
    min-height: 0;
    overflow-x: auto;
    overflow-y: hidden;
  }
  /* Docked to a side the strip runs down instead of across, and wraps into a
     second column as soon as the width allows one. */
  .dock-left .selection-strip,
  .dock-right .selection-strip {
    flex-flow: row wrap;
    align-content: flex-start;
    align-items: flex-start;
    min-width: 0;
    overflow-x: hidden;
    overflow-y: auto;
  }
  .page-sentinel {
    flex: 0 0 var(--space-xs);
    height: 100%;
  }
  .dock-left .page-sentinel,
  .dock-right .page-sentinel {
    flex: 0 0 100%;
    height: var(--space-xs);
  }

  .stack-group {
    display: contents;
  }
  /* An open stack is one frame around the photo and its copies. */
  .stack-group.open {
    display: flex;
    flex: none;
    height: 100%;
    overflow: hidden;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  /* Docked, the strip wraps; an open stack must wrap the same way
     (master and its copies, however many) instead of staying one row as tall
     as the strip, wider than the column. */
  .dock-left .stack-group.open,
  .dock-right .stack-group.open {
    flex: 0 1 calc(var(--space-xl) * 5);
    flex-flow: row wrap;
    align-items: flex-start;
    max-width: 100%;
    height: auto;
  }
</style>
