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
  import { basename } from '../../shared/path.js';
  import { withRenamedPath } from '../lib/renamed-photo.js';
  import { editExternally, externalEditEntries } from '../lib/external-editor.svelte.js';
  import { openIptcEditor } from '../lib/iptc.svelte.js';
  import { openPhotoRename } from '../lib/photo-rename.svelte.js';
  import { atPathsNow, onPhotosMoved } from '../lib/moved-photos.js';
  import { openPrintSheet } from '../lib/print-sheet.svelte.js';
  import AssetLayout from '../lib/library/AssetLayout.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import { LibraryScrollManager } from '../lib/library/library-scroll-manager.svelte.js';
  import { cardAspectRatio } from '../lib/library/asset-cards.js';
  import { sendAssetsToBatch } from '../lib/library/scope-actions.js';
  import {
    assetThumbnailUrl,
    requestAssetThumbnails,
    setThumbnailTileSize,
  } from '../lib/library/asset-thumbs.svelte.js';
  import { isEditablePhoto, photoMenuTargets } from '../lib/library/photo-menu.js';
  import { openGpxGeotag } from '../lib/library/gpx-geotag.svelte.js';
  import { queuePhotos } from '../lib/library/map-placement.svelte.js';
  import {
    loadBucketPages,
    visiblePositionIndices,
    mergeBucketSections,
    reflectGradingLists,
    selectTimelineSections,
    TIMELINE_SETTLE_MS,
  } from '../lib/library/library-grid-work.js';
  import ProgressiveBlur from '../atoms/ProgressiveBlur.svelte';
  import CaptureTimeSyncModal from './CaptureTimeSyncModal.svelte';
  import LibraryCompareModal from './LibraryCompareModal.svelte';
  import LibraryFileActionModal from './LibraryFileActionModal.svelte';
  import { catalogPath } from '../lib/library/library-navigate.js';
  import LibraryPhotoTile from './LibraryPhotoTile.svelte';
  import LibraryMergeStack from './LibraryMergeStack.svelte';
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
  } from '../lib/library/photo-merge.js';
  import SmartCullBar from './SmartCullBar.svelte';
  import SmartCullCompare from './SmartCullCompare.svelte';
  import { openImport } from '../lib/library/library-ingress.svelte.js';
  import LibrarySearchBar from './LibrarySearchBar.svelte';
  import LibraryMissingBanner from './LibraryMissingBanner.svelte';
  import LibraryStatusNote from './LibraryStatusNote.svelte';
  import PasteSettingsModal from './PasteSettingsModal.svelte';
  import PhotoViewerModal from './PhotoViewerModal.svelte';
  import {
    getLanguage,
    t,
    libraryStatus,
    libraryBuckets,
    libraryBucketAssets,
    librarySearch,
    librarySmartRun,
    libraryAssetAvailability,
    libraryAssetDetailsForPath,
    libraryRelocateApply,
    libraryRelocatePreview,
    autoCropSetWorkingSet,
    onSearchStatus,
  } from '../lib/library-bridge.js';
  import Modal from './Modal.svelte';
  import Button from '../atoms/Button.svelte';
  import { loadCompleteAssetScope } from '../lib/library/scoped-assets.js';
  import { browserContext, nextSearchPage } from '../lib/library/browser-context.js';
  import { onDestroy, untrack } from 'svelte';
  import { isRootScopeKey } from '../lib/filmstrip-scope.js';
  import { requestVariant } from '../lib/photo-variants.svelte.js';
  import {
    libraryFilter,
    applyComposedFilter,
    applyFacetFilter,
    clearLibraryFilter,
    subscribeLibraryTimelineMutations,
    subscribeLibraryBrowseMutations,
    mergedFacets,
    bumpLibraryData,
    subscribeGradedAssets,
    gradingOf,
  } from '../lib/library/library-filter.svelte.js';
  import { chooseCover, eventSpan, peopleChanged, photoFaces } from '../lib/library/people.svelte.js';
  import {
    libraryTimeline,
    publishTimeline,
    setTimelineVisible,
    setTimelineTotal,
  } from '../lib/library/library-timeline.svelte.js';
  import { reportGridScroll, resetGridScroll } from '../lib/library/library-chrome.svelte.js';
  import { loadMissingGroups, openMissingPanel, subscribeMissingScan } from '../lib/library/library-missing.svelte.js';
  import {
    libraryView,
    setViewMode,
    zoomBy,
    zoomRowHeight,
  } from '../lib/library/library-view.svelte.js';
  import {
    libraryBrowser,
    libraryReveal,
    zoomBrowserBy,
    setBrowsePhotoCount,
    setBrowseSelectAllEnabled,
    photoSortOf,
    photoSortQuery,
    setBrowserLocation,
    setBrowserSort,
    setIncludeNested,
  } from '../lib/library/library-browser.svelte.js';
  import {
    PHOTO_SORT_OPTIONS,
    parsePhotoSort,
  } from '../lib/library/photo-sort.js';
  import {
    selectAllVisible,
    selectionAnchor,
    selectionCount,
    isSelected,
    selectionKeyOf,
    librarySelection,
    clearSelection,
    toggleSelected,
    extendSelection,
    setSelectionAnchor,
    setEditContext,
    spray,
    setSprayActive,
  } from '../lib/library/library-selection.svelte.js';
  import { librarySettings } from '../lib/library/library-settings.svelte.js';
  import {
    commonGrading,
    gradingChange,
    GRADING_SHORTCUTS,
    saveAssetGrading,
    toggledGrading,
  } from '../lib/library/library-grading.js';
  import {
    beginSprayStroke,
    extendSprayStroke,
    finishSprayStroke,
    sprayKeyOf,
    sprayPreviewOf,
    sprayStroke,
  } from '../lib/library/library-spray.svelte.js';
  import {
    assetAvailability,
    forgetAssetAvailability,
    isUnavailable,
    setAssetAvailability,
  } from '../lib/library/library-availability.svelte.js';
  import { EDIT_SECTIONS, navigateToEdit, onSectionChanged } from '../lib/shell-bridge.js';
  import { coreStore, manualEditStore } from '../lib/store-bridge.js';
  import {
    cullAssist,
    cullView,
    dropCullPhoto,
    keepCullPhoto,
    openCullCompare,
    reflectCullGrading,
    setCullOpen,
  } from '../lib/library/cull-assist.svelte.js';
  import { pasteSettingsBatch, readPhotoSettings } from '../../features/manual-edit/api.js';
  import { prepareAiDenoiseAfterPaste } from '../lib/ai-denoise-prepare.js';
  import {
    copySettings,
    getClipboard,
    subscribeClipboard,
    subscribeClipboardHistory,
  } from '../../features/settings-clipboard.js';
  import { announcePaste } from '../lib/status-echo.js';
  import { showToast } from '../../shared/toast.js';
  import { keyboardCaptured, registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { createZoomWheel } from '../lib/grid-zoom.svelte.js';
  import { appearance } from '../lib/library/library-appearance.svelte.js';
  import { photoMenu } from '../lib/context-menu-rows.js';
  import { consumeDndClick, startPhotoDrag } from '../lib/library/library-dnd.svelte.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import '../lib/library/library-mutations.svelte.js';

  let { kind = 'grid', scopeKey = null, semanticScope = false, allowSelectAll = false, hasBrowseItems = false, personName = '', header, photoActions } = $props();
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

  // The scope query decides where unstacked sources fall, so the grid reloads.
  function applyStacked(result, stacked) {
    const id = result.asset_id;
    const stack = mergeSources[id];
    const dissolved = !stacked && !isMergeRole(stack?.role);
    if (mergeStackItems[0]?.asset_id === id) {
      if (dissolved) mergeStackItems = [];
      else mergeStackStacked = stacked;
    }
    mergeSources = { ...mergeSources, [id]: dissolved ? null : { ...stack, stacked } };
    bumpLibraryData();
  }

  async function groupStack(top, photos) {
    try {
      await createStack(top, photos);
      bumpLibraryData();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function setStacked(result, stacked) {
    try {
      await setMergeStacked(result.asset_id, stacked);
      applyStacked(result, stacked);
    } catch (error) {
      showToast(String(error), 'error');
    }
  }
  const active = $derived($coreStore.currentSection === 'catalog' && libraryView.mode === (kind === 'folder' ? 'folders' : kind === 'collection' ? 'collections' : kind === 'person' ? 'people' : 'grid'));
  // Smart cull opens inline for this scope; once scored, replaces the month
  // timeline with the verdict-filtered grid.
  const cullScopeActive = $derived(
    kind !== 'grid' && Boolean(scopeKey) && cullAssist.scope === String(scopeKey),
  );
  const cullPanelOpen = $derived(cullScopeActive && cullAssist.open);
  const cullShown = $derived(
    cullPanelOpen && cullAssist.active && !cullAssist.analyzing ? cullView() : null,
  );
  const cullEntries = $derived(cullShown ? cullShown.entries : []);
  let context = null;
  let contextEpoch = 0;
  let queryEpoch = 0;
  let dirty = false;
  let refreshTimer = null;
  let photoCount = $state(0);
  let confirmSelectAll = $state(false);
  let selectingAll = $state(false);
  let appliedLayout = '';
  let searchHeaderEl = $state(null);

  const EDIT_CONTEXT_SEED_RADIUS = 24;
  const FRAME_RETRY_LIMIT = 8;
  const SCROLL_END_EPSILON = 4;
  const REVEAL_TIMEOUT_MS = 10000;
  const PLACE_KEY = 'redlnx.library.place';
  const PLACE_SAVE_MS = 500;
  let placeTimer = null;

  let mode = $state('loading'); // loading | empty | timeline | search
  let status = $state(null);
  let sections = $state([]);
  let scrollEl = $state(null);
  let viewport = $state({ width: 0, height: 0 });
  let searchStatus = $state('');
  let searchCountOpen = $state(false);
  let searchResults = $state(null);
  let searchError = $state('');
  let searchScrollEl = $state(null);
  let timelineBlurVisible = $state(false);
  let searchBlurVisible = $state(false);
  let loadError = $state('');
  let viewerOpen = $state(false);
  let viewerItems = $state([]);
  let viewerIndex = $state(0);
  let viewerOrigin = $state('timeline');
  let viewerRequest = 0;
  let viewerCompleting = $state(false);
  let timeSyncOpen = $state(false);
  let compareOpen = $state(false);
  let finisherTargets = $state([]);
  let fileAction = $state(null);

  const searchManager = new LibraryScrollManager();
  let syncScheduled = false;
  let syncRetryCount = 0;
  let geometryDirty = true;
  let sectionGeometry = [];
  let timelineEpoch = 0;
  let timelineTimer = null;
  let timelineSectionQueue = [];
  let wantedSectionIds = new Set();
  let staleSectionIds = new Set();
  let bucketLoads = 0;
  // Months being read, each with the epoch its result is good for.
  const bucketEpochs = new Map();
  let thumbPass = 0;
  // Month queries in flight at once: the landed months load side by side.
  const BUCKET_LOADS = 3;
  // The scroll position our own code set (a jump) or the browser's scroll
  // anchoring will set when a month above the viewport takes its real height.
  // Its scroll event is not the user's and must not restart the timeline work.
  let ownScrollTop = null;

  // Relational queries page by offset. Semantic queries grow the nearest-K
  // set; the parsed query, not the containing view, selects the paging mode.
  const SEARCH_PAGE = 60;
  // A month shows only once all of it is loaded, and every page pays the whole
  // query again: one page up to the catalog's cap (`QUERY_LIMIT_CAP`).
  const BUCKET_PAGE = 5000;
  let searchLimit = $state(SEARCH_PAGE);
  let searchHasMore = $state(false);
  let searchLoadingMore = $state(false);
  let searchParsed = null;
  let searchCollections = $state([]);
  let searchFolders = $state([]);
  let searchKeywords = $state([]);
  let searchColorLabel = $state(null);

  function hasContentBelow(element) {
    if (!element) return false;
    return element.scrollHeight - element.scrollTop - element.clientHeight > SCROLL_END_EPSILON;
  }

  function updateTimelineBlur() {
    timelineBlurVisible = hasContentBelow(scrollEl);
  }

  function updateSearchBlur() {
    searchBlurVisible = hasContentBelow(searchScrollEl);
  }

  const onZoomWheel = createZoomWheel((delta) => {
    zoomBy(delta);
    if (kind !== 'grid') zoomBrowserBy(delta);
  });

  const searchSortValue = $derived(
    `${photoSortOf(kind).key}:${photoSortOf(kind).dir}`,
  );
  const searchSortControl = $derived(
    searchResults?.length
      ? {
          options: PHOTO_SORT_OPTIONS,
          value: searchSortValue,
          onchange: selectSearchSort,
        }
      : null,
  );

  function sortParam() {
    return photoSortQuery(kind);
  }

  function selectSearchSort(sortValue) {
    setBrowserSort('photo', parsePhotoSort(sortValue), kind);
  }

  // Re-run the query at the current depth in the new order, appending so the
  // results replace in place without the searching flash.
  function rerunSorted() {
    if (!searchResults) return;
    void runQuery(currentInvoker(searchLimit, null, kind !== 'grid'), searchLimit);
  }

  // Scattered dates group coarser (day, then month, then year) so a folder of a
  // few photos per day across years does not become a column of one-photo days.
  const dated = (buckets) => buckets.filter((bucket) => bucket.year_month !== 'unknown');
  const sparse = (buckets) => {
    const days = dated(buckets);
    return days.length > 1 && days.reduce((sum, bucket) => sum + bucket.count, 0) < days.length * 3;
  };

  async function contextBuckets(current) {
    let buckets = await libraryBuckets(current.facets, current.granularity, current.direction);
    if (current.granularity !== 'day') return buckets;
    if (dated(buckets).length === 1) return libraryBuckets(current.facets, 'hour', current.direction);
    for (const coarser of ['month', 'year']) {
      if (!sparse(buckets)) break;
      buckets = await libraryBuckets(current.facets, coarser, current.direction);
    }
    return buckets;
  }

  async function reload() {
    const epoch = ++contextEpoch;
    const current = context;
    invalidateTimelineWork();
    for (const section of sections) section.manager?.destroy();
    sections = [];
    loadError = '';
    photoCount = 0;
    if (!current?.query) {
      mode = 'browse';
      return;
    }
    mode = 'loading';
    try {
      if (kind === 'grid' && !status) status = await libraryStatus();
      if (epoch !== contextEpoch) return;
      if (kind === 'grid' && (!status.store_exists || status.asset_count === 0)) {
        mode = 'empty';
        return;
      }
      const buckets = await contextBuckets(current);
      if (epoch !== contextEpoch) return;
      photoCount = buckets.reduce((sum, bucket) => sum + bucket.count, 0);
      sections = buckets.map((bucket) => ({
        ym: bucket.year_month, count: bucket.count, assets: null,
        manager: null, loading: false, bodyEl: null, heightCache: null,
      }));
      mode = 'timeline';
      geometryDirty = true;
      scheduleSync();
      scheduleTimelineWork();
    } catch (error) {
      if (epoch !== contextEpoch) return;
      loadError = String(error);
      console.error('[LibraryPhotoBrowser] bucket list failed', { kind, scopeKey, error });
      mode = 'browse';
    }
  }

  function mutationSectionIds(payload) {
    if (!payload) return new Set();
    const normalizePath = (path) =>
      String(path || '').replaceAll('\\', '/').toLocaleLowerCase();
    const assetIds = new Set((payload.assetIds || []).map(String));
    const paths = new Set((payload.paths || []).map(normalizePath));
    const folderPaths = (payload.folderPaths || []).map(String);
    const matchesFolder = (path, folder) => {
      const normalizedPath = normalizePath(path);
      const normalizedFolder = normalizePath(folder).replace(/\/$/, '');
      return normalizedPath === normalizedFolder || normalizedPath.startsWith(`${normalizedFolder}/`);
    };
    return new Set(
      sections
        .filter((section) =>
          section.assets?.some((asset) => {
            const path = String(asset.path || '');
            return (
              assetIds.has(String(asset.asset_id)) ||
              paths.has(normalizePath(path)) ||
              folderPaths.some((folder) => matchesFolder(path, folder))
            );
          }),
        )
        .map((section) => section.ym),
    );
  }

  async function refreshLive(payload = null) {
    if (mode === 'search') {
      if (libraryFilter.text.trim()) return;
      rerunSorted();
      return;
    }
    if (mode !== 'timeline') {
      await reload();
      return;
    }
    const epoch = contextEpoch;
    try {
      const buckets = await contextBuckets(context);
      if (epoch !== contextEpoch) return;
      photoCount = buckets.reduce((sum, bucket) => sum + bucket.count, 0);
      const merged = mergeBucketSections(
        sections,
        buckets,
        releaseSection,
        payload ? mutationSectionIds(payload) : true,
      );
      staleSectionIds = new Set([...staleSectionIds, ...merged.stale]);
      sections = merged.sections;
      geometryDirty = true;
      scheduleSync();
      scheduleTimelineWork();
    } catch (error) {
      if (epoch === contextEpoch) loadError = String(error);
    }
  }

  $effect(() => kind === 'grid' ? subscribeMissingScan() : undefined);

  $effect(() => () => {
    contextEpoch += 1;
    queryEpoch += 1;
    clearTimeout(refreshTimer);
    clearTimeout(placeTimer);
    invalidateTimelineWork();
    for (const section of sections) section.manager?.destroy();
    searchManager.destroy();
  });

  $effect(() =>
    onSectionChanged((section) => {
      if (section !== 'catalog') {
        invalidateTimelineWork();
        return;
      }
      scheduleSync();
      scheduleTimelineWork();
    }),
  );

  // Cards alone, no photos under them: the scrubber is their scroll rail, as
  // it is the search results', and the page keeps one scroll control.
  let browseScrollEl = $state(null);
  let browseScrolls = $state(false);

  function publishBrowse() {
    const container = browseScrollEl;
    if (!active || mode !== 'browse' || !container || container.offsetParent === null) return;
    browseScrolls = container.scrollHeight > container.clientHeight + 1;
    publishTimeline({
      months: [],
      scrollTop: container.scrollTop,
      viewportHeight: container.clientHeight,
      totalHeight: container.scrollHeight,
    });
  }

  function observeBrowse(element) {
    const observer = new ResizeObserver(publishBrowse);
    observer.observe(element);
    observer.observe(element.parentElement);
    return { destroy: () => observer.disconnect() };
  }

  function observeHeader(element) {
    const observer = new ResizeObserver(() => {
      if (!active) return;
      geometryDirty = true;
      if (mode === 'search') onSearchScroll();
      else { scheduleSync(); scheduleTimelineWork(); }
    });
    observer.observe(element);
    return { destroy: () => observer.disconnect() };
  }

  function observeViewport(el, onMeasure) {
    let retryCount = 0;
    let retryFrame = 0;
    const measure = () => {
      if (retryFrame) cancelAnimationFrame(retryFrame);
      retryFrame = 0;
      const width = el.clientWidth;
      const height = el.clientHeight;
      if (!width || !height) {
        if (retryCount >= FRAME_RETRY_LIMIT) return;
        retryCount += 1;
        retryFrame = requestAnimationFrame(measure);
        return;
      }
      retryCount = 0;
      onMeasure(width, height);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    retryFrame = requestAnimationFrame(measure);
    return () => {
      observer.disconnect();
      if (retryFrame) cancelAnimationFrame(retryFrame);
    };
  }

  // A landscape tile is about 1.5 row heights wide; that long side, in device
  // pixels, decides when the grid trades thumbnails for the viewer tier.
  $effect(() => {
    setThumbnailTileSize(zoomRowHeight() * 1.5 * (globalThis.devicePixelRatio || 1));
  });

  $effect(() => {
    const el = scrollEl;
    if (!el || !active) return;
    return observeViewport(el, (width, height) => {
      viewport = { width, height };
      for (const section of sections) {
        if (section.manager) {
          if (section.manager.viewportWidth !== width) section.manager.viewportWidth = width;
          if (section.manager.viewportHeight !== height) section.manager.viewportHeight = height;
        }
      }
      geometryDirty = true;
      scheduleSync();
      scheduleTimelineWork();
    });
  });

  $effect(() => {
    const el = searchScrollEl;
    if (!el || !active) return;
    return observeViewport(el, (width, height) => {
      viewport = { width, height };
      if (searchManager.viewportWidth !== width) searchManager.viewportWidth = width;
      if (searchManager.viewportHeight !== height) searchManager.viewportHeight = height;
      queueSearchThumbs();
      requestAnimationFrame(updateSearchBlur);
    });
  });

  function estimatedRows(count) {
    const perRow = Math.max(1, Math.floor(viewport.width / zoomRowHeight()));
    return Math.ceil(count / perRow);
  }

  function sectionById(ym) {
    return sections.find((section) => section.ym === ym) ?? null;
  }

  function updateSection(ym, update) {
    sections = sections.map((section) => (section.ym === ym ? update(section) : section));
  }

  function sectionHeight(section) {
    if (section.manager && section.assets) return section.manager.bodySectionHeight;
    const rowHeight = zoomRowHeight();
    if (
      section.heightCache?.width === viewport.width &&
      section.heightCache?.rowHeight === rowHeight
    ) {
      return section.heightCache.height;
    }
    return estimatedRows(section.count) * (rowHeight + appearance.photoGap);
  }

  function invalidateTimelineWork() {
    timelineEpoch += 1;
    clearTimeout(timelineTimer);
    timelineTimer = null;
    timelineSectionQueue = [];
    wantedSectionIds = new Set();
    return timelineEpoch;
  }

  function scheduleTimelineWork() {
    if (!active) return;
    const epoch = invalidateTimelineWork();
    timelineTimer = setTimeout(() => settleTimelineWork(epoch), TIMELINE_SETTLE_MS);
  }

  // A scroll loads as it goes, one pass every TIMELINE_SETTLE_MS, and keeps the
  // months already being read.
  function scheduleScrollWork() {
    if (!active || timelineTimer) return;
    const epoch = timelineEpoch;
    timelineTimer = setTimeout(() => settleTimelineWork(epoch), TIMELINE_SETTLE_MS);
  }

  function scheduleSync(retry = false) {
    if (!retry) syncRetryCount = 0;
    if (syncScheduled) return;
    if (retry && syncRetryCount >= FRAME_RETRY_LIMIT) return;
    if (retry) syncRetryCount += 1;
    syncScheduled = true;
    requestAnimationFrame(() => {
      syncScheduled = false;
      syncSections();
    });
  }

  function refreshSectionGeometry(container) {
    const crect = container.getBoundingClientRect();
    sectionGeometry = sections
      .filter((section) => section.bodyEl)
      .map((section) => {
        const rect = section.bodyEl.getBoundingClientRect();
        return {
          ym: section.ym,
          count: section.count,
          top: rect.top - crect.top + container.scrollTop,
          bottom: rect.bottom - crect.top + container.scrollTop,
          height: rect.height,
        };
      });
    geometryDirty = sectionGeometry.length !== sections.length;
  }

  function syncSections() {
    const container = scrollEl;
    if (!active) return;
    if (!container || container.offsetParent === null || mode !== 'timeline') {
      scheduleSync(true);
      return;
    }
    syncRetryCount = 0;
    if (geometryDirty || sectionGeometry.length !== sections.length) {
      refreshSectionGeometry(container);
    }
    let hasManager = false;
    let hasVisibleRows = false;
    for (const item of sectionGeometry) {
      const manager = sectionById(item.ym)?.manager;
      if (!manager) continue;
      hasManager = true;
      manager.scrollTopValue = container.scrollTop - item.top;
      manager.scrolling = true;
      manager.updateSlidingWindow();
      hasVisibleRows ||= manager.visibleIndices.length > 0;
    }
    if (hasManager && !hasVisibleRows) scheduleScrollWork();
    publishTimeline({
      months: sectionGeometry.map((item) => ({
        ym: item.ym,
        count: item.count,
        top: item.top,
        height: item.height,
      })),
      scrollTop: container.scrollTop,
      viewportHeight: container.clientHeight,
      totalHeight: container.scrollHeight,
    });
    updateTimelineBlur();
  }

  function releaseSection(section) {
    const manager = section.manager;
    if (!manager) return section;
    const heightCache = {
      width: viewport.width,
      rowHeight: zoomRowHeight(),
      height: manager.bodySectionHeight,
    };
    manager.destroy();
    return {
      ...section,
      assets: null,
      manager: null,
      loading: false,
      heightCache,
    };
  }

  function settleTimelineWork(epoch) {
    clearTimeout(timelineTimer);
    timelineTimer = null;
    const container = scrollEl;
    if (!active || epoch !== timelineEpoch || mode !== 'timeline' || !container) return;
    if (geometryDirty || sectionGeometry.length !== sections.length) {
      refreshSectionGeometry(container);
    }
    const selected = selectTimelineSections(
      sectionGeometry,
      container.scrollTop,
      container.scrollTop + container.clientHeight,
    );
    wantedSectionIds = new Set(selected.map((item) => item.ym));
    sections = sections.map((section) =>
      wantedSectionIds.has(section.ym) ? section : releaseSection(section),
    );
    timelineSectionQueue = selected
      .filter((item) => staleSectionIds.has(item.ym)
        || (!sectionById(item.ym)?.assets && bucketEpochs.get(item.ym) !== epoch))
      .map((item) => ({ epoch, ym: item.ym }));
    staleSectionIds = new Set();
    thumbPass += 1;
    queueTimelineThumbs(epoch);
    void pumpBucketSections();
  }

  // The queue is in selection order, visible months first.
  function pumpBucketSections() {
    while (bucketLoads < BUCKET_LOADS && timelineSectionQueue.length) {
      const work = timelineSectionQueue[0];
      timelineSectionQueue = timelineSectionQueue.slice(1);
      if (
        work.epoch !== timelineEpoch ||
        mode !== 'timeline' ||
        !wantedSectionIds.has(work.ym)
      ) {
        continue;
      }
      bucketLoads += 1;
      bucketEpochs.set(work.ym, work.epoch);
      void loadSection(work.ym, work.epoch).finally(() => {
        bucketLoads -= 1;
        if (bucketEpochs.get(work.ym) === work.epoch) bucketEpochs.delete(work.ym);
        pumpBucketSections();
      });
    }
  }

  async function loadSection(ym, epoch) {
    const isCurrent = () =>
      epoch === timelineEpoch && mode === 'timeline' && wantedSectionIds.has(ym);
    const current = context;
    const session = contextEpoch;
    updateSection(ym, (section) => ({ ...section, loading: true }));
    try {
      const cards = await loadBucketPages({
        yearMonth: ym,
        pageSize: BUCKET_PAGE,
        fetchPage: (bucket, cursor, limit) => libraryBucketAssets(bucket, cursor, limit, current.facets, current.direction),
        isCurrent,
      });
      if (!cards || !isCurrent()) return;
      // Stack badges only: the month is laid out without waiting for them.
      void mergeStacks(cards).then(
        (stacks) => { if (session === contextEpoch) mergeSources = { ...mergeSources, ...stacks }; },
        (error) => { if (session === contextEpoch) loadError = String(error); },
      );
      void autoCropSetWorkingSet(cards.map((card) => card.path).filter(Boolean)).catch(() => {});
      const manager = new LibraryScrollManager();
      manager.setLayoutOptions({ rowHeight: zoomRowHeight(), gap: appearance.photoGap });
      manager.viewportWidth = viewport.width;
      manager.viewportHeight = viewport.height;
      manager.setAssets(cards.map((card) => ({ aspectRatio: cardAspectRatio(card) })));
      if (!isCurrent()) {
        manager.destroy();
        return;
      }
      const heightCache = {
        width: viewport.width,
        rowHeight: zoomRowHeight(),
        height: manager.bodySectionHeight,
      };
      const replaced = sectionById(ym)?.manager;
      const body = sectionById(ym)?.bodyEl;
      const shift = heightCache.height - sectionHeight(sectionById(ym));
      if (shift && scrollEl && body && body.getBoundingClientRect().bottom <= scrollEl.getBoundingClientRect().top) {
        ownScrollTop = (ownScrollTop ?? scrollEl.scrollTop) + shift;
      }
      updateSection(ym, (section) => ({
        ...section,
        assets: cards,
        manager,
        heightCache,
      }));
      if (replaced && replaced !== manager) replaced.destroy();
      geometryDirty = true;
      scheduleSync();
      await new Promise((resolve) => requestAnimationFrame(resolve));
      if (isCurrent()) queueTimelineThumbs(epoch);
    } catch (error) {
      if (isCurrent()) loadError = String(error);
    } finally {
      if (session === contextEpoch) updateSection(ym, (section) => ({ ...section, loading: false }));
    }
  }

  function viewerAssetsOf(section) {
    const manager = section.manager;
    const cards = section.assets;
    if (!manager || !cards) return [];
    return manager.visibleIndices
      .filter((i) => cards[i] && manager.positions[i])
      .map((i) => ({
        id: cards[i].variant_id || cards[i].asset_id,
        asset: cards[i],
        position: manager.positions[i],
      }));
  }

  function visibleTimelineCards() {
    let cards = [];
    for (const section of sections) {
      const manager = section.manager;
      const assets = section.assets;
      if (!manager || !assets) continue;
      const top = manager.scrollTopValue;
      const bottom = top + viewport.height;
      const visible = visiblePositionIndices(manager.positions, top, bottom)
        .map((index) => assets[index])
        .filter(Boolean);
      cards = cards.concat(visible);
    }
    return cards;
  }

  // Not awaited: a section's thumbnails must not wait for the slowest tile of
  // the one loaded before it. The preview queue bounds, orders and drops them.
  function queueTimelineThumbs(epoch) {
    if (epoch !== timelineEpoch || mode !== 'timeline') return;
    const pass = thumbPass;
    void requestAssetThumbnails(visibleTimelineCards(), {
      isCurrent: () => pass === thumbPass && epoch === timelineEpoch && mode === 'timeline',
    });
  }

  function onTimelineScroll() {
    if (scrollEl) reportGridScroll(scrollEl.scrollTop);
    updateTimelineBlur();
    scheduleSync();
    const own = ownScrollTop !== null && scrollEl && Math.abs(scrollEl.scrollTop - ownScrollTop) < 1;
    ownScrollTop = null;
    if (!own) scheduleScrollWork();
    rememberPlace();
  }

  function currentInvoker(limit, offset = null, includeTotal = false, current = context) {
    return current.smartId
      ? () => librarySmartRun(current.smartId, limit, current.sort, offset, includeTotal)
      : () => librarySearch(current.text, current.facets, limit, current.sort, offset, includeTotal);
  }

  async function runQuery(invoker, limit, { append = false, offsetPage = false } = {}) {
    const epoch = ++queryEpoch;
    const session = contextEpoch;
    const isCurrent = () => epoch === queryEpoch && session === contextEpoch;
    searchError = '';
    if (!append) {
      invalidateTimelineWork();
      searchResults = null;
      mode = 'search';
    }
    let unlisten = null;
    try {
      if (!append) unlisten = await onSearchStatus((state) => {
        if (isCurrent() && active) searchStatus = String(state || '');
      });
      if (!isCurrent()) return;
      const response = await invoker();
      if (!isCurrent()) return;
      const page = response?.hits || [];
      const stacks = await mergeStacks(page);
      if (!isCurrent()) return;
      mergeSources = { ...mergeSources, ...stacks };
      const anchorIndex = searchManager.positions.findIndex((position) =>
        position.top + position.height > searchManager.scrollTop);
      const anchor = append && searchResults?.[anchorIndex];
      const anchorTop = anchor ? searchManager.positions[anchorIndex].top - searchManager.scrollTop : 0;
      // More results go after the ones shown, whatever rank the wider query
      // gives them: nothing lands above the photos already scrolled past.
      const hits = append
        ? [...new Map([...(searchResults || []), ...page].map((hit) => [selectionKeyOf(hit), hit])).values()]
        : page;
      if (active) void autoCropSetWorkingSet(hits.map((hit) => hit.path).filter(Boolean)).catch(() => {});
      searchResults = hits;
      photoCount = response?.total ?? hits.length;
      searchCollections = response?.collections || [];
      searchFolders = response?.folders || [];
      searchKeywords = response?.keywords || [];
      searchColorLabel = response?.color_label ?? null;
      if (!append && active && cullAssist.open) setCullOpen(false);
      // The limit counts photos; hits are rows, and a photo with copies is
      // several of them, so a row count would never stop asking for more.
      searchParsed = response?.parsed || null;
      const loadedCount = new Set(hits.map((hit) => String(hit.asset_id))).size;
      searchHasMore = new Set(page.map((hit) => String(hit.asset_id))).size >= limit &&
        (response?.total == null || loadedCount < response.total);
      // A ranked search has no total: the count is what is loaded, and says so.
      searchCountOpen = response?.total == null && searchHasMore;
      if (active) libraryFilter.parsed = response?.parsed || null;
      searchManager.setLayoutOptions({ rowHeight: zoomRowHeight(), gap: appearance.photoGap });
      searchManager.viewportWidth = searchScrollEl?.clientWidth || viewport.width;
      searchManager.viewportHeight = searchScrollEl?.clientHeight || viewport.height;
      searchManager.setAssets(hits.map((hit) => ({ aspectRatio: cardAspectRatio(hit) })));
      await new Promise((resolve) => requestAnimationFrame(resolve));
      if (!isCurrent()) return;
      if (anchor && searchScrollEl) {
        const index = hits.findIndex((hit) => selectionKeyOf(hit) === selectionKeyOf(anchor));
        const position = searchManager.positions[index];
        if (position) searchScrollEl.scrollTop = position.top - anchorTop + (searchHeaderEl?.offsetHeight || 0);
      }
      if (!append) searchStatus = '';
      onSearchScroll();
      return true;
    } catch (error) {
      if (isCurrent()) {
        if (append) showToast(String(error), 'error');
        else searchError = String(error);
      }
    } finally {
      if (!append && isCurrent()) searchStatus = '';
      (await unlisten)?.();
    }
  }

  async function loadMoreSearch() {
    if (!active || searchLoadingMore || !searchHasMore || !searchResults) return;
    searchLoadingMore = true;
    const nextLimit = searchLimit + SEARCH_PAGE;
    const session = contextEpoch;
    try {
      const page = nextSearchPage(searchParsed, searchResults, searchLimit, SEARCH_PAGE);
      const loaded = await runQuery(currentInvoker(page.limit, page.offset, page.offsetPage), page.limit,
        { append: true, offsetPage: page.offsetPage });
      if (loaded && session === contextEpoch) searchLimit = nextLimit;
    } finally {
      if (session === contextEpoch) searchLoadingMore = false;
    }
  }

  async function loadMoreForViewer() {
    await loadMoreSearch();
    if (viewerOpen && viewerOrigin === 'search' && searchResults) viewerItems = searchResults;
  }

  function markDirty() {
    dirty = true;
    if (!active || viewerOpen) return;
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => {
      if (!active || !context || viewerOpen) return;
      dirty = false;
      void refreshLive();
    }, TIMELINE_SETTLE_MS);
  }

  $effect(() => {
    if (viewerOpen) return;
    untrack(() => { if (dirty && active) markDirty(); });
  });

  const stopTimelineMutations = subscribeLibraryTimelineMutations(markDirty);
  const stopBrowseMutations = subscribeLibraryBrowseMutations(() => {
    if (kind !== 'grid') markDirty();
  });
  onDestroy(() => { stopTimelineMutations(); stopBrowseMutations(); });

  $effect(() => {
    const revision = libraryFilter.reloadRevision;
    if (revision) untrack(() => { status = null; markDirty(); });
  });

  $effect(() => {
    // A view switch does not change its query. Keep its DOM, loaded blocks and scroll position.
    const revision = libraryFilter.revision;
    const next = browserContext(kind, scopeKey, libraryFilter, mergedFacets(), sortParam(), libraryBrowser.includeNested, semanticScope);
    if (!active) {
      untrack(invalidateTimelineWork);
      return;
    }
    untrack(() => {
      if (context?.key !== next.key) {
        const place = !context && readPlaces()[kind];
        context = next;
        contextEpoch += 1;
        queryEpoch += 1;
        confirmSelectAll = false;
        searchResults = null;
        searchHasMore = false;
        searchLoadingMore = false;
        searchLimit = SEARCH_PAGE;
        resetGridScroll();
        if (scrollEl) scrollEl.scrollTop = 0;
        if (searchScrollEl) searchScrollEl.scrollTop = 0;
        dirty = false;
        if (next.timeline || !next.query) void reload();
        else {
          invalidateTimelineWork();
          for (const section of sections) section.manager?.destroy();
          sections = [];
          void runQuery(currentInvoker(SEARCH_PAGE, null, kind !== 'grid'), SEARCH_PAGE);
        }
        if (place && samePlace(place.key, next)) void revealPhoto(place.path);
      } else if (dirty) {
        dirty = false;
        void refreshLive();
      } else {
        geometryDirty = true;
        scheduleSync();
        scheduleTimelineWork();
        if (mode === 'search') onSearchScroll();
      }
    });
  });

  $effect(() => {
    if (!active) return;
    setTimelineVisible(
      mode === 'timeline'
        ? sections.length > 0
        : mode === 'browse'
          ? browseScrolls
          : mode === 'search' && Boolean(searchResults?.length),
    );
    if (mode === 'browse') untrack(publishBrowse);
    setTimelineTotal(photoCount, mode === 'search' && searchCountOpen);
    setBrowsePhotoCount(photoCount);
    setBrowseSelectAllEnabled(Boolean(allowSelectAll && scopeKey && photoCount));
  });

  $effect(() => {
    const revision = libraryTimeline.jumpRevision;
    if (!revision) return;
    untrack(() => {
      if (!active) return;
      dropReveal();
      if (mode === 'search') {
        searchScrollEl?.scrollTo({ top: libraryTimeline.jumpTop });
        onSearchScroll();
        return;
      }
      if (mode === 'browse') {
        browseScrollEl?.scrollTo({ top: libraryTimeline.jumpTop });
        publishBrowse();
        return;
      }
      if (!scrollEl) return;
      scrollEl.scrollTo({ top: libraryTimeline.jumpTop });
      // A jump loads where it lands now, not after the settle delay that
      // waits out a scroll by the user.
      ownScrollTop = scrollEl.scrollTop;
      syncSections();
      settleTimelineWork(timelineEpoch);
    });
  });

  let revealedRevision = 0;
  let revealToken = 0;
  // The develop photo this view last showed: another one, opened from anywhere,
  // is brought into view when the view is shown again.
  let shownDevelopPhoto = '';
  const photoKey = (path) => catalogPath(String(path || '')).toLocaleLowerCase();
  const editorPhoto = $derived($manualEditStore.photoPath || '');
  // The photo a reveal lands on rings once (the tile's 1.5 s animation); the
  // mark is then dropped so it never reads as a selection.
  const RING_MS = 1700;
  let ringedId = $state('');
  let ringTimer = 0;
  function ring(id) {
    ringedId = id;
    clearTimeout(ringTimer);
    ringTimer = setTimeout(() => (ringedId = ''), RING_MS);
  }
  // Back from Develop the photo rings even when it is the one opened from
  // here and still on screen: that is when the eye has to find it again.
  let leftForDevelop = false;

  $effect(() => {
    const { revision, kind: revealKind, key } = libraryReveal;
    if (!revision || revision === revealedRevision || !active) return;
    if (revealKind !== kind || key !== String(scopeKey ?? '')) return;
    revealedRevision = revision;
    untrack(() => void revealPhoto(libraryReveal.path, { mark: true }));
  });

  $effect(() => {
    const path = editorPhoto;
    if (!active) {
      if (Object.values(EDIT_SECTIONS).includes($coreStore.currentSection)) leftForDevelop = true;
      return;
    }
    const back = leftForDevelop;
    leftForDevelop = false;
    if (!path || (!back && photoKey(path) === shownDevelopPhoto)) return;
    shownDevelopPhoto = photoKey(path);
    untrack(() => void revealPhoto(catalogPath(path), { keep: true, mark: true }));
  });

  // Where each view was left, kept across restarts: the photo in the middle of
  // the grid, under the query that showed it.
  function readPlaces() {
    try {
      return JSON.parse(localStorage.getItem(PLACE_KEY) || '{}') || {};
    } catch {
      return {};
    }
  }

  // The sort seed is drawn anew every session and only a random order uses it.
  function placeKey(current) {
    const sort = current.sort && current.sort.key !== 'random' ? { ...current.sort, seed: null } : current.sort;
    return JSON.stringify({ ...current, key: null, sort });
  }

  // A place saved with its seed still counts.
  function samePlace(saved, current) {
    try {
      return placeKey(JSON.parse(saved)) === placeKey(current);
    } catch {
      return false;
    }
  }

  function middlePhotoPath() {
    if (mode === 'timeline') {
      const cards = visibleTimelineCards();
      return cards[Math.floor(cards.length / 2)]?.path || '';
    }
    if (mode !== 'search' || !searchResults) return '';
    const top = searchManager.scrollTop;
    const visible = visiblePositionIndices(searchManager.positions, top, top + viewport.height);
    return searchResults[visible[Math.floor(visible.length / 2)]]?.path || '';
  }

  function rememberPlace() {
    clearTimeout(placeTimer);
    placeTimer = setTimeout(() => {
      const path = active && context ? middlePhotoPath() : '';
      if (!path) return;
      try {
        localStorage.setItem(PLACE_KEY, JSON.stringify({ ...readPlaces(), [kind]: { key: placeKey(context), path } }));
      } catch {
        return;
      }
    }, PLACE_SAVE_MS);
  }

  // The day/hour bucket keys are the UTC spelling of capture_ts, so the photo's
  // own stamp names its section without loading the others.
  function timelineRevealTarget(id, stamp) {
    const section = sections.find((item) => (stamp ? stamp.startsWith(item.ym) : item.ym === 'unknown'));
    if (!section) return false;
    refreshSectionGeometry(scrollEl);
    const geometry = sectionGeometry.find((item) => item.ym === section.ym);
    if (!geometry) return null;
    if (!section.assets || !section.manager) return { scrollTop: geometry.top, final: false };
    const position = section.manager.positions[section.assets.findIndex((asset) => String(asset.asset_id) === id)];
    if (!position) return false;
    const top = geometry.top + position.top;
    return { top, height: position.height, scrollTop: top - (scrollEl.clientHeight - position.height) / 2, final: true };
  }

  async function searchRevealTarget(id, page) {
    const index = searchResults.findIndex((hit) => String(hit.asset_id) === id);
    if (index < 0) {
      if (!page || !searchHasMore) return false;
      if (searchLoadingMore) return null;
      await loadMoreSearch();
      return 'more';
    }
    const position = searchManager.positions[index];
    if (!position) return null;
    const top = position.top + (searchHeaderEl?.offsetHeight || 0);
    return { top, height: position.height, scrollTop: top - (searchScrollEl.clientHeight - position.height) / 2, final: true };
  }

  // The user moving the grid ends a reveal still aiming at its photo.
  function dropReveal() {
    revealToken += 1;
  }

  function onGridWheel(event) {
    dropReveal();
    onZoomWheel(event);
  }

  // Sections above the photo change height as they load, so the scroll is
  // re-aimed until the photo's offset holds across one settle. `keep` leaves a
  // photo already on screen where it is and pages no search to find it.
  async function revealPhoto(path, { keep = false, mark = false } = {}) {
    const token = ++revealToken;
    const details = await libraryAssetDetailsForPath(path).catch(() => null);
    if (!details) return;
    const id = String(details.asset_id);
    const stamp = details.capture_ts ? String(details.capture_ts).replace('T', ' ') : '';
    const deadline = performance.now() + REVEAL_TIMEOUT_MS;
    let held = null;
    // Rung as soon as the tile is placed, not after the settle loop: sections
    // still loading can hold that back for seconds.
    let marked = !mark;
    while (token === revealToken && active && performance.now() < deadline) {
      let target = null;
      if (mode === 'timeline' && scrollEl) target = timelineRevealTarget(id, stamp);
      else if (mode === 'search' && searchResults && searchScrollEl) target = await searchRevealTarget(id, !keep);
      else if (mode !== 'loading') return;
      if (target === false) return;
      if (target === 'more') continue;
      if (target) {
        const el = mode === 'search' ? searchScrollEl : scrollEl;
        const shown = keep && target.final && target.top >= el.scrollTop &&
          target.top + target.height <= el.scrollTop + el.clientHeight;
        const top = shown ? Math.round(el.scrollTop) : Math.max(0, Math.round(target.scrollTop));
        const settled = !sections.some((section) => section.loading) && !timelineSectionQueue.length;
        if (target.final && held === top && settled) return;
        held = target.final ? top : null;
        if (el.scrollTop !== top) el.scrollTop = top;
        if (!marked && target.final) {
          marked = true;
          ring(id);
        }
      }
      await new Promise((resolve) => setTimeout(resolve, TIMELINE_SETTLE_MS * 2));
    }
  }

  async function commitSelectScope({ toggle = false } = {}) {
    confirmSelectAll = false;
    if (!active || selectingAll || !allowSelectAll || !scopeKey) return;
    const session = contextEpoch;
    selectingAll = true;
    try {
      const result = await loadCompleteAssetScope({
        batchSize: 5000,
        fetchPage: (offset, limit) => currentInvoker(limit, offset, true)(),
        isCurrent: () => active && session === contextEpoch,
      });
      if (!result) return;
      if (toggle && result.hits.length && result.hits.every((asset) => isSelected(selectionKeyOf(asset)))) {
        clearSelection();
        return;
      }
      selectAllVisible(result.hits);
      showToast(t('catalog.selectionAllDone', { count: selectionCount() }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      selectingAll = false;
    }
  }

  // The shortcut toggles: over a scope already fully selected it clears the
  // selection, without the large-scope confirmation that guards selecting.
  function selectScope({ toggle = false } = {}) {
    if (!active || !allowSelectAll || !scopeKey || !photoCount || selectingAll) return;
    if (photoCount > 1000 && !(toggle && selectionCount() >= photoCount)) confirmSelectAll = true;
    else void commitSelectScope({ toggle });
  }

  $effect(() => {
    const selectAll = () => {
      if (active && gridRoot?.offsetParent && !keyboardCaptured(gridRoot)) selectScope();
    };
    const stop = registerShortcutHandler('cull.selectAll', {
      when: () => active && Boolean(gridRoot?.offsetParent) && !keyboardCaptured(gridRoot),
      enabled: () => allowSelectAll && Boolean(scopeKey) && photoCount > 0 && !selectingAll,
      run: () => selectScope({ toggle: true }),
    });
    window.addEventListener('redlnx:library-select-all', selectAll);
    return () => { stop(); window.removeEventListener('redlnx:library-select-all', selectAll); };
  });

  $effect(() => {
    const rowHeight = zoomRowHeight();
    const gap = appearance.photoGap;
    if (!active) return;
    untrack(() => {
      const key = `${rowHeight}:${gap}`;
      if (appliedLayout === key) return;
      appliedLayout = key;
      for (const section of sections) {
        if (!section.manager) continue;
        section.manager.setLayoutOptions({ rowHeight, gap });
        section.manager.updateViewportGeometry(false);
      }
      searchManager.setLayoutOptions({ rowHeight, gap });
      searchManager.updateViewportGeometry(false);
      geometryDirty = true;
      scheduleSync();
      scheduleTimelineWork();
    });
  });

  function timelineContext() {
    const list = [];
    for (const section of sections) {
      if (section.assets) list.push(...section.assets);
    }
    return list;
  }

  function visibleOrder(origin) {
    if (origin === 'cull') return cullEntries.map((entry) => entry.asset);
    return origin === 'search' ? searchResults || [] : timelineContext();
  }

  // Cull cells ask for their thumbnails when they scroll into view, batched
  // per frame; the month timeline does the same through its layout manager.
  const cullThumbQueue = new Map();
  let cullThumbFrame = null;
  function cullThumb(node, asset) {
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        cullThumbQueue.set(String(asset.asset_id), asset);
        cullThumbFrame ??= requestAnimationFrame(() => {
          cullThumbFrame = null;
          const batch = [...cullThumbQueue.values()];
          cullThumbQueue.clear();
          void requestAssetThumbnails(batch, { isCurrent: () => Boolean(cullShown) });
        });
      },
      { rootMargin: '400px 0px' },
    );
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }

  // In All, show the photo's verdict so the whole shoot reads at a glance;
  // inside a specific tab the tab itself already names the bucket.
  function cullRoleLabel(entry) {
    return cullAssist.tab === 'all' ? t(`catalog.smartCullRole.${entry.role}`) : '';
  }

  function burstActionLabel(entry) {
    if (!entry.burstSeries) return '';
    if (cullAssist.tab === 'keep') {
      return entry.burstExtra > 0 ? `+${entry.burstExtra}` : t('catalog.smartCullCompareShort');
    }
    return entry.burstHasKeep ? t('catalog.smartCullVsKeep') : t('catalog.smartCullCompareShort');
  }

  function compareBurstEntry(entry) {
    if (!entry.burstSeries) return;
    openCullCompare(entry.burstSeries, entry.asset.path);
  }

  function cullStateForAsset(asset) {
    if (!cullShown || !asset?.path) return null;
    const decision = cullAssist.decisions[asset.path];
    const proposal = cullAssist.proposals[asset.path] || null;
    let kept;
    if (decision === 'keep') kept = true;
    else if (decision === 'drop') kept = false;
    else kept = !proposal || proposal.role === 'best' || proposal.role === 'single';
    const burst = proposal?.series
      ? cullShown.bursts.find((item) => item.series === proposal.series)
      : null;
    return { kept, burstSeries: burst ? burst.series : '' };
  }

  function openViewer(asset, origin) {
    const list = visibleOrder(origin);
    const found = list.findIndex((card) =>
      asset.variant_id
        ? card.variant_id === asset.variant_id
        : card.asset_id === asset.asset_id,
    );
    if (found < 0) return;
    viewerItems = list;
    viewerIndex = found;
    viewerOrigin = origin;
    viewerOpen = true;
    if (kind !== 'grid' && origin !== 'cull') void completeViewerScope();
  }

  async function completeViewerScope() {
    const request = ++viewerRequest;
    const session = contextEpoch;
    const current = context;
    const isCurrent = () => viewerOpen && active && session === contextEpoch && request === viewerRequest;
    viewerCompleting = true;
    try {
      const result = await loadCompleteAssetScope({
        batchSize: 5000,
        fetchPage: (offset, limit) => currentInvoker(limit, offset, true, current)(),
        isCurrent,
      });
      if (!result || !isCurrent()) return;
      const selected = selectionKeyOf(viewerItems[viewerIndex]);
      const index = result.hits.findIndex((asset) => selectionKeyOf(asset) === selected);
      if (index < 0) return;
      viewerItems = result.hits;
      viewerIndex = index;
    } catch (error) {
      if (isCurrent()) showToast(String(error), 'error');
    } finally {
      if (request === viewerRequest) viewerCompleting = false;
    }
  }

  // Open a "Similar" photo: jump to it if in the set, else splice it in after
  // the current photo (it may be outside the active bucket/filter).
  function openSimilar(card) {
    const found = viewerItems.findIndex((c) =>
      card.variant_id ? c.variant_id === card.variant_id : c.asset_id === card.asset_id,
    );
    if (found >= 0) {
      viewerIndex = found;
      return;
    }
    viewerItems = [
      ...viewerItems.slice(0, viewerIndex + 1),
      card,
      ...viewerItems.slice(viewerIndex + 1),
    ];
    viewerIndex = viewerIndex + 1;
  }

  function openCollection(collection) {
    viewerOpen = false;
    setBrowserLocation('collection', collection.id);
  }

  // A face clicked in a photo opens its person in that photo's event: the
  // event's folder and span of captures, filters the person's view can drop.
  async function openPerson(person) {
    viewerOpen = false;
    const span = person.assetId ? await eventSpan(person.assetId).catch(() => null) : null;
    setBrowserLocation('person', person.id);
    if (!span?.folder) return;
    const facets = { folder_exact: span.folder };
    if (span.from) facets.capture_from = span.from;
    if (span.to) facets.capture_to = new Date(Date.parse(span.to) + 1000).toISOString();
    applyComposedFilter('', facets, '');
  }

  function openMissing() {
    viewerOpen = false;
    openMissingPanel();
  }

  function openFacet(request) {
    viewerOpen = false;
    clearLibraryFilter();
    applyFacetFilter(request.facets, request.label);
    setViewMode('grid');
  }

  function directoryOf(path) {
    const value = String(path || '');
    const split = Math.max(value.lastIndexOf('/'), value.lastIndexOf('\\'));
    return split > 0 ? value.slice(0, split) : '';
  }

  function pathScope(kind, key, sort) {
    if (isRootScopeKey(key)) return null;
    return { kind, key, sort };
  }

  function viewFacets() {
    if (libraryFilter.text.trim() || libraryFilter.smartId) return null;
    const facets = context?.facets || {};
    return Object.keys(facets).length > 1 ? null : facets;
  }

  function viewScope(path, origin) {
    const facets = viewFacets();
    if (!facets) return null;
    if (facets.collection_exact) {
      return { kind: 'collection', key: facets.collection_exact, direct: true, sort: sortParam() };
    }
    if (facets.collection_id) {
      return { kind: 'collection', key: facets.collection_id, sort: sortParam() };
    }
    if (facets.folder_exact) return pathScope('folder', facets.folder_exact, sortParam());
    if (facets.folder) return pathScope('folder-tree', facets.folder, sortParam());
    if (origin === 'timeline' && !Object.keys(facets).length) {
      return pathScope('folder', directoryOf(path), null);
    }
    return null;
  }

  function editContext(path, list, origin) {
    const view = Array.isArray(list) ? list : [];
    const scope = viewScope(path, origin) || { kind: 'selection', key: origin };
    const selected = Object.values(librarySelection.assets);
    let scoped = scope.kind === 'selection' && selected.length ? selected : view;
    if (scope.kind === 'folder' && origin === 'timeline') {
      const directory = scope.key.toLocaleLowerCase();
      scoped = scoped.filter(
        (asset) => directoryOf(asset.path).toLocaleLowerCase() === directory,
      );
    }
    const anchor = scoped.findIndex((asset) => asset.path === path);
    if (anchor < 0) return null;
    // The list holds rows, the scope's offsets count photos: a photo with
    // copies is several rows, kept whole at both ends of the window.
    const photo = (asset) => String(asset.asset_id);
    const photos = (rows) => new Set(rows.map(photo)).size;
    let start = Math.max(0, anchor - EDIT_CONTEXT_SEED_RADIUS);
    while (start > 0 && photo(scoped[start - 1]) === photo(scoped[start])) start -= 1;
    let end = Math.min(scoped.length, anchor + EDIT_CONTEXT_SEED_RADIUS + 1);
    while (end < scoped.length && photo(scoped[end]) === photo(scoped[end - 1])) end += 1;
    const seed = scoped.slice(start, end);
    const seedOffset = photos(scoped.slice(0, start));
    return {
      scope,
      anchorPath: path,
      seed,
      seedOffset,
      seedEndOffset: seedOffset + photos(seed),
      total: scope.kind === 'selection' ? photos(scoped) : 0,
    };
  }

  // A photo renamed or moved inside its own folder is looked for there, by
  // content, before the relocate dialog: one unique match re-links silently.
  // Never from a volume root, which would walk the whole drive.
  async function relinkInPlace(asset, path) {
    const folder = String(path).replace(/[\\/][^\\/]*$/, '');
    if (!folder || folder === path || /^([A-Za-z]:)?$/.test(folder)) return '';
    const ids = [String(asset.asset_id)];
    const preview = await libraryRelocatePreview(ids, folder).catch(() => null);
    if (preview?.matches?.length !== 1) return '';
    const moved = await libraryRelocateApply(ids, folder).then(() => true, () => false);
    if (!moved) return '';
    forgetAssetAvailability([asset.asset_id]);
    bumpLibraryData();
    showToast(t('catalog.sourceRelinked', { path: preview.matches[0].new_path }), 'success');
    return catalogPath(preview.matches[0].new_path);
  }

  async function developPhoto(path, list = [], origin = 'timeline') {
    const asset = list.find((item) => item.path === path);
    if (asset?.asset_id) {
      const rows = await libraryAssetAvailability([String(asset.asset_id)]).catch(() => []);
      setAssetAvailability(rows);
      const relinked = assetAvailability(asset)?.state === 'missing' ? await relinkInPlace(asset, path) : '';
      if (relinked) {
        window.dispatchEvent(new CustomEvent('redlnx:develop-photo', { detail: { path: relinked } }));
        return;
      }
      if (isUnavailable(asset)) {
        showToast(t('catalog.sourceMissing', { path }), 'error');
        fileAction = { mode: 'relocate', targets: [asset] };
        return;
      }
    }
    const context = editContext(path, list, origin);
    if (context) setEditContext(context);
    shownDevelopPhoto = photoKey(path);
    window.dispatchEvent(new CustomEvent('redlnx:develop-photo', { detail: { path } }));
    navigateToEdit();
  }

  function onSearchScroll() {
    if (!searchScrollEl || !active) return;
    searchManager.scrollTopValue = searchScrollEl.scrollTop - (searchHeaderEl?.offsetHeight || 0);
    searchManager.scrolling = true;
    searchManager.updateSlidingWindow();
    queueSearchThumbs();
    updateSearchBlur();
    rememberPlace();
    reportGridScroll(searchScrollEl.scrollTop);
    publishTimeline({
      months: [],
      scrollTop: searchScrollEl.scrollTop,
      viewportHeight: searchScrollEl.clientHeight,
      totalHeight: searchScrollEl.scrollHeight,
    });
    const nearBottom =
      searchScrollEl.scrollTop + searchScrollEl.clientHeight >= searchScrollEl.scrollHeight - 1200;
    if (nearBottom) loadMoreSearch();
  }

  function searchViewerAssets() {
    if (!searchResults) return [];
    return searchManager.visibleIndices
      .filter((i) => searchResults[i] && searchManager.positions[i])
      .map((i) => ({
        id: searchResults[i].variant_id || searchResults[i].asset_id,
        asset: searchResults[i],
        position: searchManager.positions[i],
      }));
  }

  function queueSearchThumbs() {
    if (!active || mode !== 'search' || !searchResults) return;
    const cards = searchManager.visibleIndices.map((index) => searchResults[index]).filter(Boolean);
    void requestAssetThumbnails(cards, { isCurrent: () => mode === 'search' });
  }

  // A bucket key is a month (2015-06), a day (2015-06-21) or an hour
  // (2015-06-21 01); the header reads it as a date, the hour beside it.
  function bucketLabel(ym) {
    if (ym === 'unknown') return { date: t('catalog.noDate'), time: '' };
    const match = /^(\d{4})-(\d{2})(?:-(\d{2}))?(?: (\d{2}))?$/.exec(String(ym));
    if (!match) return { date: String(ym), time: '' };
    const [, year, month, day, hour] = match;
    const when = new Date(Number(year), Number(month) - 1, Number(day || 1));
    const locale = getLanguage() || undefined;
    const date = day
      ? when.toLocaleDateString(locale, { day: 'numeric', month: 'long', year: 'numeric' })
      : when.toLocaleDateString(locale, { month: 'long', year: 'numeric' });
    return { date, time: hour ? `${hour}:00` : '' };
  }

  function searchStatusLabel(state) {
    if (state === 'downloading_model') return t('catalog.searchStatusDownloadingModel');
    if (state === 'loading_model') return t('catalog.searchStatusLoadingModel');
    return t('catalog.searchStatusSearching');
  }

  let gridRoot = $state(null);
  let openGradingId = $state(null);
  let pasteState = $state(null);
  let pasteBusy = $state(false);
  let pasteReport = $state(null);
  let hasClipboard = $state(!!getClipboard());
  let gradingBusy = $state(false);
  let pasteControls = [];

  $effect(() => subscribeClipboard((clip, pending) => (hasClipboard = !!clip && !pending)));
  $effect(() => subscribeClipboardHistory((history) => { pasteControls = history.controls || []; }));

  async function copyFromAsset(asset) {
    try {
      const copy = asset.variant_kind && asset.variant_kind !== 'master';
      const adjustments = await readPhotoSettings(asset.path, copy ? asset.variant_id : null);
      await copySettings(adjustments, asset.path);
      const name = basename(asset.path);
      showToast(t('manualEdit.pasteSettings.copied', { name }), 'info');
      // The copy asks once what it carries; pastes then apply it directly.
      pasteReport = null;
      pasteState = { targets: [], mode: 'copy' };
    } catch (err) {
      showToast(String(err), 'error');
    }
  }

  function pasteTargetsFor(asset) {
    const selected = Object.values(librarySelection.assets).filter(isEditablePhoto);
    const targets = selected.length ? selected : asset ? [asset] : [];
    return targets.map((target) => ({
      id: String(target.asset_id),
      path: target.path,
      variant_id: target.variant_kind && target.variant_kind !== 'master' ? target.variant_id : undefined,
    }));
  }

  function openPaste(asset) {
    if (!hasClipboard) return;
    const targets = pasteTargetsFor(asset);
    if (!targets.length) return;
    pasteReport = null;
    pasteState = { targets, mode: 'paste' };
  }

  async function onPasteConfirm(groups) {
    if (pasteState?.mode === 'copy') {
      closePaste();
      return;
    }
    const clip = getClipboard();
    if (!clip || !pasteState) return;
    pasteBusy = true;
    try {
      const targets = pasteState.targets;
      pasteReport = await pasteSettingsBatch(targets, clip.adjustments, groups);
      if (pasteReport.applied) {
        prepareAiDenoiseAfterPaste(clip.adjustments, groups, targets.map((target) => target.path));
      }
      if (!pasteReport.failed && !pasteReport.skipped_stale && !pasteReport.skipped_abstain) {
        announcePaste(groups, pasteControls, targets.length);
        closePaste();
      }
    } catch (err) {
      showToast(String(err), 'error');
    } finally {
      pasteBusy = false;
    }
  }

  function closePaste() {
    pasteState = null;
    pasteReport = null;
  }

  function cullTargets() {
    const selected = Object.values(librarySelection.assets).filter(isEditablePhoto);
    if (selected.length) return selected.map((asset) => asset.path);
    return (searchResults || []).filter(isEditablePhoto).map((asset) => asset.path);
  }

  // The person's face in this photo becomes the face the person is shown by.
  async function coverFromPhoto(asset) {
    try {
      const faces = await photoFaces(asset.asset_id);
      const face = faces.find((entry) => entry.person?.person_id === scopeKey);
      if (!face) return;
      await chooseCover(scopeKey, face.detection_id);
      peopleChanged();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function photoRows(asset, event, origin) {
    if (spray.active || !isEditablePhoto(asset)) return null;
    if (event.target instanceof Element && event.target.closest('.lib-photo-grading')) return null;
    const targets = photoMenuTargets(asset, Object.values(librarySelection.assets));
    return photoMenu({
      personCover: kind === 'person' && scopeKey ? () => void coverFromPhoto(asset) : null,
      personCoverLabel: personName ? t('people.setCoverFor', { name: personName }) : t('people.useAsCover'),
      mergeHdr: canMergePhotos(targets) ? () => mergeHdr(targets) : null,
      mergePanorama: canMergePhotos(targets) ? () => mergePanorama(targets) : null,
      groupStack: canStackPhotos(targets) ? () => void groupStack(asset, targets) : null,
      unstackMerge: mergeSources[asset.asset_id]?.stacked ? () => void setStacked(asset, false) : null,
      unstackPair: isPairRole(mergeSources[asset.asset_id]?.role),
      restackMerge: mergeSources[asset.asset_id]?.stacked === false ? () => void setStacked(asset, true) : null,
      develop: () => developPhoto(asset.path, visibleOrder(origin), origin),
      pick: () => grade(gradingChange('flag', 1), asset),
      reject: () => grade(gradingChange('flag', -1), asset),
      unflag: () => grade(gradingChange('flag', 0), asset),
      flag: commonGrading(targets).flag,
      copySettings: () => copyFromAsset(asset),
      pasteSettings: () => openPaste(asset),
      hasClipboard,
      editInBatch: () => {
        const outcome = sendAssetsToBatch(targets);
        if (outcome.error) showToast(t(`catalog.${outcome.error}`), 'warning');
      },
      editIptc: () => openIptcEditor(targets),
      renamePhotos: () => openPhotoRename(targets),
      timeSync: () => {
        finisherTargets = targets;
        timeSyncOpen = true;
      },
      setLocation: () => queuePhotos(targets, t('catalog.photoCount', { count: targets.length })),
      gpxGeotag: () => openGpxGeotag(targets),
      compare:
        targets.length === 2
          ? () => {
              finisherTargets = targets;
              compareOpen = true;
            }
          : null,
      editExternally: targets.some(isUnavailable) ? null : externalEditEntries(targets),
      printSheet: () => openPrintSheet(targets),
      reveal: () => revealInFileManager(asset.path),
      relocate: isUnavailable(asset)
        ? () => (fileAction = { mode: 'relocate', targets: [asset] })
        : null,
      removeFromCatalog: () => (fileAction = { mode: 'remove', targets: [asset] }),
      deleteFromDisk: () =>
        window.dispatchEvent(new CustomEvent('redlnx:library-disk-delete', { detail: { targets } })),
      deleteCount: targets.length,
    });
  }

  function gradingTargets(asset = null) {
    const selected = Object.values(librarySelection.assets);
    if (selected.length && (!asset || isSelected(selectionKeyOf(asset)))) return selected;
    if (asset) return [asset];
    if (viewerOpen && viewerItems[viewerIndex]) return [viewerItems[viewerIndex]];
    return [];
  }

  $effect(() => onPhotosMoved((pathNow) => {
    if (searchResults) searchResults = atPathsNow(searchResults, pathNow);
    viewerItems = atPathsNow(viewerItems, pathNow);
  }));
  $effect(() => subscribeGradedAssets((updated) => untrack(() => reflectGrading(updated))));

  function reflectGrading(updated) {
    const reflected = reflectGradingLists(
      sections,
      searchResults,
      viewerItems,
      updated,
      gradingOf,
    );
    if (reflected.sections !== sections) sections = reflected.sections;
    if (reflected.searchResults !== searchResults) searchResults = reflected.searchResults;
    if (reflected.viewerItems !== viewerItems) viewerItems = reflected.viewerItems;
    reflectCullGrading(updated);
  }

  async function grade(change, asset = null, explicitTargets = null) {
    const targets = explicitTargets ?? gradingTargets(asset);
    if (!targets.length || gradingBusy) return;
    gradingBusy = true;
    try {
      // The spray paints its ink on every stroke; only a direct grade toggles.
      await saveAssetGrading(targets, explicitTargets ? change : toggledGrading(targets, change));
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      gradingBusy = false;
    }
  }

  // A keyboard grade can drop photos from the filtered view: the grid closes the gap at once.
  async function gradeFromKeyboard(change) {
    const suspend = () => {
      for (const manager of [searchManager, ...sections.map((section) => section.manager)]) {
        if (manager) manager.suspendTransitions = true;
      }
    };
    suspend();
    await grade(change);
    suspend();
  }

  function gridOrigin() {
    if (cullShown) return 'cull';
    return mode === 'search' ? 'search' : 'timeline';
  }

  function scrollGridAssetIntoView(asset, origin, index) {
    dropReveal();
    const pad = 16;
    if (origin === 'search' && searchScrollEl) {
      const position = searchManager.positions[index];
      if (!position) return;
      const top = position.top + (searchHeaderEl?.offsetHeight || 0);
      const bottom = top + position.height;
      if (top < searchScrollEl.scrollTop) {
        searchScrollEl.scrollTop = Math.max(0, top - pad);
      } else if (bottom > searchScrollEl.scrollTop + searchScrollEl.clientHeight) {
        searchScrollEl.scrollTop = Math.max(0, bottom - searchScrollEl.clientHeight + pad);
      }
      onSearchScroll();
      return;
    }
    if (origin === 'timeline' && scrollEl) {
      const key = selectionKeyOf(asset);
      const section = sections.find((entry) => entry.assets?.some((item) => selectionKeyOf(item) === key));
      if (!section?.manager || !section.assets) return;
      if (geometryDirty || sectionGeometry.length !== sections.length) {
        refreshSectionGeometry(scrollEl);
      }
      const geometry = sectionGeometry.find((entry) => entry.ym === section.ym);
      const offset = section.assets.findIndex((item) => selectionKeyOf(item) === key);
      const position = geometry && offset >= 0 ? section.manager.positions[offset] : null;
      if (!position) return;
      const top = geometry.top + position.top;
      const bottom = top + position.height;
      if (top < scrollEl.scrollTop) {
        scrollEl.scrollTop = Math.max(0, top - pad);
      } else if (bottom > scrollEl.scrollTop + scrollEl.clientHeight) {
        scrollEl.scrollTop = Math.max(0, bottom - scrollEl.clientHeight + pad);
      }
      syncSections();
      scheduleTimelineWork();
    }
  }

  function stepGrid(delta) {
    const origin = gridOrigin();
    const list = visibleOrder(origin);
    if (!list.length) return false;
    const anchorKey = selectionAnchor.key;
    let currentIndex = anchorKey ? list.findIndex((item) => selectionKeyOf(item) === anchorKey) : -1;
    if (currentIndex < 0) {
      currentIndex = list.findIndex((item) => isSelected(selectionKeyOf(item)));
    }
    const nextIndex = currentIndex < 0
      ? (delta > 0 ? 0 : list.length - 1)
      : Math.max(0, Math.min(list.length - 1, currentIndex + delta));
    if (currentIndex >= 0 && nextIndex === currentIndex) return false;
    const target = list[nextIndex];
    selectAllVisible([target]);
    setSelectionAnchor(target);
    scrollGridAssetIntoView(target, origin, nextIndex);
    if (origin === 'search' && nextIndex >= list.length - 6 && searchHasMore) {
      void loadMoreSearch();
    }
    return true;
  }

  $effect(() => {
    const visible = () => Boolean(gridRoot?.offsetParent) && !keyboardCaptured(gridRoot);
    // On a resize handle the arrows size what it holds.
    const stepping = () => visible() && (mode === 'timeline' || mode === 'search') && !cullAssist.compareSeries
      && !document.activeElement?.closest('.column-resize-handle');
    const copyEnabled = () => Object.values(librarySelection.assets).filter(isEditablePhoto).length === 1;
    const pasteEnabled = () => hasClipboard && pasteTargetsFor(null).length > 0;
    const cleanups = [
      ...GRADING_SHORTCUTS.map(([id, kind, value]) =>
        registerShortcutHandler(id, {
          when: visible,
          enabled: () => !gradingBusy && gradingTargets().length > 0,
          run: () => gradeFromKeyboard(gradingChange(kind, value)),
        }),
      ),
      registerShortcutHandler('cull.previous', {
        when: stepping,
        enabled: () => visibleOrder(gridOrigin()).length > 0,
        run: () => stepGrid(-1),
      }),
      registerShortcutHandler('cull.next', {
        when: stepping,
        enabled: () => visibleOrder(gridOrigin()).length > 0,
        run: () => stepGrid(1),
      }),
      registerShortcutHandler('cull.rename', {
        when: visible,
        enabled: () => Object.values(librarySelection.assets).some(isEditablePhoto),
        run: () => openPhotoRename(Object.values(librarySelection.assets).filter(isEditablePhoto)),
      }),
      registerShortcutHandler('cull.editExternal', {
        when: visible,
        enabled: () => Object.values(librarySelection.assets).some(isEditablePhoto),
        run: () => void editExternally(Object.values(librarySelection.assets).filter(isEditablePhoto)),
      }),
      registerShortcutHandler('cull.copySettings', {
        when: visible,
        enabled: copyEnabled,
        run: () => {
          const selected = Object.values(librarySelection.assets).filter(isEditablePhoto);
          if (selected.length === 1) void copyFromAsset(selected[0]);
        },
      }),
      registerShortcutHandler('cull.pasteSettings', {
        when: visible,
        enabled: pasteEnabled,
        run: () => openPaste(null),
      }),
      registerShortcutHandler('global.dismiss', {
        when: () => spray.active && visible(),
        run: () => setSprayActive(false),
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });

  function onCellPointerDown(event, asset) {
    if (event.button !== 0 || gradingBusy) return;
    if (spray.active) {
      event.preventDefault();
      beginSprayStroke(asset, (change, targets) => grade(change, null, targets));
      return;
    }
    startPhotoDrag(event, asset);
  }

  $effect(() => {
    const openFileAction = (event) => {
      if (!active) return;
      const targets = event.detail?.targets || [];
      if (targets.length) fileAction = { mode: event.detail?.mode || 'relocate', targets };
    };
    window.addEventListener('redlnx:library-file-action', openFileAction);
    return () => {
      window.removeEventListener('redlnx:library-file-action', openFileAction);
    };
  });

  $effect(() => {
    if (!spray.active) void finishSprayStroke();
  });
</script>

<section class="lib-grid" bind:this={gridRoot}>
  {#if mode === 'loading'}
    {@render header?.()}
    <LibraryStatusNote kind="loading" message={t('catalog.statusLoading')} center />
  {:else if mode === 'browse'}
    <div
      class="lib-grid-scroll"
      class:scrubbed={libraryTimeline.visible}
      bind:this={browseScrollEl}
      onscroll={publishBrowse}
      onwheel={onZoomWheel}
    >
      <div use:observeBrowse>
        {@render header?.()}
        {#if loadError}
          <LibraryStatusNote kind="error" message={loadError} />
          <Button variant="secondary" size="sm" onclick={() => reload()}>{t('catalog.viewerRetry')}</Button>
        {/if}
      </div>
    </div>
  {:else if mode === 'empty'}
    <div class="lib-import-panel">
      <h3>{t('catalog.importTitle')}</h3>
      <p>{t('catalog.importHint')}</p>
      <Button variant="primary" onclick={() => openImport()}>{t('catalog.importAction')}</Button>
      {#if loadError}
        <LibraryStatusNote kind="error" message={loadError} />
      {/if}
    </div>
  {:else}
    {#snippet photoTile(asset, origin, label)}
      {@const sprayedAsset = sprayPreviewOf(sprayKeyOf(asset))}
      <LibraryPhotoTile
        {asset}
        stackCount={mergeSources[asset.asset_id]?.sources.length || 0}
        stackKind={mergeSources[asset.asset_id]?.role || 'hdr'}
        stackSources={mergeSources[asset.asset_id]?.sources || []}
        stacked={Boolean(mergeSources[asset.asset_id]?.stacked)}
        onstack={() => openMergeStack(asset)}
        src={assetThumbnailUrl(asset)}
        {label}
        selected={isSelected(selectionKeyOf(asset))}
        revealed={ringedId === String(asset.asset_id)}
        missing={assetAvailability(asset)?.state === 'missing'}
        showBadges={librarySettings.showBadges}
        spraying={spray.active}
        sprayed={sprayedAsset}
        sprayChange={sprayStroke.change}
        gradingBusy={gradingBusy}
        gradingOpen={openGradingId === String(asset.asset_id)}
        contextRows={(event) => photoRows(asset, event, origin)}
        ongrade={(change) => grade(change, asset)}
        ongradingopen={(open) => (openGradingId = open ? String(asset.asset_id) : null)}
        onspraydown={(event) => onCellPointerDown(event, asset)}
        onsprayover={() => extendSprayStroke(asset)}
        onactivate={(event) => {
          if (consumeDndClick() || spray.active) return;
          if (event.shiftKey) extendSelection(visibleOrder(origin), asset);
          else if (event.ctrlKey || event.metaKey) toggleSelected(asset);
          else {
            setSelectionAnchor(asset);
            if (origin === 'cull') {
              const burst = cullStateForAsset(asset)?.burstSeries;
              if (burst) {
                openCullCompare(burst, asset.path);
                return;
              }
            }
            openViewer(asset, origin);
          }
        }}
        onselect={() => toggleSelected(asset)}
        ondevelop={() => {
          requestVariant(asset.variant_id);
          developPhoto(asset.path, visibleOrder(origin), origin);
        }}
        onopen={() => openViewer(asset, origin)}
      />
    {/snippet}

    {#if mode === 'search'}
      {#if kind === 'grid'}
        <LibrarySearchBar
          sort={searchSortControl}
          collections={searchCollections}
          folders={searchFolders}
          keywords={searchKeywords}
          colorLabel={searchColorLabel}
        />
        <LibraryMissingBanner onreview={openMissing} />
      {/if}
      <div class="lib-grid-scroll-frame">
        <div class="lib-grid-scroll" role="presentation" class:scrubbed={libraryTimeline.visible} bind:this={searchScrollEl} onscroll={onSearchScroll} onwheel={onGridWheel} onpointerdown={dropReveal}>
          <div bind:this={searchHeaderEl} use:observeHeader>
            {@render header?.()}
            {@render photoActions?.()}
          </div>
          {#if searchStatus}
            <div class="lib-search-loading" role="status" aria-live="polite">
              <Spinner size="7.2rem" label={searchStatusLabel(searchStatus)} />
              <span>{searchStatusLabel(searchStatus)}</span>
            </div>
          {:else if searchError}
            <LibraryStatusNote kind="error" message={searchError} center />
          {:else if searchResults && searchResults.length === 0}
            {#if !hasBrowseItems}<LibraryStatusNote message={t('catalog.searchEmpty')} center />{/if}
          {:else if searchResults}
            <AssetLayout
              viewerAssets={searchViewerAssets()}
              manager={searchManager}
              width={searchManager.viewportWidth}
              height={searchManager.bodySectionHeight}
            >
              {#snippet thumbnail({ asset })}
                {@render photoTile(asset, 'search', asset.path)}
              {/snippet}
            </AssetLayout>
          {/if}
        </div>
        <ProgressiveBlur visible={searchBlurVisible} />
      </div>
    {:else}
      <div class="lib-grid-scroll-frame">
        <div
          class="lib-grid-scroll"
          role="presentation"
          class:scrubbed={libraryTimeline.visible}
          bind:this={scrollEl}
          onscroll={onTimelineScroll}
          onwheel={onGridWheel}
          onpointerdown={dropReveal}
        >
          {#if kind === 'grid'}
            <LibrarySearchBar sort={{ options: PHOTO_SORT_OPTIONS, value: searchSortValue, onchange: selectSearchSort }} />
            <LibraryMissingBanner onreview={openMissing} />
          {/if}
          <div use:observeHeader>{@render header?.()}</div>
          {#if kind !== 'grid' && (photoCount || scopeKey)}
            <div class="lib-scope-photohead">
              <span class="lib-scope-count">
                <span>{t('catalog.photoCount', { count: photoCount })}</span>
                {#if scopeKey && kind !== 'person'}
                  <!-- Whether the photos below include the nested folders or
                       collections: it changes this count, so it sits by it. -->
                  <Button
                    size="sm"
                    variant="ghost"
                    selected={libraryBrowser.includeNested}
                    aria-pressed={libraryBrowser.includeNested}
                    onclick={() => setIncludeNested(!libraryBrowser.includeNested)}
                  >
                    {t(kind === 'folder' ? 'catalog.includeSubfolders' : 'catalog.includeSubcollections')}
                  </Button>
                {/if}
              </span>
              {@render photoActions?.()}
            </div>
          {/if}
          {#if loadError}<LibraryStatusNote kind="error" message={loadError} />{/if}
          {#if !photoCount && !hasBrowseItems}<LibraryStatusNote message={t('catalog.searchEmpty')} center />{/if}
          {#if cullPanelOpen}
            <SmartCullBar view={cullShown} />
          {/if}
          {#if cullShown}
            {#if cullAssist.compareSeries && cullShown.bursts.length}
              <SmartCullCompare
                bursts={cullShown.bursts}
                series={cullAssist.compareSeries}
                focusPath={cullAssist.compareFocusPath}
                placeholderFor={assetThumbnailUrl}
              />
            {:else if cullEntries.length === 0}
              <LibraryStatusNote message={t('catalog.smartCullBinEmpty')} center />
            {:else}
              <div
                class="lib-cull-grid"
                style:--cull-tile-w={`${Math.max(205, Math.round(zoomRowHeight() * 1.4))}px`}
              >
                {#each cullEntries as entry (entry.asset.variant_id || entry.asset.asset_id)}
                  {@const roleLabel = cullRoleLabel(entry)}
                  {@const burstLabel = burstActionLabel(entry)}
                  <article class="lib-cull-cell" use:cullThumb={entry.asset}>
                    <div class="lib-cull-media">
                      {@render photoTile(entry.asset, 'cull', entry.asset.path)}
                    </div>
                    <div class="lib-cull-footer">
                      {#if roleLabel}
                        <span class="lib-cull-role role-{entry.role}">{roleLabel}</span>
                      {/if}
                      {#if burstLabel}
                        <button
                          type="button"
                          class="lib-cull-ghost"
                          onclick={() => compareBurstEntry(entry)}
                        >
                          {burstLabel}
                        </button>
                      {/if}
                      {#if entry.bucket === 'keep'}
                        <button
                          type="button"
                          class="lib-cull-decision"
                          onclick={() => dropCullPhoto(entry.asset.path)}
                        >
                          <svg class="lib-cull-btn-icon" viewBox="0 0 16 16" aria-hidden="true">
                            <path d="M4 4l8 8M12 4l-8 8" />
                          </svg>
                          {t('catalog.smartCullDrop')}
                        </button>
                      {:else}
                        <button
                          type="button"
                          class="lib-cull-decision is-keep"
                          onclick={() => keepCullPhoto(entry.asset.path)}
                        >
                          <svg class="lib-cull-btn-icon" viewBox="0 0 16 16" aria-hidden="true">
                            <path d="M3 8.5l3.2 3.2L13 4.8" />
                          </svg>
                          {t('catalog.smartCullRescue')}
                        </button>
                      {/if}
                    </div>
                  </article>
                {/each}
              </div>
            {/if}
          {:else}
          {#each sections as section (section.ym)}
            {@const when = bucketLabel(section.ym)}
            <div class="lib-month">
              <h3 class="lib-month-head">
                <span class="lib-month-date">{when.date}</span>
                {#if when.time}<span class="lib-month-meta">{when.time}</span>{/if}
                <span class="lib-month-meta">{t('catalog.photoCount', { count: section.count })}</span>
              </h3>
              <div
                class="lib-month-body"
                bind:this={section.bodyEl}
                style:height={sectionHeight(section) + 'px'}
              >
                {#if section.manager && section.assets}
                  <AssetLayout
                    viewerAssets={viewerAssetsOf(section)}
                    manager={section.manager}
                    width={viewport.width}
                    height={section.manager.bodySectionHeight}
                  >
                    {#snippet thumbnail({ asset })}
                      {@render photoTile(asset, 'timeline', asset.path)}
                    {/snippet}
                  </AssetLayout>
                {/if}
              </div>
            </div>
          {/each}
          {/if}
        </div>
        <ProgressiveBlur visible={timelineBlurVisible} />
      </div>
    {/if}
  {/if}
</section>

<Modal
  open={confirmSelectAll}
  variant="squircle"
  tone="primary"
  kicker={t('catalog.selectionAllConfirmKicker')}
  title={t('catalog.selectionAllConfirmTitle', { count: photoCount })}
  message={t('catalog.selectionAllConfirmMessage')}
  confirmLabel={t('catalog.selectionAll')}
  cancelLabel={t('common.cancel')}
  onconfirm={commitSelectScope}
  oncancel={() => (confirmSelectAll = false)}
/>

<LibraryFileActionModal
  open={!!fileAction}
  mode={fileAction?.mode}
  targets={fileAction?.targets || []}
  onclose={() => (fileAction = null)}
  onapplied={(report) => {
    const targets = fileAction?.targets || [];
    const removing = fileAction?.mode === 'remove';
    forgetAssetAvailability(targets.map((target) => target.asset_id));
    clearSelection();
    fileAction = null;
    bumpLibraryData();
    void loadMissingGroups();
    const changed = Number(report?.changed ?? targets.length);
    if (!removing) {
      showToast(t('catalog.relocateDone', { count: changed }), 'success');
      return;
    }
    showToast(
      changed === targets.length
        ? t('catalog.removeCatalogDone', { count: changed })
        : t('catalog.removeCatalogPartial', { count: changed, total: targets.length }),
      changed === targets.length ? 'success' : 'warning',
    );
  }}
/>

<PhotoViewerModal
  open={viewerOpen}
  items={viewerItems}
  index={viewerIndex}
  placeholderFor={assetThumbnailUrl}
  onclose={() => (viewerOpen = false)}
  onnavigate={(next) => (viewerIndex = next)}
  onopensimilar={openSimilar}
  onopencollection={openCollection}
  onopenfacet={openFacet}
  onopenperson={openPerson}
  onmore={kind === 'grid' && viewerOrigin === 'search' && searchHasMore ? loadMoreForViewer : null}
  loadingMore={searchLoadingMore || viewerCompleting}
  cullStateFor={viewerOrigin === 'cull' && cullShown ? cullStateForAsset : null}
  oncullkeep={(asset) => keepCullPhoto(asset.path)}
  onculldrop={(asset) => dropCullPhoto(asset.path)}
  oncullcompare={(series, path) => {
    viewerOpen = false;
    openCullCompare(series, path);
  }}
  ondevelop={(path) => {
    viewerOpen = false;
    developPhoto(path, viewerItems, viewerOrigin);
  }}
  onrenamed={(assetId, name) => {
    viewerItems = withRenamedPath(viewerItems, assetId, name);
    // A text search is not queried again on a file change.
    if (searchResults) searchResults = withRenamedPath(searchResults, assetId, name);
  }}
/>

<CaptureTimeSyncModal
  open={timeSyncOpen}
  assets={finisherTargets}
  onclose={() => (timeSyncOpen = false)}
  onapplied={(result) => {
    bumpLibraryData();
    showToast(t('catalog.timeSyncDone', { count: result.updated }), 'success');
  }}
/>

<LibraryCompareModal
  open={compareOpen}
  items={finisherTargets}
  onclose={() => (compareOpen = false)}
/>

<PasteSettingsModal
  open={!!pasteState}
  mode={pasteState?.mode ?? 'paste'}
  targetCount={pasteState?.targets.length ?? 0}
  busy={pasteBusy}
  report={pasteReport}
  onconfirm={onPasteConfirm}
  oncancel={closePaste}
/>

<LibraryMergeStack items={mergeStackItems} kind={mergeStackKind} stacked={mergeStackStacked}
  onstacked={(stacked) => applyStacked(mergeStackItems[0], stacked)} onclose={() => { mergeStackItems = []; }}
  onopen={(asset) => { const items = mergeStackItems; mergeStackItems = []; requestVariant(asset.variant_id); developPhoto(asset.path, items, 'search'); }} />

<style>
  .lib-scope-count {
    display: inline-flex;
    align-items: center;
    gap: var(--space-sm);
  }


  .lib-scope-photohead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-xs);
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
  }

  .lib-grid {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    height: 100%;
    min-height: 0;
    min-width: 0;
  }

  .lib-grid-scroll-frame {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    border-radius: var(--radius);
  }

  .lib-grid-scroll {
    position: relative;
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    scrollbar-gutter: stable;
    border: 0;
    border-radius: var(--radius);
    background: transparent;
  }

  /* The timeline scrubber beside the grid is the scroll control; a second bar is noise. */
  .lib-grid-scroll.scrubbed {
    scrollbar-width: none;
    scrollbar-gutter: auto;
  }
  .lib-grid-scroll.scrubbed::-webkit-scrollbar {
    display: none;
  }

  .lib-grid-scroll::after {
    content: '';
    display: block;
    height: calc(var(--space-xl) * 2);
  }

  /* The search waits in the middle of the results area, where they will
     appear, with the app's spinner rather than a line of text at the top. */
  .lib-search-loading {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    pointer-events: none;
  }

  .lib-month-head {
    display: flex;
    align-items: baseline;
    gap: var(--space-xs);
    margin: 0;
    padding: var(--space-sm) var(--space-xs) var(--space-2xs);
  }
  .lib-month-date {
    color: var(--text);
    font: 600 var(--fs-sm) / 1.2 var(--sans, inherit);
  }
  .lib-month-meta {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
  }

  .lib-month-body {
    position: relative;
  }

  .lib-import-panel {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .lib-import-panel h3 {
    margin: 0;
    color: var(--text);
  }

  .lib-cull-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--cull-tile-w, 220px)), 1fr));
    gap: var(--space-sm) var(--space-xs);
    padding: var(--space-2xs) 0 var(--space-xl);
  }

  .lib-cull-cell {
    display: flex;
    flex-direction: column;
    min-width: 0;
    background: transparent;
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .lib-cull-media {
    position: relative;
    aspect-ratio: 4 / 3;
    background: var(--media-bg);
    --lib-photo-fit: contain;
    --lib-photo-bg: var(--media-bg);
    --lib-photo-radius: var(--radius-sm);
  }

  .lib-cull-footer {
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) 0;
  }

  .lib-cull-role {
    flex: none;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .lib-cull-role.role-best,
  .lib-cull-role.role-kept {
    color: var(--text-bright);
  }

  .lib-cull-role.role-uncertain {
    color: var(--warning);
  }

  .lib-cull-role.role-reject,
  .lib-cull-role.role-dropped {
    color: var(--error);
  }

  .lib-cull-ghost {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    min-height: calc(var(--space-lg) + var(--space-3xs));
    padding: var(--space-2xs) var(--space-xs);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .lib-cull-ghost:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .lib-cull-decision {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    margin-left: auto;
    min-height: calc(var(--space-lg) + var(--space-3xs));
    padding: var(--space-2xs) var(--space-sm);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .lib-cull-decision:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .lib-cull-decision.is-keep {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }

  .lib-cull-decision.is-keep:hover {
    background: var(--bg-elevated);
  }

  .lib-cull-btn-icon {
    flex: none;
    width: var(--fs-xs);
    height: var(--fs-xs);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .lib-cull-ghost:focus-visible,
  .lib-cull-decision:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
