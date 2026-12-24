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
  import { onDestroy, tick, untrack } from 'svelte';
  import PhotoMap from '../molecules/PhotoMap.svelte';
  import PhotoViewerModal from '../molecules/PhotoViewerModal.svelte';
  import LibrarySearchBar from '../molecules/LibrarySearchBar.svelte';
  import LibraryBreadcrumb from '../molecules/LibraryBreadcrumb.svelte';
  import LibraryPhotoTile from '../molecules/LibraryPhotoTile.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import TimelineScrubber from '../lib/library/TimelineScrubber.svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import SidebarSearch from '../molecules/SidebarSearch.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import { formatWallClockDay, wallClockDay } from '../lib/capture-wall-clock.js';
  import { withRenamedPath } from '../lib/renamed-photo.js';
  import { coreStore } from '../lib/store-bridge.js';
  import { navigateToEdit } from '../lib/shell-bridge.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';
  import { libraryFilter, mergedFacets, subscribeGradedAssets, gradingOf, applyComposedFilter, toggleQuickFacet } from '../lib/library/library-filter.svelte.js';
  import { reflectGradingLists } from '../lib/library/library-grid-work.js';
  import { libraryBrowser, setIncludeNested } from '../lib/library/library-browser.svelte.js';
  import { openGpxGeotag, requestGpxPreview, cancelQueuedGpxPreview, applyGeotag, announceGeotag } from '../lib/library/gpx-geotag.svelte.js';
  import {
    mapPlacement, endPlacement, startPlacement, photosSource, scopeSource, queueSource, queueFacets, closeQueue, queueScope,
  } from '../lib/library/map-placement.svelte.js';
  import { consumeDndClick, startPhotoDrag } from '../lib/library/library-dnd.svelte.js';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { scopeAssets } from '../lib/library/scope-actions.js';
  import { libraryView, setMapScope, setMapPanel } from '../lib/library/library-view.svelte.js';
  import { collectionBrowse } from '../lib/library/library-browse.svelte.js';
  import { browserContext } from '../lib/library/browser-context.js';
  import { toggleSelected, isSelected, selectionKeyOf, setEditContext, selectionDragIds } from '../lib/library/library-selection.svelte.js';
  import { setAssetAvailability, isUnavailable } from '../lib/library/library-availability.svelte.js';
  import {
    t, showToast, getLanguage, libraryMapClose, librarySearch, mapPlaceSearch, previewGpxGeotag,
    libraryAssetDetails, libraryAssetAvailability, libraryThumbnail, libraryThumbnailUrl, libraryPreviewLarge,
  } from '../lib/library-bridge.js';
  import { cancelMapReads, requestMapExtent, requestMapViewport, requestMapMembers } from '../lib/library/map-requests.js';

  let extent = $state.raw(null);
  let mapReady = $state(false);
  let fitBounds = $state.raw(null);
  let points = $state.raw([]);
  let viewportBounds = $state(null);
  let loading = $state(false);
  let error = $state('');
  let refresh = $state(0);
  let viewportCount = $state(0);
  let truncated = $state(false);
  // The panel lists a clicked area, or follows the viewport ('view').
  let memberMode = $state(null);
  let memberBounds = $state(null);
  let members = $state.raw([]);
  let memberMonths = $state.raw([]);
  let memberTotal = $state(0);
  let memberLoading = $state(false);
  let memberError = $state('');
  let memberPosition = $state({ top: 0, height: 0 });
  let thumbs = $state.raw({});
  let memberScroll = $state(null);
  let memberEnd = $state(null);
  let settingsOpen = $state(false);
  let viewerItems = $state.raw([]);
  let viewerIndex = $state(0);
  let viewerOpen = $state(false);
  let photoMap = $state(null);
  let placementIds = $state.raw([]);
  let placementPreview = $state.raw(null);
  let placementLoading = $state(false);
  let placementBusy = $state(false);
  let placementError = $state('');
  // Photos on a dropped pin, waiting or staged, leave the "to place" panel, and
  // placed ones stay out until the refreshed list lands.
  let justPlaced = $state.raw(new Set());
  const pendingIds = $derived(new Set([
    ...mapPlacement.staged.flatMap((group) => group.source.ids || []),
    ...(mapPlacement.stage ? placementIds : []),
    ...justPlaced,
  ]));
  const shownQueue = $derived(queueItems.filter((asset) => !pendingIds.has(String(asset.asset_id))));
  const stagedCount = $derived(new Set([...mapPlacement.staged.flatMap((group) => group.source.ids || []), ...placementIds]).size);
  const shownTotal = $derived(Math.max(0, queueTotal - (queueItems.length - shownQueue.length)));
  let queueItems = $state.raw([]);
  let queueTotal = $state(0);
  let queueLoading = $state(false);
  let queueError = $state('');
  let queueScroll = $state(null);
  let queueEnd = $state(null);
  let queueVersion = 0;
  let queueAppend = null;
  let queueFetched = 0;
  const QUEUE_MODE_KEY = 'redlnx.map.queueMode';
  let queueMode = $state(localStorage.getItem(QUEUE_MODE_KEY) === 'precise' ? 'precise' : 'quick');
  let preciseIndex = $state(0);
  let preciseUrl = $state(null);
  let picked = $state.raw(new Set());
  let pickAnchor = -1;
  let gesture = null;
  let swallowClick = false;
  // After a PRECISE placement the pin waits for the next photo to load.
  let repin = $state.raw(null);
  let placeQuery = $state('');
  let places = $state.raw([]);
  let placesBusy = $state(false);
  let placesMessage = $state('');
  let disposed = false;
  let panelDismissed = false;
  let memberAppend = null;
  let scopeVersion = 0;
  let memberVersion = 0;
  let viewportVersion = 0;
  let viewportZoom = 1;
  let contextKey = '';
  let needsFit = true;
  let queryVersion = 0;
  let photoRequest = 0;
  const requestOwner = Symbol('library-map');
  const PAGE_SIZE = 100;
  const DAY_FORMAT = { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' };

  const context = $derived.by(() => {
    const kind = libraryView.mapScope || 'grid';
    const key = kind === 'folder' ? libraryBrowser.folderPath : kind === 'collection' ? libraryBrowser.collectionId : null;
    return browserContext(kind, key, libraryFilter, mergedFacets(), null, libraryBrowser.includeNested);
  });
  const scopeTrail = $derived.by(() => {
    const kind = libraryView.mapScope;
    const key = kind === 'folder' ? libraryBrowser.folderPath : kind === 'collection' ? libraryBrowser.collectionId : null;
    const root = { key: 'all', label: t('catalog.viewMap'), onselect: () => setMapScope('') };
    if (!key) return [root];
    const label = kind === 'folder'
      ? key.split(/[\\/]/).filter(Boolean).pop()
      : collectionBrowse.data?.find((collection) => String(collection.id) === String(key))?.name || libraryFilter.label || String(key);
    return [root, { key: String(key), label, icon: kind }];
  });

  $effect(() => {
    if (!libraryView.mapFocus) return;
    untrack(() => {
      needsFit = true;
      refresh += 1;
    });
  });

  $effect(() => {
    const request = context;
    void libraryFilter.dataRevision;
    void libraryFilter.browseRevision;
    void refresh;
    const changedScope = request.key !== contextKey;
    contextKey = request.key;
    const version = ++scopeVersion;
    viewportVersion += 1;
    memberVersion += 1;
    cancelMapReads(requestOwner);
    extent = null;
    if (changedScope) {
      queryVersion += 1;
      needsFit = true;
      points = [];
      fitBounds = null;
      memberMode = null;
      memberBounds = null;
      members = [];
      memberMonths = [];
      memberTotal = 0;
      viewportCount = 0;
      truncated = false;
      viewportBounds = null;
      viewerOpen = false;
    }
    loading = true;
    error = '';
    let abandoned = false;
    let scopeId;
    const timer = setTimeout(() => void (async () => {
      try {
        const result = await requestMapExtent(requestOwner, request);
        if (!result) return;
        scopeId = result.scopeId;
        if (abandoned || disposed || version !== scopeVersion) {
          void libraryMapClose(scopeId).catch(() => {});
          return;
        }
        extent = result;
        libraryFilter.parsed = result.query;
        if (needsFit) {
          const focus = libraryView.mapFocus;
          fitBounds = focus ? [focus.longitude, focus.latitude, focus.longitude, focus.latitude] : result.bounds;
          libraryView.mapFocus = null;
          needsFit = false;
        }
        mapReady = true;
        if (viewportBounds) changedViewport(viewportBounds, viewportZoom);
        if (memberMode === 'area') void loadMembers(memberBounds);
      } catch (failure) {
        if (!abandoned && !disposed && version === scopeVersion) error = String(failure);
      } finally {
        if (!abandoned && !disposed && version === scopeVersion) loading = false;
      }
    })(), 200);
    return () => {
      abandoned = true;
      clearTimeout(timer);
      cancelMapReads(requestOwner);
      if (scopeId) void libraryMapClose(scopeId).catch(() => {});
    };
  });

  function changedViewport(bounds, zoom) {
    if (disposed) return;
    viewportBounds = bounds;
    viewportZoom = zoom;
    if (!extent?.scopeId) return;
    const job = { scopeId: extent.scopeId, bounds, zoom, version: ++viewportVersion };
    void loadViewport(job);
    if (memberMode === 'view' || (!memberMode && libraryView.mapPanel && !panelDismissed)) openMembers(bounds, 'view');
  }

  async function loadViewport(job) {
    try {
      const result = await requestMapViewport(requestOwner, job.scopeId, job.bounds, job.zoom);
      if (!result || job.version !== viewportVersion || disposed) return;
      points = result.markers;
      viewportCount = result.total;
      truncated = result.truncated;
      error = '';
    } catch (failure) {
      if (job.version === viewportVersion && !disposed) error = String(failure);
    }
  }

  function openMembers(bounds, mode) {
    memberMode = mode;
    void loadMembers(bounds);
  }

  // Offset 0 opens an area; a later offset appends the next page, one at a time.
  function loadMembers(bounds, offset = 0) {
    if (!offset) {
      memberAppend = null;
      return fetchMembers(bounds, 0);
    }
    memberAppend ||= fetchMembers(bounds, offset).finally(() => (memberAppend = null));
    return memberAppend;
  }

  async function fetchMembers(bounds, offset) {
    if (!extent?.scopeId) return;
    const version = offset ? memberVersion : ++memberVersion;
    memberBounds = bounds;
    memberLoading = true;
    memberError = '';
    try {
      const result = await requestMapMembers(requestOwner, extent.scopeId, bounds, offset, PAGE_SIZE);
      if (!result || disposed || version !== memberVersion) return;
      if (!offset) {
        memberMonths = result.months || [];
        memberScroll?.scrollTo({ top: 0 });
      }
      members = offset ? [...members, ...result.assets] : result.assets;
      memberTotal = result.total;
      loadThumbs(result.assets, version);
    } catch (failure) {
      if (!disposed && version === memberVersion) memberError = String(failure);
    } finally {
      if (!disposed && version === memberVersion) memberLoading = false;
    }
  }

  function loadThumbs(assets, version, current = () => !disposed && version === memberVersion) {
    for (const { asset_id: id } of assets) {
      if (thumbs[id]) continue;
      void libraryThumbnail(id, 'visible', current)
        .then((url) => { if (url && current()) thumbs = { ...thumbs, [id]: url }; })
        .catch(() => {});
    }
  }

  function closeMembers() {
    memberVersion += 1;
    memberMode = null;
    memberBounds = null;
    members = [];
    memberMonths = [];
    thumbs = {};
    panelDismissed = true;
  }

  const memberDays = $derived.by(() => {
    const locale = getLanguage() || undefined;
    const days = [];
    members.forEach((asset, index) => {
      const when = asset.capture_ts;
      const key = when ? wallClockDay(when) : 'unknown';
      if (days.at(-1)?.key !== key) days.push({ key, label: when ? formatWallClockDay(when, locale, DAY_FORMAT) : t('catalog.noDate'), items: [] });
      days.at(-1).items.push({ asset, index });
    });
    return days;
  });

  // The rail measures the area in photos: a month's top is how many newer photos precede it.
  const memberTimeline = $derived.by(() => {
    let top = 0;
    const months = memberMonths.map(({ ym, count }) => {
      const month = { ym, top };
      top += count;
      return month;
    });
    return { months, totalHeight: memberTotal, scrollTop: memberPosition.top, viewportHeight: memberPosition.height };
  });

  function trackMemberScroll() {
    if (!memberScroll || !members.length) return;
    const perPixel = members.length / Math.max(1, memberScroll.scrollHeight);
    memberPosition = { top: memberScroll.scrollTop * perPixel, height: memberScroll.clientHeight * perPixel };
  }

  async function jumpMembers(top) {
    const version = memberVersion;
    const target = Math.floor(top);
    while (members.length <= target && members.length < memberTotal && version === memberVersion && !disposed) {
      const loaded = members.length;
      await loadMembers(memberBounds, loaded);
      if (members.length === loaded) break;
    }
    if (version !== memberVersion || disposed) return;
    await tick();
    memberScroll?.querySelector(`[data-index="${Math.min(target, members.length - 1)}"]`)?.scrollIntoView({ block: 'start' });
  }

  $effect(() => {
    void members.length;
    untrack(trackMemberScroll);
    if (!memberEnd || !memberScroll) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting) && members.length < memberTotal) void loadMembers(memberBounds, members.length);
    }, { root: memberScroll, rootMargin: '400px' });
    observer.observe(memberEnd);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (!memberBounds) return;
    const escape = (event) => {
      if (event.key !== 'Escape' || event.defaultPrevented || viewerOpen || settingsOpen) return;
      closeMembers();
    };
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  });

  const dayOf = (value, addDays = 0) => {
    const stamp = Date.parse(value || '');
    return Number.isFinite(stamp) ? new Date(stamp + addDays * 86400000).toISOString().slice(0, 10) : '';
  };
  const dateFrom = $derived(dayOf(libraryFilter.facets?.capture_from));
  const dateTo = $derived(dayOf(libraryFilter.facets?.capture_to, -1));

  // The same capture-date facets as the filter drawer, so grid and map agree.
  function setDates(from, to) {
    const facets = { ...(libraryFilter.facets || {}) };
    delete facets.capture_from;
    delete facets.capture_to;
    if (from) facets.capture_from = new Date(`${from}T00:00:00Z`).toISOString();
    if (to) facets.capture_to = new Date(Date.parse(`${to}T00:00:00Z`) + 86400000).toISOString();
    applyComposedFilter(libraryFilter.text || '', Object.keys(facets).length ? facets : null, libraryFilter.label, { keepQuick: true });
  }

  // The scope's photos go to the "to place" panel, over the whole library's
  // map, where the located photos show where things are.
  function placeScope() {
    const kind = libraryView.mapScope;
    const key = kind === 'folder' ? libraryBrowser.folderPath : libraryBrowser.collectionId;
    if (!key) return;
    queueScope(kind, key, scopeTrail.at(-1)?.label || String(key));
    setMapScope('');
  }

  async function geotagScope() {
    const kind = libraryView.mapScope;
    try {
      const assets = await scopeAssets(kind, kind === 'folder' ? libraryBrowser.folderPath : libraryBrowser.collectionId);
      if (assets.length) openGpxGeotag(assets);
      else showToast(t('catalog.photoCount', { count: 0 }), 'info');
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  // Placement: resolve what is being placed, turn a drop into coordinates,
  // preview the write at the pin, apply it on Place.
  $effect(() => {
    const source = mapPlacement.source;
    void mapPlacement.revision;
    untrack(() => {
      placementIds = [];
      placementPreview = null;
      placementError = '';
    });
    if (!source) return;
    let stale = false;
    source.assets().then((assets) => {
      if (stale) return;
      const ids = [...new Set(assets.map((asset) => String(asset.asset_id ?? '')).filter(Boolean))];
      if (ids.length) {
        placementIds = ids;
        // A staged pin keeps its photos out of the panel and goes into Place all.
        source.ids = ids;
      } else {
        showToast(t('catalog.photoCount', { count: 0 }), 'info');
        endPlacement();
      }
    }).catch((failure) => {
      if (stale) return;
      showToast(String(failure), 'error');
      endPlacement();
    });
    return () => { stale = true; };
  });

  $effect(() => {
    const drop = mapPlacement.drop;
    if (!drop || !photoMap) return;
    const at = photoMap.locate(drop.x, drop.y);
    mapPlacement.drop = null;
    if (at) mapPlacement.point = at;
  });

  const placementRequest = (photoIds, point, overwriteExistingGps) => ({
    paths: [], photoIds, cameraUtcOffsetMinutes: 0, clockCorrectionSeconds: 0, nearestToleranceSeconds: 0,
    maxInterpolationGapSeconds: 300, overwriteExistingGps, includeTrackGeometry: false,
    point: { latitude: point.latitude, longitude: point.longitude, altitudeMeters: null },
  });

  $effect(() => {
    const point = mapPlacement.point;
    const photoIds = placementIds;
    const overwriteExistingGps = mapPlacement.overwrite;
    untrack(() => (placementPreview = null));
    if (!point || !photoIds.length) return;
    let stale = false;
    placementLoading = true;
    placementError = '';
    requestGpxPreview(placementRequest(photoIds, point, overwriteExistingGps))
      .then((result) => { if (!stale && result) placementPreview = result; })
      .catch((failure) => { if (!stale) placementError = String(failure); })
      .finally(() => { if (!stale) placementLoading = false; });
    return () => {
      stale = true;
      placementLoading = false;
    };
  });

  const existingLocations = $derived(placementPreview?.photos.filter((photo) => photo.existingGps).length ?? 0);

  function cancelPlacement() {
    repin = null;
    cancelQueuedGpxPreview();
    endPlacement();
  }

  // The queue panel: the queued photos still without a location, a page at a
  // time; a placement takes the placed ones out.
  function loadQueue(offset = 0) {
    if (!offset) {
      queueAppend = null;
      return fetchQueue(0);
    }
    queueAppend ||= fetchQueue(offset).finally(() => (queueAppend = null));
    return queueAppend;
  }

  async function fetchQueue(offset) {
    const queue = mapPlacement.queue;
    if (!queue) return;
    const version = offset ? queueVersion : ++queueVersion;
    const current = () => !disposed && version === queueVersion && mapPlacement.queue === queue;
    // A search lists an asset once per matching file or variant; the queue
    // places assets, so each shows once.
    const unique = (assets, seen = new Set()) => assets.filter((asset) => {
      const id = String(asset.asset_id ?? '');
      if (!id || seen.has(id)) return false;
      seen.add(id);
      return true;
    });
    if (queue.assets) {
      queueItems = unique(queue.assets);
      queueTotal = queueItems.length;
      loadThumbs(queueItems, version, current);
      return;
    }
    queueLoading = true;
    queueError = '';
    try {
      const response = await librarySearch('', queueFacets(queue), PAGE_SIZE, null, offset, !offset);
      if (!current()) return;
      const hits = response?.hits || [];
      const page = unique(hits, new Set(offset ? queueItems.map((asset) => String(asset.asset_id)) : []));
      queueFetched = offset + hits.length;
      queueItems = offset ? [...queueItems, ...page] : page;
      if (!offset) {
        queueTotal = response?.total ?? hits.length;
        justPlaced = new Set();
      }
      loadThumbs(page, version, current);
    } catch (failure) {
      if (current()) queueError = String(failure);
    } finally {
      if (current()) queueLoading = false;
    }
  }

  // A new queue starts empty; a refresh of the same one (a placement, its
  // undo, a GPS change elsewhere) keeps its tiles until the new list lands.
  let loadedQueueRevision = -1;
  $effect(() => {
    const queue = mapPlacement.queue;
    const revision = mapPlacement.queueRevision;
    void libraryFilter.dataRevision;
    untrack(() => {
      if (!queue || revision !== loadedQueueRevision) {
        queueItems = [];
        queueTotal = 0;
        queueFetched = 0;
        loadedQueueRevision = revision;
      }
      queueError = '';
      if (queue) void loadQueue(0);
    });
  });

  $effect(() => {
    void queueItems.length;
    if (!queueEnd || !queueScroll || mapPlacement.queue?.assets) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting) && queueFetched < queueTotal) void loadQueue(queueFetched);
    }, { root: queueScroll, rootMargin: '400px' });
    observer.observe(queueEnd);
    return () => observer.disconnect();
  });

  // PRECISE: one photo at a time, large, beside the map. A click on the map
  // pins it; Enter places it and the next one comes up.
  const precise = $derived(queueMode === 'precise' && Boolean(mapPlacement.queue));
  const preciseAsset = $derived(precise ? shownQueue[Math.min(preciseIndex, shownQueue.length - 1)] ?? null : null);
  const fileName = (asset) => basename(asset?.path);

  // A new queue starts from its first photo; a placement keeps the place,
  // where the next one slides in.
  $effect(() => {
    void mapPlacement.queueRevision;
    untrack(() => {
      preciseIndex = 0;
      pickAnchor = -1;
      picked = new Set();
      repin = null;
    });
  });

  function setQueueMode(mode) {
    queueMode = mode;
    localStorage.setItem(QUEUE_MODE_KEY, mode);
  }

  $effect(() => {
    const asset = preciseAsset;
    preciseUrl = null;
    if (!asset) return;
    let stale = false;
    libraryPreviewLarge(String(asset.asset_id))
      .then((url) => { if (!stale && url) preciseUrl = url; })
      .catch(() => {});
    return () => { stale = true; };
  });

  // The pin stays where it is while the photo changes: the next one, a skipped
  // one, or the Ctrl/Shift-picked ones all go to the same point until moved.
  function preciseTargets() {
    const chosen = shownQueue.filter((asset) => picked.has(String(asset.asset_id)));
    return chosen.length ? chosen : preciseAsset ? [preciseAsset] : [];
  }

  function pinPrecise(point) {
    const targets = preciseTargets();
    if (!point || !targets.length) return;
    const label = targets.length === 1 ? fileName(targets[0]) : t('catalog.photoCount', { count: targets.length });
    startPlacement(photosSource(targets, label), { point });
  }

  function stepPrecise(delta) {
    preciseIndex = Math.max(0, Math.min(shownQueue.length - 1, preciseIndex + delta));
    picked = new Set();
    pinPrecise(mapPlacement.point);
  }

  $effect(() => {
    const pending = repin;
    const asset = preciseAsset;
    if (!pending || !asset || mapPlacement.source || pending.placed.has(String(asset.asset_id))) return;
    untrack(() => {
      repin = null;
      pinPrecise(pending.point);
    });
  });

  function mapPick(point) {
    repin = null;
    if (mapPlacement.source) mapPlacement.point = point;
    else pinPrecise(point);
  }

  async function findPlace(event) {
    event.preventDefault();
    const query = placeQuery.trim();
    if (!query || placesBusy) return;
    placesBusy = true;
    placesMessage = '';
    try {
      places = await mapPlaceSearch(query);
      if (!places.length) placesMessage = t('catalog.mapPlaceNone');
    } catch (failure) {
      places = [];
      placesMessage = String(failure);
    } finally {
      placesBusy = false;
    }
  }

  function goToPlace(place) {
    photoMap?.focus(place);
    places = [];
    placesMessage = '';
    // Hand the keyboard back to the map: Enter places, it does not search again.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  }

  // A "Photos in view" tile drags the library selection, as the grid does.
  function dragTile(event, asset) {
    if (event.button === 0) startPhotoDrag(event, asset);
  }

  // Picking works as in a file manager: a click picks one, Ctrl/Cmd-click
  // adds or removes one, Shift-click takes the run from the last click
  // (Ctrl/Cmd+Shift adds the run to the picks).
  function pickTile(index, event) {
    const id = String(shownQueue[index].asset_id);
    const adding = event?.ctrlKey || event?.metaKey;
    if (event?.shiftKey && pickAnchor >= 0) {
      const [from, to] = [Math.min(pickAnchor, index), Math.max(pickAnchor, index)];
      const run = shownQueue.slice(from, to + 1).map((asset) => String(asset.asset_id));
      picked = new Set([...(adding ? picked : []), ...run]);
      return;
    }
    if (adding) {
      const next = new Set(picked);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      picked = next;
    } else {
      picked = new Set([id]);
    }
    pickAnchor = index;
  }

  // QUICK picks. PRECISE: a plain click makes the photo current; Ctrl, Cmd or
  // Shift picks from the current photo. Sweeping over tiles picks them like
  // the grid's spray (from an unpicked tile: new pick; from a picked one:
  // extend). Leaving the panel drags the tile or its picks onto the map.
  function tileDown(event, asset, index) {
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey) return;
    endGesture();
    gesture = {
      asset, index, id: String(asset.asset_id), sweeping: false,
      x: event.clientX, y: event.clientY, pointerId: event.pointerId,
      tile: event.currentTarget, panel: event.currentTarget.closest('.members'),
    };
    window.addEventListener('pointermove', gestureMove);
    window.addEventListener('pointerup', gestureUp);
    window.addEventListener('pointercancel', endGesture);
  }

  function gestureMove(motion) {
    const press = gesture;
    if (!press || motion.pointerId !== press.pointerId) return;
    const under = document.elementFromPoint(motion.clientX, motion.clientY);
    if (!press.panel?.contains(under)) {
      endGesture();
      const group = picked.has(press.id) ? [...picked] : [press.id];
      startPhotoDrag(
        { button: 0, clientX: press.x, clientY: press.y, pointerId: press.pointerId, currentTarget: press.tile },
        press.asset,
        group,
      );
      return;
    }
    const index = Number(under?.closest('[data-queue-index]')?.dataset.queueIndex);
    if (!Number.isInteger(index) || (index === press.index && !press.sweeping)) return;
    motion.preventDefault();
    if (!press.sweeping) {
      press.sweeping = true;
      picked = new Set([...(picked.has(press.id) ? picked : []), press.id]);
    }
    const id = String(shownQueue[index]?.asset_id ?? '');
    if (id && !picked.has(id)) picked = new Set([...picked, id]);
  }

  function gestureUp(release) {
    const press = gesture;
    endGesture();
    if (!press?.sweeping || release.pointerId !== press.pointerId) return;
    swallowClick = true;
    pickAnchor = press.index;
    if (precise) pinPrecise(mapPlacement.point);
  }

  function endGesture() {
    gesture = null;
    window.removeEventListener('pointermove', gestureMove);
    window.removeEventListener('pointerup', gestureUp);
    window.removeEventListener('pointercancel', endGesture);
  }

  function queueActivate(asset, index, event) {
    const swept = swallowClick;
    swallowClick = false;
    if (consumeDndClick() || swept) return;
    const multi = event?.ctrlKey || event?.metaKey || event?.shiftKey;
    if (precise && !multi) {
      preciseIndex = index;
      picked = new Set();
      pickAnchor = index;
    } else {
      if (precise && !picked.size && preciseAsset) {
        picked = new Set([String(preciseAsset.asset_id)]);
        pickAnchor = Math.min(preciseIndex, shownQueue.length - 1);
      }
      pickTile(index, event);
    }
    if (precise) pinPrecise(mapPlacement.point);
  }

  function dragPrecise(event) {
    if (event.button !== 0 || !preciseAsset) return;
    event.preventDefault();
    startPhotoDrag(event, preciseAsset, preciseTargets().map((asset) => String(asset.asset_id)));
  }

  // A queued folder or collection reloads with the catalog; queued photos
  // drop the ones just placed.
  function afterPlacement(preview) {
    const queue = mapPlacement.queue;
    if (!queue?.assets) return;
    const placed = new Set(preview.photos.filter((photo) => photo.applicable).map((photo) => photo.photoId));
    const left = queue.assets.filter((asset) => !placed.has(String(asset.asset_id)));
    if (left.length) mapPlacement.queue = { ...queue, assets: left };
    else closeQueue();
  }

  const canPlace = $derived(
    !placementBusy && !placementLoading && Boolean(mapPlacement.staged.length || placementPreview?.applicable),
  );

  async function place() {
    if (!canPlace) return;
    placementBusy = true;
    try {
      if (mapPlacement.staged.length) {
        await placeStaged();
      } else {
        const preview = placementPreview;
        const point = mapPlacement.point;
        await applyGeotag(preview);
        afterPlacement(preview);
        markPlaced(preview);
        if (precise) repin = { point, placed: new Set(preview.photos.map((photo) => photo.photoId)) };
      }
      endPlacement();
      picked = new Set();
      pickAnchor = -1;
    } catch (failure) {
      placementError = String(failure);
    } finally {
      placementBusy = false;
    }
  }

  function markPlaced(preview) {
    const placed = preview.photos.filter((photo) => photo.applicable).map((photo) => photo.photoId);
    justPlaced = new Set([...justPlaced, ...placed]);
  }

  // Every waiting pin, current one last, each re-previewed and written as its
  // own batch under one toast whose Undo reverts all. Written pins leave the
  // stack, so a failure leaves only the rest.
  async function placeStaged() {
    const groups = [
      ...mapPlacement.staged.map((group) => ({ source: group.source, point: group.point, overwrite: group.overwrite, staged: true })),
      { source: mapPlacement.source, point: mapPlacement.point, overwrite: mapPlacement.overwrite },
    ];
    for (const group of groups) {
      group.ids = group.source.ids || [...new Set((await group.source.assets()).map((asset) => String(asset.asset_id)))];
    }
    // A photo dropped twice goes where it was dropped last.
    const later = new Set();
    for (const group of groups.toReversed()) {
      group.ids = group.ids.filter((id) => !later.has(id));
      group.ids.forEach((id) => later.add(id));
    }
    const reports = [];
    try {
      for (const group of groups) {
        if (group.ids.length && group.point) {
          const preview = await previewGpxGeotag(placementRequest(group.ids, group.point, group.overwrite));
          reports.push(preview.applicable
            ? await applyGeotag(preview, { announce: false })
            : { applied: 0, skipped: preview.photos.length + preview.unavailable.length, failed: 0, errors: [] });
          markPlaced(preview);
          afterPlacement(preview);
        }
        if (group.staged) mapPlacement.staged = mapPlacement.staged.slice(1);
      }
    } finally {
      if (reports.length) announceGeotag(reports);
    }
  }

  // Esc drops the pin, Enter places it, the arrow keys walk the PRECISE photos.
  $effect(() => {
    if (!mapPlacement.source && !precise) return;
    const keys = (event) => {
      if (event.defaultPrevented || placementBusy) return;
      if (event.target instanceof Element && event.target.closest('input, textarea, select, button')) return;
      if (event.key === 'Escape' && mapPlacement.source) cancelPlacement();
      else if (event.key === 'Enter' && canPlace) void place();
      else if (precise && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) stepPrecise(event.key === 'ArrowLeft' ? -1 : 1);
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', keys);
    return () => window.removeEventListener('keydown', keys);
  });

  function mapContext(event, point) {
    const selected = selectionDragIds();
    const kind = libraryView.mapScope;
    const key = kind === 'folder' ? libraryBrowser.folderPath : kind === 'collection' ? libraryBrowser.collectionId : null;
    const label = scopeTrail.at(-1)?.label;
    openContextMenu(event, [[
      selected.length && {
        id: 'place-selection',
        icon: 'location',
        label: t('catalog.mapPlaceSelection', { count: selected.length }),
        onselect: () => startPlacement(
          photosSource(selected.map((id) => ({ asset_id: id })), t('catalog.photoCount', { count: selected.length })),
          { point, stage: true },
        ),
      },
      key && {
        id: 'place-scope',
        icon: 'location',
        label: t('catalog.mapPlaceScope', { label }),
        onselect: () => startPlacement(scopeSource(kind, [key], label), { point, stage: true }),
      },
    ]]);
  }

  $effect(() => subscribeGradedAssets((updated) => untrack(() => {
    const reflected = reflectGradingLists([], members, viewerItems, updated, gradingOf);
    if (reflected.searchResults !== members) members = reflected.searchResults;
    if (reflected.viewerItems !== viewerItems) viewerItems = reflected.viewerItems;
    const facets = extent?.query?.facets || libraryFilter.parsed?.facets || context.facets;
    if (['rating_min', 'rating_max', 'pick', 'reject', 'color_label'].some((field) => facets?.[field] != null)) refresh += 1;
  })));

  async function openPhoto(photoId) {
    const version = queryVersion;
    const request = ++photoRequest;
    try {
      const asset = await libraryAssetDetails(photoId);
      if (disposed || version !== queryVersion || request !== photoRequest) return;
      viewerItems = [asset];
      viewerIndex = 0;
      viewerOpen = true;
    } catch (failure) {
      if (!disposed) showToast(String(failure), 'error');
    }
  }

  function viewMember(index) {
    viewerItems = [...members];
    viewerIndex = index;
    viewerOpen = true;
  }

  async function develop(path) {
    const asset = viewerItems.find((row) => row.path === path);
    if (!asset || disposed) return;
    const version = queryVersion;
    const rows = await libraryAssetAvailability([String(asset.asset_id)]).catch(() => []);
    if (disposed || version !== queryVersion) return;
    setAssetAvailability(rows);
    if (isUnavailable(asset)) {
      viewerOpen = false;
      window.dispatchEvent(new CustomEvent('redlnx:library-file-action', { detail: { mode: 'relocate', targets: [asset] } }));
      return;
    }
    setEditContext(viewerItems, path);
    viewerOpen = false;
    window.dispatchEvent(new CustomEvent('redlnx:develop-photo', { detail: { path } }));
    navigateToEdit();
  }

  onDestroy(() => {
    disposed = true;
    if (mapPlacement.source && !placementBusy) cancelPlacement();
    endGesture();
    viewportVersion += 1;
    memberVersion += 1;
    cancelMapReads(requestOwner);
  });
</script>

<div class="library-map">
  <LibrarySearchBar view="map" />
  <header>
    <LibraryBreadcrumb items={scopeTrail} label={t('catalog.viewMap')} />
    <span>{t('catalog.mapCount', { count: extent?.total ?? 0 })}</span>
  </header>
  {#if loading}<p class="state" role="status">{t('catalog.mapLoading')}</p>{/if}
  {#if mapReady}
    <div class="body">
      <PhotoMap
        bind:this={photoMap}
        {points}
        droppable
        pin={mapPlacement.source ? mapPlacement.point : null}
        pins={mapPlacement.staged.map((group) => group.point)}
        onpinsmove={(index, point) => (mapPlacement.staged = mapPlacement.staged.map((group, at) => (at === index ? { ...group, point } : group)))}
        picking={mapPlacement.source ? !mapPlacement.point : Boolean(preciseAsset)}
        onpick={mapPick}
        onpinmove={(point) => (mapPlacement.point = point)}
        oncontext={mapContext}
        initialBounds={fitBounds}
        allowOnlineMaps={$coreStore.settings.allowOnlineMaps === true}
        coverUrl={(id) => libraryThumbnail(id, 'visible')}
        onviewport={changedViewport}
        onselect={openPhoto}
        oncluster={({ bounds }) => openMembers(bounds, 'area')}
        onprivacy={() => openSettingsAt('privacy')}
      >
        {#snippet actions()}
          <form class="place-search" onsubmit={findPlace}>
            <SidebarSearch bind:value={placeQuery} placeholder={t('catalog.mapPlaceSearch')} />
            {#if places.length || placesMessage}
              <div class="place-results" role="listbox" aria-label={t('catalog.mapPlaceSearch')}>
                {#each places as place, index (index)}
                  <button type="button" role="option" aria-selected="false" onclick={() => goToPlace(place)}>{place.label}</button>
                {/each}
                {#if placesMessage}<p class="state">{placesMessage}</p>{/if}
              </div>
            {/if}
          </form>
          <Button variant="ghost" size="sm" aria-pressed={settingsOpen} onclick={() => (settingsOpen = true)}>{t('catalog.mapSettings')}</Button>
        {/snippet}
        {#if mapPlacement.source}
          <div class="placement" role="status">
            <svg viewBox="0 0 28 38" width="12" height="16" aria-hidden="true">
              <path d="M14 1C7 1 1.5 6.5 1.5 13.4 1.5 22.6 14 37 14 37s12.5-14.4 12.5-23.6C26.5 6.5 21 1 14 1z" fill="currentColor" />
            </svg>
            <span class="placement-label">
              {mapPlacement.staged.length
                ? t('catalog.mapPinsCount', { count: mapPlacement.staged.length + 1 })
                : mapPlacement.point ? mapPlacement.source.label : t('catalog.mapPlacePick', { label: mapPlacement.source.label })}
            </span>
            {#if placementError}<span class="error">{placementError}</span>{/if}
            {#if mapPlacement.point && (placementLoading || placementBusy)}
              <span class="checking">
                <Spinner size="var(--space-md)" />
                {t(placementBusy ? 'catalog.mapPlacing' : 'catalog.mapPlaceChecking', { count: placementIds.length })}
              </span>
            {/if}
            {#if placementPreview?.unavailable?.length}
              <span class="unavailable" title={placementPreview.unavailable.join('\n')}>
                {t('catalog.mapPlaceUnavailable', { count: placementPreview.unavailable.length })}
              </span>
            {/if}
            {#if existingLocations}
              <Checkbox
                label={t('catalog.mapPlaceReplace', { count: existingLocations })}
                checked={mapPlacement.overwrite}
                onchange={() => (mapPlacement.overwrite = !mapPlacement.overwrite)}
              />
            {/if}
            <Button variant="ghost" size="sm" disabled={placementBusy} onclick={cancelPlacement}>{t('common.cancel')}</Button>
            {#if mapPlacement.point}
              <Button
                variant="primary"
                size="sm"
                disabled={!canPlace}
                onclick={place}
              >
                {mapPlacement.staged.length
                  ? t('catalog.mapPlaceAllPins', { count: stagedCount })
                  : t('catalog.mapPlaceAction', { count: placementPreview ? placementPreview.applicable : placementIds.length })}
              </Button>
            {/if}
          </div>
        {/if}
        {#if extent && !extent.total && !loading && !mapPlacement.source && !mapPlacement.queue}
          <div class="empty" role="status">
            <span>{t('catalog.mapEmpty')}</span>
            {#if libraryView.mapScope}
              <Button variant="ghost" size="sm" onclick={() => setMapScope('')}>{t('catalog.mapWholeLibrary')}</Button>
              {#if libraryView.mapScope === 'folder' && !libraryBrowser.includeNested}
                <Button variant="ghost" size="sm" onclick={() => setIncludeNested(true)}>{t('catalog.includeSubfolders')}</Button>
              {/if}
              <Button variant="primary" size="sm" onclick={placeScope}>{t('catalog.setLocation')}</Button>
              <Button variant="ghost" size="sm" onclick={geotagScope}>{t('catalog.gpxAction')}</Button>
            {/if}
          </div>
        {/if}
        <button
          type="button"
          class="view-fab"
          disabled={!extent?.scopeId || !viewportBounds || !viewportCount}
          aria-label={t('catalog.mapPhotosInView')}
          onclick={() => openMembers(viewportBounds, 'view')}
        >
          <span class="view-fab-label">{t('catalog.mapPhotosInView')}</span>
          <span class="view-fab-tile">
            <svg viewBox="0 0 32 36" width="44" height="50" aria-hidden="true">
              <rect class="polaroid-frame" x="2" y="1.5" width="28" height="33" rx="1.5" />
              <rect class="polaroid-photo" x="5" y="4.5" width="22" height="21" />
              <path class="polaroid-map" d="M8 10.5l5-2 6 2 5-2v12l-5 2-6-2-5 2z M13 8.5v12 M19 10.5v12" />
            </svg>
          </span>
        </button>
      </PhotoMap>
      {#if mapPlacement.queue}
        <aside class="members" aria-label={mapPlacement.queue.label}>
          <header>
            <span class="placement-label">{mapPlacement.queue.label}, {t('catalog.mapQueueCount', { count: shownTotal })}</span>
            <span class="queue-actions">
              <span class="queue-modes" role="group" aria-label={t('catalog.mapQueueMode')}>
                {#each ['quick', 'precise'] as mode (mode)}
                  <button type="button" class:active={queueMode === mode} aria-pressed={queueMode === mode} onclick={() => setQueueMode(mode)}>
                    {t(mode === 'quick' ? 'catalog.mapQueueQuick' : 'catalog.mapQueuePrecise')}
                  </button>
                {/each}
              </span>
              {#if !precise}
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={!queueTotal || placementBusy}
                  onclick={() => startPlacement(queueSource(mapPlacement.queue))}
                >{t('catalog.mapPlaceAll')}</Button>
              {/if}
              <CloseButton label={t('common.close')} onclick={closeQueue} />
            </span>
          </header>
          {#if preciseAsset}
            <div class="precise">
              <div class="precise-photo">
                <img
                  src={preciseUrl || thumbs[preciseAsset.asset_id] || libraryThumbnailUrl(preciseAsset.asset_id)}
                  alt={fileName(preciseAsset)}
                  draggable="false"
                  onpointerdown={dragPrecise}
                />
              </div>
              <div class="precise-nav">
                <Button variant="ghost" size="sm" aria-label={t('catalog.mapPrevPhoto')} disabled={preciseIndex <= 0} onclick={() => stepPrecise(-1)}>
                  <span class="flip"><MenuIcon name="chevron-right" size={14} /></span>
                </Button>
                <span class="placement-label">
                  {picked.size > 1
                    ? t('catalog.photoCount', { count: picked.size })
                    : `${t('catalog.mapQueuePosition', { index: Math.min(preciseIndex, shownQueue.length - 1) + 1, count: shownTotal })}, ${fileName(preciseAsset)}`}
                </span>
                <Button variant="ghost" size="sm" aria-label={t('catalog.mapNextPhoto')} disabled={preciseIndex >= shownQueue.length - 1} onclick={() => stepPrecise(1)}>
                  <MenuIcon name="chevron-right" size={14} />
                </Button>
              </div>
            </div>
          {/if}
          <div class="members-body">
            <div class="members-scroll" bind:this={queueScroll}>
              {#if queueError}<p class="state error" role="alert">{queueError}</p>{/if}
              <div class="tiles">
                {#each shownQueue as asset, index (asset.asset_id)}
                  <div class="tile" data-queue-index={index}>
                    <LibraryPhotoTile
                      {asset}
                      src={thumbs[asset.asset_id] || libraryThumbnailUrl(asset.asset_id)}
                      label={basename(asset.path)}
                      selected={picked.has(String(asset.asset_id)) || (precise && !picked.size && asset.asset_id === preciseAsset?.asset_id)}
                      onactivate={(event) => queueActivate(asset, index, event)}
                      onselect={() => toggleSelected(asset)}
                      onspraydown={(event) => tileDown(event, asset, index)}
                    />
                  </div>
                {/each}
              </div>
              {#if queueLoading}<div class="panel-loading" class:first={!shownQueue.length}><Spinner size={shownQueue.length ? 'var(--space-lg)' : 'var(--space-xl)'} label={t('common.loading')} /></div>{/if}
              {#if !queueLoading && !queueError && !shownQueue.length}<p class="state">{t('catalog.mapQueueDone')}</p>{/if}
              <div class="members-end" bind:this={queueEnd}></div>
            </div>
          </div>
        </aside>
      {:else if memberBounds}
        <aside class="members" aria-label={t('catalog.mapPhotosInArea')}>
          <header>
            <span>{t('catalog.photoCount', { count: memberTotal })}</span>
            <CloseButton label={t('common.close')} onclick={closeMembers} />
          </header>
          <div class="members-body">
            <div class="members-scroll" id="library-map-members" bind:this={memberScroll} onscroll={trackMemberScroll}>
              {#if memberError}<p class="state error" role="alert">{memberError}</p>{/if}
              {#each memberDays as day (day.key)}
                <h3>{day.label}</h3>
                <div class="tiles">
                  {#each day.items as { asset, index } (asset.asset_id)}
                    <div class="tile" data-index={index}>
                      <LibraryPhotoTile
                        {asset}
                        src={thumbs[asset.asset_id] || libraryThumbnailUrl(asset.asset_id)}
                        label={basename(asset.path)}
                        selected={isSelected(selectionKeyOf(asset))}
                        onactivate={() => { if (!consumeDndClick()) viewMember(index); }}
                        onselect={() => toggleSelected(asset)}
                        onspraydown={(event) => dragTile(event, asset)}
                      />
                    </div>
                  {/each}
                </div>
              {/each}
              {#if memberLoading}<div class="panel-loading" class:first={!members.length}><Spinner size={members.length ? 'var(--space-lg)' : 'var(--space-xl)'} label={t('common.loading')} /></div>{/if}
              <div class="members-end" bind:this={memberEnd}></div>
            </div>
            {#if memberMonths.length > 1}
              <div class="members-rail">
                <TimelineScrubber timeline={memberTimeline} onjump={jumpMembers} controls="library-map-members" />
              </div>
            {/if}
          </div>
        </aside>
      {/if}
    </div>
    {#if extent?.semanticLimited}<p class="state">{t('catalog.mapSemanticLimited', { count: extent.semanticCandidateLimit })}</p>{/if}
    {#if truncated}<p class="state">{t('catalog.mapZoomForMore')}</p>{/if}
  {/if}
  {#if error}<div class="state error" role="alert"><span>{error}</span><Button variant="ghost" size="sm" onclick={() => (refresh += 1)}>{t('catalog.mapRetry')}</Button></div>{/if}
</div>

<EditDialog open={settingsOpen} title={t('catalog.mapSettings')} compact onclose={() => (settingsOpen = false)}>
  <div class="settings">
    <fieldset>
      <legend>{t('catalog.filtersDate')}</legend>
      <label>
        <span>{t('catalog.filtersFrom')}</span>
        <input type="date" value={dateFrom} onchange={(event) => setDates(event.currentTarget.value, dateTo)} />
      </label>
      <label>
        <span>{t('catalog.filtersTo')}</span>
        <input type="date" value={dateTo} onchange={(event) => setDates(dateFrom, event.currentTarget.value)} />
      </label>
      <Button variant="ghost" size="sm" disabled={!dateFrom && !dateTo} onclick={() => setDates('', '')}>{t('catalog.mapAllDates')}</Button>
    </fieldset>
    <Checkbox label={t('catalog.mapPicksOnly')} checked={libraryFilter.quick?.pick === true} onchange={() => toggleQuickFacet('pick', true)} />
    <Checkbox label={t('catalog.mapPanelOnOpen')} checked={libraryView.mapPanel} onchange={() => setMapPanel(!libraryView.mapPanel)} />
  </div>
</EditDialog>

<PhotoViewerModal open={viewerOpen} items={viewerItems} index={viewerIndex} placeholderFor={(asset) => libraryThumbnailUrl(asset.asset_id)} onclose={() => (viewerOpen = false)} onnavigate={(index) => (viewerIndex = index)} ondevelop={develop} onrenamed={(assetId, name) => (viewerItems = withRenamedPath(viewerItems, assetId, name))} />

<style>
  .library-map { display: flex; flex-direction: column; gap: var(--space-xs); min-height: 0; height: 100%; padding-bottom: var(--space-sm); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-xs); color: var(--text-muted); font: var(--fs-xs) / 1.5 var(--mono); }
  .state { margin: 0; color: var(--text-muted); font: var(--fs-xs) / 1.5 var(--mono); }
  .error { color: var(--error); }
  .body { display: flex; flex: 1; min-height: 0; }
  .empty,
  .placement { position: absolute; z-index: 2; bottom: var(--space-xl); left: 50%; display: flex; align-items: center; gap: var(--space-sm); max-width: calc(100% - var(--space-xl)); padding: var(--space-xs) var(--space-sm); border: 1px solid var(--border-light); background: var(--bg-elevated); color: var(--text); font: var(--fs-xs) / 1.5 var(--mono); transform: translateX(-50%); }
  .empty { flex-wrap: wrap; justify-content: center; color: var(--text-muted); }
  .placement svg { flex: none; color: var(--primary); }
  /* The polaroid FAB: a map in a print, tilted at rest; pointing straightens
     it and slides its name out to the left. */
  .view-fab { position: absolute; z-index: 2; right: var(--space-md); bottom: calc(var(--space-xl) * 1.6); display: flex; align-items: center; gap: var(--space-xs); padding: 0; border: 0; background: none; color: var(--text); cursor: pointer; }
  .view-fab-tile { display: grid; flex: none; place-items: center; width: calc(var(--space-xl) * 3); aspect-ratio: 1; border: 1px solid var(--border-light); border-radius: var(--radius-lg); corner-shape: squircle; background: var(--media-bg); box-shadow: 0 6px 18px color-mix(in srgb, var(--shadow-ink) 60%, transparent); transition: border-color var(--dur-fast) var(--ease-hover), transform var(--dur-fast) var(--ease-out); }
  .view-fab svg { filter: drop-shadow(0 3px 6px color-mix(in srgb, var(--shadow-ink) 55%, transparent)); transform: rotate(-7deg); transition: transform var(--dur-fast) var(--ease-out); }
  .view-fab-label { max-width: 0; overflow: hidden; padding: var(--space-2xs) 0; border-radius: var(--radius-sm); background: var(--media-bg); color: var(--text-bright); font: 700 var(--fs-xs) / 1.4 var(--mono); letter-spacing: var(--track-wide); text-transform: uppercase; white-space: nowrap; opacity: 0; transition: max-width var(--dur-base) var(--ease-out), opacity var(--dur-fast) var(--ease-out), padding var(--dur-base) var(--ease-out); }
  .view-fab:not(:disabled):hover .view-fab-tile,
  .view-fab:focus-visible .view-fab-tile { border-color: var(--primary); transform: translateY(-2px); }
  .view-fab:not(:disabled):hover svg,
  .view-fab:focus-visible svg { transform: rotate(0deg) scale(1.06); }
  .view-fab:not(:disabled):hover .view-fab-label,
  .view-fab:focus-visible .view-fab-label { max-width: 16rem; padding: var(--space-2xs) var(--space-sm); opacity: 1; }
  .view-fab:focus-visible { outline: none; }
  .view-fab:disabled { cursor: default; opacity: 0.5; }
  .polaroid-frame { fill: var(--text-bright); }
  .polaroid-photo { fill: var(--media-bg); }
  .polaroid-map { fill: none; stroke: var(--primary); stroke-width: 1.4; stroke-linejoin: round; }
  .placement-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .unavailable { flex: none; color: var(--warning); }
  .checking { display: inline-flex; flex: none; align-items: center; gap: var(--space-2xs); color: var(--text-muted); }
  .panel-loading { display: grid; place-items: center; padding: var(--space-md) 0; }
  .panel-loading.first { min-height: 50%; padding: var(--space-3xl) 0; }
  .queue-actions { display: flex; flex: none; align-items: center; gap: var(--space-2xs); }
  .queue-modes { display: flex; border: 1px solid var(--border); }
  .queue-modes button { padding: var(--space-3xs) var(--space-2xs); border: 0; background: none; color: var(--text-muted); font: 700 var(--fs-2xs) / 1 var(--mono); letter-spacing: var(--track-wide); text-transform: uppercase; cursor: pointer; }
  .queue-modes button.active { background: var(--primary-bg); color: var(--primary); }
  .precise { display: grid; gap: var(--space-2xs); padding: var(--space-sm); border-bottom: 1px solid var(--border); }
  /* A fixed box the photo fits into whatever its orientation. */
  .precise-photo { position: relative; height: clamp(12rem, 38vh, 30rem); overflow: hidden; background: var(--media-bg); }
  .precise-photo img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; cursor: grab; }
  .precise-nav { display: flex; align-items: center; justify-content: space-between; gap: var(--space-2xs); color: var(--text-muted); }
  .flip { display: inline-flex; transform: scaleX(-1); }
  .place-search { position: relative; width: min(18rem, 40vw); }
  .place-results { position: absolute; z-index: 3; top: calc(100% + var(--space-3xs)); left: 0; right: 0; display: grid; max-height: 18rem; overflow-y: auto; border: 1px solid var(--border-light); background: var(--bg-elevated); }
  .place-results button { padding: var(--space-xs) var(--space-sm); border: 0; border-bottom: 1px solid var(--border); background: none; color: var(--text); font: var(--fs-xs) / 1.4 var(--mono); text-align: left; cursor: pointer; }
  .place-results button:hover,
  .place-results button:focus-visible { background: var(--bg-input); outline: none; }
  .place-results .state { padding: var(--space-xs) var(--space-sm); }
  .members { display: flex; flex: 0 0 min(26rem, 42%); flex-direction: column; min-height: 0; border: 1px solid var(--border); border-left: 0; background: var(--bg-elevated); }
  .members header { padding: var(--space-xs) var(--space-sm); border-bottom: 1px solid var(--border); }
  .members-body { display: flex; flex: 1; min-height: 0; }
  .members-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: var(--space-sm); }
  .members-rail { flex: 0 0 calc(var(--space-xl) * 2); min-height: 0; }
  h3 { margin: var(--space-sm) 0 var(--space-xs); color: var(--text); font: 600 var(--fs-xs) / 1.3 var(--mono); }
  h3:first-child { margin-top: 0; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(7rem, 1fr)); gap: var(--space-3xs); }
  .tile { aspect-ratio: 1; }
  .members-end { height: 1px; }
  .settings { display: grid; gap: var(--space-md); color: var(--text); font: var(--fs-xs) / 1.5 var(--mono); }
  fieldset { display: flex; flex-wrap: wrap; align-items: end; gap: var(--space-sm); margin: 0; padding: 0; border: 0; }
  legend { margin-bottom: var(--space-xs); color: var(--text-muted); }
  fieldset label { display: grid; gap: var(--space-3xs); color: var(--text-muted); }
  input[type='date'] { padding: var(--space-3xs) var(--space-2xs); border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--bg-input); color: var(--text); font-size: var(--fs-xs); }
</style>
