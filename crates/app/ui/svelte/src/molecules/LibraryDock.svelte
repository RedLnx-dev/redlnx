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
  import Button from '../atoms/Button.svelte';
  import CaptureTimeSyncModal from './CaptureTimeSyncModal.svelte';
  import CollectionPicker from './CollectionPicker.svelte';
  import LibraryDeleteFromDiskModal from './LibraryDeleteFromDiskModal.svelte';
  import ExportDialog from './ExportDialog.svelte';
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import QuickFilterChips from './QuickFilterChips.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import {
    libraryFilter,
    setQuickRating,
    toggleQuickFacet,
    resetLibraryQuery,
    hasActiveQuery,
    bumpLibraryData,
  } from '../lib/library/library-filter.svelte.js';
  import {
    librarySelection,
    selectionCount,
    selectionList,
    clearSelection,
    spray,
    setSprayActive,
    setSprayInk,
  } from '../lib/library/library-selection.svelte.js';
  import { ZOOM_LEVELS, libraryView, canZoom, zoomBy, zoomIndex } from '../lib/library/library-view.svelte.js';
  import {
    BROWSER_ZOOM_RANGE,
    canBrowserZoom,
    libraryBrowser,
    zoomBrowserBy,
  } from '../lib/library/library-browser.svelte.js';
  import {
    isUnavailable,
    setAssetAvailability,
  } from '../lib/library/library-availability.svelte.js';
  import { sendAssetsToBatch } from '../lib/library/scope-actions.js';
  import { collectionTreeBrowse } from '../lib/library/library-browse.svelte.js';
  import { deleteReportLine } from '../lib/library/delete-report.js';
  import {
    t,
    showToast,
    libraryAssetAvailability,
    libraryCollectionRemoveAssets,
  } from '../lib/library-bridge.js';
  import {
    addAssetsToCollection,
    collectionSource,
    moveAssetsToCollection,
    toggleTargetCollection,
  } from '../lib/library/collection-membership.js';
  import { targetCollectionId } from '../lib/library/library-workspace.svelte.js';
  import { keyboardCaptured, registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { commonGrading, saveAssetGrading, toggledGrading } from '../lib/library/library-grading.js';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { openGpxGeotag } from '../lib/library/gpx-geotag.svelte.js';
  import { openPrintSheet } from '../lib/print-sheet.svelte.js';
  import { canMergePhotos, mergeHdr, mergePanorama } from '../lib/library/photo-merge.js';
  import { cullAssist } from '../lib/library/cull-assist.svelte.js';

  let pickerOpen = $state(false);
  let pickerMove = $state(false);
  let pickerSource = $state(null);
  let pickerIds = $state([]);
  let timeSyncOpen = $state(false);
  let diskDeleteOpen = $state(false);
  let diskDeleteTargets = $state([]);
  let exportOpen = $state(false);
  let exportTargets = $state([]);
  let root = $state(null);
  let gradingBusy = $state(false);

  // A smart collection's photos come from its query: there is nothing to
  // move out of it or remove from it by hand.
  const activeCollectionId = $derived.by(() => {
    const id = libraryView.mode === 'collections'
      ? libraryBrowser.collectionId
      : (libraryFilter.facets?.collection_id ?? null);
    const smart = collectionTreeBrowse.data.some((row) => row.id === id && row.kind === 'smart');
    return smart ? null : id;
  });
  const selectedAssets = $derived(Object.values(librarySelection.assets));
  const unavailableAssets = $derived(selectedAssets.filter(isUnavailable));
  const selectedGrading = $derived(commonGrading(selectedAssets));
  const smartCullActive = $derived.by(() => {
    if (!cullAssist.open || !cullAssist.active || cullAssist.analyzing) return false;
    const scope =
      libraryView.mode === 'folders'
        ? String(libraryBrowser.folderPath ?? '')
        : libraryView.mode === 'collections'
          ? String(libraryBrowser.collectionId ?? '')
          : '';
    return Boolean(scope) && cullAssist.scope === scope;
  });

  const smartCullComparing = $derived(smartCullActive && Boolean(cullAssist.compareSeries));

  $effect(() => {
    if (smartCullActive && spray.active) setSprayActive(false);
  });

  async function resolveSelectionAvailability() {
    const assetIds = selectedAssets
      .map((asset) => String(asset.asset_id ?? ''))
      .filter(Boolean);
    if (!assetIds.length) return;
    const availability = await libraryAssetAvailability(assetIds).catch(() => []);
    setAssetAvailability(availability);
  }

  // The missing actions are offered only when the selection holds missing
  // photos, so the selection's reachability is resolved as it changes.
  $effect(() => {
    if (!selectedAssets.length || selectedAssets.length > 5000) return;
    const timer = setTimeout(() => void resolveSelectionAvailability(), 250);
    return () => clearTimeout(timer);
  });

  async function openFileAction(mode, onlyUnavailable = mode === 'relocate') {
    if (!selectedAssets.length) return;
    await resolveSelectionAvailability();
    const targets = onlyUnavailable ? selectedAssets.filter(isUnavailable) : selectedAssets;
    if (!targets.length) return;
    window.dispatchEvent(
      new CustomEvent('redlnx:library-file-action', { detail: { mode, targets } }),
    );
  }

  function openDiskDelete(targets = selectedAssets) {
    if (!targets.length) return;
    diskDeleteTargets = [...targets];
    diskDeleteOpen = true;
  }

  // The photo context menu asks for the same confirmation, on its own targets.
  $effect(() => {
    const listener = (event) => openDiskDelete(event.detail?.targets || []);
    window.addEventListener('redlnx:library-disk-delete', listener);
    return () => window.removeEventListener('redlnx:library-disk-delete', listener);
  });

  function selectAllInScope() {
    window.dispatchEvent(new CustomEvent('redlnx:library-select-all'));
  }

  function openExport() {
    exportTargets = [...selectedAssets];
    exportOpen = true;
  }

  function editSelectionInBatch() {
    const outcome = sendAssetsToBatch(selectedAssets);
    if (outcome.error) showToast(t(`catalog.${outcome.error}`), 'warning');
  }

  async function addSelectionTo(collectionId, name) {
    pickerOpen = false;
    const done = pickerMove
      ? await moveAssetsToCollection(pickerSource, collectionId, name, pickerIds)
      : await addAssetsToCollection(collectionId, name, pickerIds);
    if (done) clearSelection();
  }

  function toggleSelectionInTarget() {
    const id = targetCollectionId();
    const target = collectionTreeBrowse.data.find((row) => row.id === id && row.kind !== 'smart');
    if (!target) {
      showToast(t('catalog.collectionsNoTarget'), 'info');
      return;
    }
    void toggleTargetCollection(target.id, target.name, selectionList());
  }

  function openCollectionPicker(move) {
    pickerMove = move;
    pickerSource = collectionSource();
    pickerIds = selectionList();
    pickerOpen = true;
  }

  async function removeSelectionFromActive() {
    try {
      const removed = await libraryCollectionRemoveAssets(activeCollectionId, selectionList());
      showToast(t('catalog.collectionsRemoved', { count: removed }), 'success');
      clearSelection();
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  async function gradeSelection(change) {
    if (!selectedAssets.length || gradingBusy) return;
    gradingBusy = true;
    try {
      await saveAssetGrading(selectedAssets, toggledGrading(selectedAssets, change));
    } catch (failure) {
      showToast(String(failure), 'error', { persistent: true });
    } finally {
      gradingBusy = false;
    }
  }

  const TOOLTIP_DELAY_MS = 700;
  const ACTION_ICON_SIZE = 14;

  const selectionActions = $derived(
    [
      canMergePhotos(selectedAssets) && {
        id: 'merge-hdr',
        icon: 'batch',
        label: t('catalog.hdrMerge'),
        run: () => mergeHdr(selectedAssets),
      },
      canMergePhotos(selectedAssets) && {
        id: 'merge-panorama',
        icon: 'batch',
        label: t('catalog.panoramaMerge'),
        run: () => mergePanorama(selectedAssets),
      },
      {
        id: 'batch',
        icon: 'batch',
        label: t('catalog.batchEditAction'),
        run: editSelectionInBatch,
      },
      {
        id: 'collection-add',
        icon: 'collection-add',
        label: t('catalog.collectionsCopyTo'),
        run: () => openCollectionPicker(false),
      },
      activeCollectionId && {
        id: 'collection-move',
        icon: 'collection',
        label: t('catalog.collectionsMoveTo'),
        run: () => openCollectionPicker(true),
      },
      activeCollectionId && {
        id: 'collection-remove',
        icon: 'collection-remove',
        label: t('catalog.collectionsRemoveFrom'),
        run: removeSelectionFromActive,
      },
      selectionCount() >= 2 && {
        id: 'time-sync',
        icon: 'time',
        label: t('catalog.timeSyncAction'),
        run: () => (timeSyncOpen = true),
      },
      {
        id: 'gpx-geotag',
        icon: 'location',
        label: t('catalog.gpxAction'),
        run: () => openGpxGeotag(selectedAssets),
      },
      {
        id: 'print',
        icon: 'print',
        label: t('print.open'),
        run: () => openPrintSheet(selectedAssets),
      },
      {
        id: 'remove-catalog',
        icon: 'remove',
        label: t('catalog.removeCatalogAction'),
        danger: true,
        run: () => openFileAction('remove'),
      },
      unavailableAssets.length > 0 && {
        id: 'remove-missing',
        icon: 'remove',
        label: t('catalog.removeMissingAction', { count: unavailableAssets.length }),
        danger: true,
        run: () => openFileAction('remove', true),
      },
      unavailableAssets.length > 0 && {
        id: 'relocate',
        icon: 'relocate',
        label: t('catalog.relocateAction'),
        run: () => openFileAction('relocate'),
      },
      {
        id: 'delete-disk',
        icon: 'delete-disk',
        label: t(selectionCount() === 1 ? 'catalog.deleteDiskActionOne' : 'catalog.deleteDiskAction'),
        danger: true,
        run: () => openDiskDelete(),
      },
      {
        id: 'clear-selection',
        icon: 'clear-selection',
        label: t('catalog.selectionClear'),
        dashed: true,
        run: clearSelection,
      },
    ].filter(Boolean),
  );

  // Merge actions appear only for compatible RAW selections.
  const PRIMARY_ACTIONS = new Set(['merge-hdr', 'merge-panorama', 'batch', 'collection-add', 'relocate', 'remove-missing']);
  const primaryActions = $derived(selectionActions.filter((action) => PRIMARY_ACTIONS.has(action.id)));
  const menuActions = $derived(
    selectionActions.filter((action) => !PRIMARY_ACTIONS.has(action.id) && action.id !== 'clear-selection'),
  );

  function openMoreMenu(event) {
    const anchor = event.currentTarget;
    const safe = menuActions.filter((action) => !action.danger);
    const danger = menuActions.filter((action) => action.danger);
    const row = (action) => ({ id: action.id, icon: action.icon, label: action.label, danger: action.danger, onselect: action.run });
    const extra = ['folders', 'collections'].includes(libraryView.mode) && libraryBrowser.selectAllEnabled
      ? [{ id: 'select-all', icon: 'select-all', label: t('catalog.selectionAll'), onselect: selectAllInScope }]
      : [];
    openContextMenu(
      { currentTarget: anchor, preventDefault() {}, stopPropagation() {} },
      [extra, safe.map(row), danger.map(row)],
    );
  }

  function canActiveZoom(delta) {
    if (libraryView.mode === 'map') return false;
    return libraryView.mode === 'grid' ? canZoom(delta) : canBrowserZoom(delta);
  }

  function zoomActive(delta) {
    zoomBy(delta);
    if (libraryView.mode !== 'grid') zoomBrowserBy(delta);
  }

  // The slider runs over the scale of the view on screen: the photo grid's, or
  // the shorter one of the folder and collection cards.
  const zoomRange = $derived(
    libraryView.mode === 'grid'
      ? { min: 0, max: ZOOM_LEVELS.length - 1, value: zoomIndex() }
      : { min: BROWSER_ZOOM_RANGE[0], max: BROWSER_ZOOM_RANGE[1], value: libraryBrowser.zoomIndex },
  );

  $effect(() => {
    const visible = () => Boolean(root?.offsetParent) && !keyboardCaptured(root);
    const cleanups = [
      registerShortcutHandler('cull.zoomIn', {
        when: visible,
        enabled: () => canActiveZoom(1),
        run: () => zoomActive(1),
      }),
      registerShortcutHandler('cull.zoomOut', {
        when: visible,
        enabled: () => canActiveZoom(-1),
        run: () => zoomActive(-1),
      }),
      registerShortcutHandler('cull.targetCollection', {
        when: visible,
        enabled: () => selectionCount() > 0,
        run: toggleSelectionInTarget,
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });
</script>

{#if !smartCullComparing}
<div class="lib-dock" class:is-selecting={selectionCount() > 0} bind:this={root}>
  {#if selectionCount() > 0}
    <div class="lib-dock-group" role="group" aria-label={t('catalog.selectionCount', { count: selectionCount() })}>
      <button
        type="button"
        class="lib-dock-chip lib-dock-close"
        aria-label={t('catalog.selectionClear')}
        onclick={clearSelection}
      >
        <svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true">
          <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
        </svg>
      </button>
      <span class="lib-dock-label is-strong">{t('catalog.selectionCount', { count: selectionCount() })}</span>
    </div>

    <span class="lib-dock-divider"></span>

    <LibraryGradingPicker
      rating={selectedGrading.rating ?? 0}
      color={selectedGrading.color ?? 0}
      flag={selectedGrading.flag ?? 0}
      busy={gradingBusy}
      onchange={gradeSelection}
    />

    <span class="lib-dock-divider"></span>

    <div class="lib-dock-group" role="group">
      {#each primaryActions as action (action.id)}
        <button type="button" class="lib-dock-chip lib-dock-action" class:danger={action.danger} onclick={action.run}>
          <MenuIcon name={action.icon} size={ACTION_ICON_SIZE} />
          {action.label}
        </button>
      {/each}
      {#if menuActions.length}
        <button
          type="button"
          class="lib-dock-chip lib-dock-more"
          aria-haspopup="menu"
          aria-label={t('catalog.selectionMore')}
          onclick={openMoreMenu}
        >
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <circle cx="3.5" cy="8" r="1.3" /><circle cx="8" cy="8" r="1.3" /><circle cx="12.5" cy="8" r="1.3" />
          </svg>
        </button>
      {/if}
    </div>

    <span class="lib-dock-divider"></span>
    <Button variant="primary" size="lg" onclick={openExport}>
      <svg class="lib-dock-export-icon" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13.5h10" />
      </svg>
      {t('post.exportAction')}
    </Button>
  {:else}
    {#if !smartCullActive}
      <div class="lib-dock-group" role="group" aria-label={t('catalog.sprayLabel')}>
        <button
          type="button"
          class="lib-dock-chip"
          class:active={spray.active}
          aria-pressed={spray.active}
          onclick={() => setSprayActive(!spray.active)}
        >
          <svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true">
            <path
              d="M6 6h4v8H6z M7 6V4h2v2 M11 2.5h.01 M13 4h.01 M13 6h.01"
              fill="none"
              stroke="currentColor"
              stroke-width="1.4"
              stroke-linecap="round"
            />
          </svg>
          {t('catalog.sprayLabel')}
        </button>
        {#if spray.active}
          <LibraryGradingPicker
            rating={spray.ink.kind === 'rating' ? spray.ink.value : 0}
            color={spray.ink.kind === 'color' ? spray.ink.value : 0}
            flag={spray.ink.kind === 'flag' ? spray.ink.value : 0}
            activeKind={spray.ink.kind}
            onchange={setSprayInk}
          />
        {/if}
      </div>

      <span class="lib-dock-divider"></span>

      {#if ['folders', 'collections'].includes(libraryView.mode) && libraryBrowser.selectAllEnabled}
        <Tooltip text={t('catalog.selectionAll')} placement="top" delay={TOOLTIP_DELAY_MS}>
          <button
            type="button"
            class="lib-dock-chip"
            aria-label={t('catalog.selectionAll')}
            onclick={selectAllInScope}
          >
            <MenuIcon name="select-all" size={ACTION_ICON_SIZE} />
          </button>
        </Tooltip>
        <span class="lib-dock-divider"></span>
      {/if}

      <!-- What the grid shows, boxed under its name so its stars and colours
           never read as the ones that grade a photo. -->
      <span class="lib-dock-view">
        <QuickFilterChips
          label={t('catalog.quickFiltersShow')}
          value={libraryFilter.quick}
          ontoggle={toggleQuickFacet}
          onrating={setQuickRating}
          onclear={resetLibraryQuery}
          canClear={hasActiveQuery()}
          showMissing
        />
      </span>

      <span class="lib-dock-divider"></span>
    {/if}

    <div class="lib-dock-group lib-dock-zoom">
      <!-- Smaller thumbnails: more, smaller tiles. -->
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        <path d="M2 2h3v3H2zM6.5 2h3v3h-3zM11 2h3v3h-3zM2 6.5h3v3H2zM6.5 6.5h3v3h-3zM11 6.5h3v3h-3zM2 11h3v3H2zM6.5 11h3v3h-3zM11 11h3v3h-3z" fill="currentColor" />
      </svg>
      <span
        class="lib-dock-zoom-slider"
        style:--range-progress={`${((zoomRange.value - zoomRange.min) / (zoomRange.max - zoomRange.min)) * 100}%`}
      >
        <span class="lib-dock-zoom-track" aria-hidden="true"></span>
        <input
          type="range"
          class="lib-dock-zoom-range"
          min={zoomRange.min}
          max={zoomRange.max}
          step="1"
          value={zoomRange.value}
          disabled={libraryView.mode === 'map'}
          aria-label={t('catalog.zoomLabel')}
          oninput={(event) => zoomActive(Number(event.currentTarget.value) - zoomRange.value)}
        />
      </span>
      <!-- Larger thumbnails: fewer, bigger tiles. -->
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        <path d="M2 2h5.3v5.3H2zM8.7 2H14v5.3H8.7zM2 8.7h5.3V14H2zM8.7 8.7H14V14H8.7z" fill="currentColor" />
      </svg>
    </div>
  {/if}

  {#if pickerOpen}
    <div class="lib-dock-picker">
      <CollectionPicker
        title={t(pickerMove ? 'catalog.collectionsMoveTo' : 'catalog.collectionsCopyTo')}
        excludedId={pickerMove ? pickerSource?.id : null}
        onpick={addSelectionTo} onclose={() => (pickerOpen = false)} />
    </div>
  {/if}
</div>
{/if}

<ExportDialog
  open={exportOpen}
  photos={exportTargets}
  onclose={() => (exportOpen = false)}
/>

<LibraryDeleteFromDiskModal
  open={diskDeleteOpen}
  targets={diskDeleteTargets}
  onclose={() => (diskDeleteOpen = false)}
  onapplied={(report) => {
    clearSelection();
    bumpLibraryData();
    showToast(deleteReportLine(report), report.stopped ? 'warning' : 'success');
  }}
/>

<CaptureTimeSyncModal
  open={timeSyncOpen}
  assets={selectedAssets}
  onclose={() => (timeSyncOpen = false)}
  onapplied={(result) => {
    bumpLibraryData();
    showToast(t('catalog.timeSyncDone', { count: result.updated }), 'success');
  }}
/>

<style>
  /* Centred on the photos left visible: an open drawer beside them covers
     the right of the column (`--lib-page-covered`). */
  .lib-dock {
    position: absolute;
    bottom: var(--space-sm);
    left: calc((100% - var(--lib-page-covered, 0px)) / 2);
    z-index: var(--z-float);
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    max-width: calc(100vw - var(--space-xl) * 4);
    padding: var(--space-2xs) var(--space-sm);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    transform: translateX(-50%);
  }

  .lib-dock-group {
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    gap: var(--space-3xs);
  }

  .lib-dock-divider {
    flex: none;
    align-self: stretch;
    width: 1px;
    background: var(--border);
  }

  .lib-dock-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid transparent;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
  }

  .lib-dock-chip:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .lib-dock-chip.active {
    border-color: var(--primary-border);
    background: var(--bg-input);
    color: var(--primary);
  }

  .lib-dock-chip:disabled {
    opacity: 0.4;
    cursor: default;
  }

  /* Thumbnail size, on the develop slider's rail and thumb (Slider.svelte): the
     same tokens, the trail filled up to the thumb and a gap around it. */
  .lib-dock-zoom {
    gap: var(--space-xs);
    padding-inline: var(--space-2xs);
    color: var(--text-muted);
  }

  .lib-dock-zoom svg {
    flex: none;
  }

  .lib-dock-zoom-slider {
    --zoom-track: color-mix(in srgb, var(--text-muted) 28%, transparent);
    --zoom-fill: color-mix(in srgb, var(--text-muted) 67%, transparent);
    --zoom-void-start: max(0%, calc(var(--range-progress) - var(--slider-thumb-void-inline)));
    --zoom-void-end: min(100%, calc(var(--range-progress) + var(--slider-thumb-void-inline)));

    display: grid;
    align-items: center;
    width: calc(var(--space-xl) * 3.5);
  }

  .lib-dock-zoom-track {
    grid-area: 1 / 1;
    height: var(--slider-track-size);
    background: linear-gradient(
        90deg,
        transparent 0,
        var(--zoom-fill) min(var(--slider-trail-fade), var(--zoom-void-start)),
        var(--zoom-fill) var(--zoom-void-start),
        transparent var(--zoom-void-start),
        transparent var(--zoom-void-end),
        var(--zoom-track) var(--zoom-void-end),
        var(--zoom-track) max(calc(100% - var(--slider-edge-fade)), var(--zoom-void-end)),
        transparent 100%
      )
      center / calc(100% - var(--slider-thumb-width)) 100% no-repeat;
    pointer-events: none;
  }

  .lib-dock-zoom-range {
    grid-area: 1 / 1;
    width: 100%;
    height: var(--slider-hit-size);
    margin: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .lib-dock-zoom-range::-webkit-slider-runnable-track {
    height: var(--slider-track-size);
    border: 0;
    background: transparent;
    box-shadow: none;
  }

  .lib-dock-zoom-range::-webkit-slider-thumb {
    width: var(--slider-thumb-width);
    height: var(--slider-thumb-height);
    margin-top: calc((var(--slider-track-size) - var(--slider-thumb-height)) / 2);
    border: 1px solid color-mix(in srgb, var(--text-muted) 72%, transparent);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    box-shadow: inset 0 0 0 1px var(--surface-glint);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }

  .lib-dock-zoom-range:hover::-webkit-slider-thumb,
  .lib-dock-zoom-range:focus-visible::-webkit-slider-thumb {
    border-color: var(--primary);
  }

  .lib-dock-zoom-range:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .lib-dock-export-icon {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .lib-dock-view {
    display: inline-flex;
    align-items: center;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
  }

  .lib-dock-action {
    padding-inline: var(--space-xs);
    color: var(--text);
  }

  .lib-dock-action.danger {
    color: var(--error);
  }

  .lib-dock-more {
    justify-content: center;
    min-width: var(--space-xl);
    min-height: var(--space-xl);
  }

  .lib-dock-more svg {
    fill: currentColor;
  }

  .lib-dock-close {
    justify-content: center;
    min-width: var(--space-lg);
    min-height: var(--space-lg);
    padding: 0;
  }

  .lib-dock-label.is-strong {
    color: var(--text-bright);
  }

  .lib-dock-label {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    white-space: nowrap;
  }

  .lib-dock-picker {
    position: absolute;
    bottom: calc(100% + var(--space-2xs));
    left: 0;
  }

  @media (max-width: 64rem) {
    .lib-dock {
      flex-wrap: wrap;
      justify-content: center;
      border-radius: var(--radius);
    }
  }
</style>
