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
  import { onDestroy, onMount, untrack } from 'svelte';
  import ManualEditMenu from './ManualEditMenu.svelte';
  import EditHistoryControls from './EditHistoryControls.svelte';
  import Button from './atoms/Button.svelte';
  import MenuIcon from './atoms/MenuIcon.svelte';
  import Tooltip from './atoms/Tooltip.svelte';
  import ExportDialog from './molecules/ExportDialog.svelte';
  import PhotoVariantPrompt from './molecules/PhotoVariantPrompt.svelte';
  import SoftProofPanel from './molecules/SoftProofPanel.svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { traySelectionAssets } from './lib/tray-selection.svelte.js';
  import { saveDevelopNow } from '../../features/manual-edit/autosave.js';
  import {
    fitPreviewZoom,
    getPreviewZoomState,
    oneToOnePreviewZoom,
    setPreviewZoom,
    subscribePreviewZoom,
  } from '../../features/manual-edit/preview-zoom.js';
  import { t } from './lib/i18n.js';
  import { showToast } from '../../shared/toast.js';
  import { executeShortcutAction, registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { formatShutter, manualEditPhotoInfo } from './manual-edit-photo-info.js';
  import { developScope, resolveDevelopScope } from './lib/library/develop-scope.svelte.js';
  import { openLibraryCollection, openLibraryFolder } from './lib/library/library-navigate.js';
  import { portal } from './lib/portal.js';
  import { watchFloating } from './lib/floating-layer.js';
  import { reveal } from './lib/motion-transitions.js';
  import { resetPhoto } from './lib/reset-photo.js';
  import { setSoftProof, softProof } from './lib/soft-proof.svelte.js';
  import { ICONS } from '../../icons.js';

  const COMPARE_MODES = [
    { mode: 'side', labelKey: 'manualEdit.chrome.compareSide' },
    { mode: 'side-tb', labelKey: 'manualEdit.chrome.compareSideTb' },
    { mode: 'split', labelKey: 'manualEdit.chrome.compareSplit' },
    { mode: 'split-tb', labelKey: 'manualEdit.chrome.compareSplitTb' },
    { mode: 'reference', labelKey: 'manualEdit.chrome.compareReference' },
  ];
  // A press of the shortcut shorter than this toggles the view; a longer one
  // only peeks at the before while held.
  const PEEK_MS = 250;

  let { customizing = false, hasHidden = false, mood = false, oncustomize } = $props();

  let zoomView = $state(getPreviewZoomState());
  const isFit = $derived(zoomView.zoom <= 1.005);
  const zoomPercent = $derived(Math.round(zoomView.zoom * 100));
  const canUndo = $derived($manualEditStore.undoDepth > 0);
  const canRedo = $derived($manualEditStore.redoDepth > 0);
  const historyCount = $derived(($manualEditStore.historySteps || []).length);

  let historyOpen = $state(false);
  let historyTriggerEl = $state(null);
  let historyPopoverEl = $state(null);

  onMount(() => subscribePreviewZoom((state) => (zoomView = state)));

  $effect(() => {
    if (!historyOpen || !historyTriggerEl || !historyPopoverEl) return;
    return watchFloating(historyTriggerEl, historyPopoverEl, 'top');
  });

  $effect(() => {
    if (!historyOpen) return;
    const onDown = (event) => {
      if (historyTriggerEl?.contains(event.target) || historyPopoverEl?.contains(event.target)) return;
      historyOpen = false;
    };
    const onKey = (event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      historyOpen = false;
      historyTriggerEl?.focus();
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });

  $effect(() => {
    if (!mood || !hasPhoto) historyOpen = false;
  });

  // Shown on pointer movement over the preview, hidden after this idle or
  // when the pointer leaves.
  const ISLAND_IDLE_MS = 1500;
  let islandAwake = $state(false);
  let islandTimer = null;

  function intoPreview(node) {
    const area = document.getElementById('me-svelte-preview-area');
    const placed = portal(node, area ?? document.body);
    if (!area) return placed;
    const doze = () => {
      clearTimeout(islandTimer);
      islandAwake = false;
    };
    const wake = () => {
      islandAwake = true;
      clearTimeout(islandTimer);
      islandTimer = setTimeout(doze, ISLAND_IDLE_MS);
    };
    // Capture phase: preview overlays may stop the move from bubbling up here.
    area.addEventListener('pointermove', wake, { capture: true, passive: true });
    area.addEventListener('pointerleave', doze);
    return {
      destroy() {
        clearTimeout(islandTimer);
        area.removeEventListener('pointermove', wake, { capture: true });
        area.removeEventListener('pointerleave', doze);
        placed.destroy();
      },
    };
  }

  const canPreviewBaseline = $derived(!!$manualEditStore.beforeAdjustments);
  const hasPhoto = $derived(!!$manualEditStore.adjustments);
  const showingBaseline = $derived(!!$manualEditStore.showBaseline);
  const showingBefore = $derived(showingBaseline && $manualEditStore.compareMode === 'full');
  // The compare view on screen, if any: a composed before/after or the
  // reference view.
  const activeView = $derived(
    $manualEditStore.showReference
      ? 'reference'
      : showingBaseline && $manualEditStore.compareMode !== 'full'
        ? $manualEditStore.compareMode
        : null,
  );
  const canReference = $derived(
    !!($manualEditStore.referencePhoto || $manualEditStore.referenceCandidate),
  );
  let exportOpen = $state(false);
  let modesOpen = $state(false);
  let modesTriggerEl = $state(null);
  let modesEl = $state(null);
  let exportPhotos = $state([]);

  $effect(() => {
    void resolveDevelopScope($manualEditStore.photoPath);
  });

  function openScope() {
    if (developScope.kind === 'collection') openLibraryCollection(developScope.key, path);
    else if (developScope.key) openLibraryFolder(developScope.key, path);
  }

  async function copyPath() {
    if (!path) return;
    try {
      await navigator.clipboard.writeText(path);
      showToast(t('catalog.infoPathCopied'), 'success');
    } catch (_) {
      showToast(t('catalog.infoPathCopyFailed'), 'error');
    }
  }

  async function openExport() {
    if (!hasPhoto) return;
    const marked = traySelectionAssets();
    if (marked.some((asset) => asset.path === $manualEditStore.photoPath)) {
      try {
        await saveDevelopNow();
      } catch (error) {
        showToast(String(error), 'error', { persistent: true });
        return;
      }
    }
    exportPhotos = marked;
    exportOpen = true;
  }

  function toggleBaseline() {
    modesOpen = false;
    manualEdit.toggleBaseline();
  }
  // Picking the view on screen again turns it off.
  function chooseMode(mode) {
    modesOpen = false;
    if (mode === activeView) {
      if (mode === 'reference') manualEdit.setShowReference(false);
      else manualEdit.setShowBaseline(false);
      return;
    }
    if (mode === 'reference') manualEdit.toggleReferenceView();
    else manualEdit.setCompareMode(mode);
  }

  $effect(() => {
    if (!modesOpen) return;
    const onDown = (event) => {
      if (modesTriggerEl?.contains(event.target) || modesEl?.contains(event.target)) return;
      modesOpen = false;
    };
    const onKey = (event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      modesOpen = false;
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });

  // The proof runs in the native preview's draw: the compressed route has none,
  // and its button is not shown there.
  const nativePresented = () => document.body.classList.contains('native-preview-presented');
  let native = $state(nativePresented());
  let proofOpen = $state(false);
  let proofEl = $state(null);
  onMount(() => {
    const observer = new MutationObserver(() => (native = nativePresented()));
    observer.observe(document.body, { attributes: true, attributeFilter: ['class'] });
    return () => observer.disconnect();
  });
  const canProof = $derived(native && hasPhoto);
  const proofing = $derived(canProof && softProof.on);
  $effect(() => {
    if (!proofing || $manualEditStore.cropTool) proofOpen = false;
  });

  function toggleProof() {
    setSoftProof(!softProof.on);
    proofOpen = softProof.on;
  }

  // Registering publishes the shortcut registry synchronously; untracked, so a
  // later publish cannot re-run this effect and drop a held or toggled view.
  $effect(() => untrack(() => {
    let pressedAt = 0;
    let previous = null;
    // `\` is the before alone: a tap toggles it, a hold peeks and then gives
    // back whatever view was on.
    const beforeAfter = registerShortcutHandler('develop.beforeAfter', {
      enabled: () => Boolean(manualEdit.getState().beforeAdjustments),
      press: () => {
        pressedAt = performance.now();
        const state = manualEdit.getState();
        previous = {
          before: !!state.showBaseline && state.compareMode === 'full',
          baseline: !!state.showBaseline,
          mode: state.compareMode,
          reference: !!state.showReference,
        };
        if (!previous.before) manualEdit.setCompareMode('full');
      },
      release: () => {
        if (!previous) return;
        const peeked = performance.now() - pressedAt >= PEEK_MS;
        if (!peeked) {
          if (previous.before) manualEdit.setShowBaseline(false);
        } else if (!previous.before) {
          if (previous.reference) manualEdit.setShowReference(true);
          else if (previous.baseline) manualEdit.setCompareMode(previous.mode);
          else manualEdit.setShowBaseline(false);
        }
        previous = null;
      },
    });
    const compareCycle = registerShortcutHandler('develop.compareCycle', {
      enabled: () => Boolean(manualEdit.getState().beforeAdjustments),
      run: () => manualEdit.cycleCompareMode(),
    });
    const referenceView = registerShortcutHandler('develop.referenceView', {
      enabled: () => {
        const state = manualEdit.getState();
        return Boolean(state.adjustments && (state.referencePhoto || state.referenceCandidate));
      },
      run: () => manualEdit.toggleReferenceView(),
    });
    const proof = registerShortcutHandler('develop.softProof', {
      enabled: () => Boolean(manualEdit.getState().adjustments) && nativePresented(),
      run: () => setSoftProof(!softProof.on),
    });
    const exportAction = registerShortcutHandler('develop.export', {
      enabled: () => Boolean(manualEdit.getState().adjustments),
      run: () => void openExport(),
    });
    return () => {
      beforeAfter();
      compareCycle();
      referenceView();
      proof();
      exportAction();
    };
  }));

  onDestroy(() => {
    manualEdit.setShowBaseline(false);
    manualEdit.setShowReference(false);
    setSoftProof(false);
  });

  const path = $derived($manualEditStore.photoPath || '');
  const info = $derived(manualEditPhotoInfo($manualEditStore));
  const filename = $derived(info.filename || t('manualEdit.chrome.noPhoto'));
  const iso = $derived($manualEditStore.adjustments?.iso);
  const aperture = $derived($manualEditStore.adjustments?.aperture);
  const shutter = $derived($manualEditStore.adjustments?.exposure_time);
  // Published by the render that composed the stack, in apply order. The glyph
  // carries the provenance: camera body = the camera-look pack, stacked plates
  // = a table; filled and accented = the photographer's own.
  const colourTables = $derived($manualEditStore.colourTables || []);
  const OWN = ['extractedStyle', 'userPack', 'importedStyle'];
  const lutTitle = (table) =>
    `${t(`manualEdit.chrome.colourTables.${table.origin}`)}, ${table.source}`;
  const exportLabel = $derived(t('post.exportAction'));
  const exportShortcut = 'E';
  const exportRest = $derived.by(() => (
    exportLabel.toLocaleUpperCase().startsWith(exportShortcut)
      ? exportLabel.slice(exportShortcut.length)
      : exportLabel
  ));

  function value(value) {
    return value === null || value === undefined || value === '' ? '—' : value;
  }

</script>

{#snippet proofIcon()}
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <path d="M8 14.2H4.2A1.2 1.2 0 0 1 3 13V3a1.2 1.2 0 0 1 1.2-1.2h5.4L13 5.2v1.4" />
    <path d="M9.6 1.8v3.4H13" />
    <path d="M11.6 8.2c1.5 1.7 2.3 2.8 2.3 3.8a2.3 2.3 0 0 1-4.6 0c0-1 .8-2.1 2.3-3.8Z" />
  </svg>
{/snippet}

<div class="photo-chrome">
  <div class="photo-identity">
    <div class="photo-name-line">
      <!-- On one line the file icon leads the name and carries the scope link
           the folder icon after the name carries on two. -->
      {#if developScope.trail.length}
        <Tooltip
          text={`${developScope.trail.join(' / ')}${developScope.more ? ` +${developScope.more}` : ''}`}
          placement="bottom"
        >
          <button
            type="button"
            class="photo-scope compact-only"
            aria-label={developScope.trail.join(' / ')}
            onclick={openScope}
          >
            <svg class="compact-icon" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M4 1.5h5.5l3 3v10H4z" />
              <path d="M9.5 1.5v3h3" />
            </svg>
          </button>
        </Tooltip>
      {:else}
        <svg class="compact-icon" viewBox="0 0 16 16" aria-hidden="true">
          <path d="M4 1.5h5.5l3 3v10H4z" />
          <path d="M9.5 1.5v3h3" />
        </svg>
      {/if}
      <Tooltip text={path || filename} placement="bottom">
        <button type="button" class="photo-name" disabled={!path} onclick={copyPath}>{filename}</button>
      </Tooltip>
      {#if developScope.trail.length}
        <Tooltip
          text={`${developScope.trail.join(' / ')}${developScope.more ? ` +${developScope.more}` : ''}`}
          placement="bottom"
        >
          <button
            type="button"
            class="photo-scope full-only"
            aria-label={developScope.trail.join(' / ')}
            onclick={openScope}
          >
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
              {#if developScope.kind === 'collection'}
                <path d="M2.5 5.5h11v7h-11zM4 3.5h8M5.5 1.8h5" />
              {:else}
                <path d="M2 4.2a1 1 0 011-1h3l1.4 1.6h5.6a1 1 0 011 1v6.4a1 1 0 01-1 1H3a1 1 0 01-1-1z" />
              {/if}
            </svg>
          </button>
        </Tooltip>
      {/if}
      {#if $manualEditStore.lrSeamV1}
        <span class="lr-seam-mode">
          <i aria-hidden="true"></i>
          {t('manualEdit.lrSeam.activeMode')}
        </span>
      {/if}
    </div>
    <div class="equipment">
      <svg class="compact-icon" viewBox="0 0 16 16" aria-hidden="true">
        <rect x="1.5" y="4.5" width="13" height="9" rx="1.5" />
        <circle cx="8" cy="9" r="2.4" />
        <path d="M5.5 4.5 6.6 2.5h2.8l1.1 2" />
      </svg>
      <Tooltip text={info.camera || t('manualEdit.chrome.camera')} placement="bottom">
        <span class="equipment-value">{value(info.camera)}</span>
      </Tooltip>
      <span class="equipment-divider" aria-hidden="true">,</span>
      <svg class="compact-icon" viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="6.5" />
        <circle cx="8" cy="8" r="3.5" />
        <path d="M8 4.5V1.5M11.5 8h3M8 11.5v3M4.5 8h-3" />
      </svg>
      <Tooltip text={info.lens || t('manualEdit.chrome.lens')} placement="bottom">
        <span class="equipment-value">{value(info.lens)}</span>
      </Tooltip>
      {#if $manualEditStore.xmpLoaded}
        <span class="xmp">XMP</span>
      {/if}
      {#each colourTables as table (`${table.origin}:${table.label}`)}
        <Tooltip text={lutTitle(table)} placement="bottom">
          <span class="lut" class:own={OWN.includes(table.origin)}>
            <svg viewBox="0 0 16 16" aria-hidden="true">
              {#if table.origin === 'cameraLook'}
                <rect x="1.5" y="4.5" width="13" height="9" rx="1.5" />
                <circle cx="8" cy="9" r="2.4" />
                <path d="M5.5 4.5 6.6 2.5h2.8l1.1 2" />
              {:else}
                <path d="M8 1.6 14.4 5 8 8.4 1.6 5Z" />
                <path d="M1.6 8 8 11.4 14.4 8" />
                <path d="M1.6 11 8 14.4 14.4 11" />
              {/if}
            </svg>
            {table.label}{#if table.weight < 0.995}<em>{Math.round(table.weight * 100)}%</em>{/if}
          </span>
        </Tooltip>
      {/each}
    </div>
  </div>

  <dl class="capture-meta" aria-label={t('manualEdit.chrome.exif')}>
    <div>
      <dt>ISO</dt>
      <dd>{value(iso)}</dd>
    </div>
    <div>
      <dt>{t('manualEdit.chrome.aperture')}</dt>
      <dd>{aperture ? `ƒ/${Number(aperture).toFixed(1)}` : '—'}</dd>
    </div>
    <div>
      <dt>{t('manualEdit.chrome.shutter')}</dt>
      <dd>{formatShutter(shutter)}</dd>
    </div>
  </dl>

  <div class="chrome-actions">
    {#if mood}
      <div class="chrome-history" role="group" aria-label={t('manualEdit.sidebar.history')}>
        <button
          type="button"
          class="chrome-icon"
          disabled={!canUndo}
          aria-label={t('manualEdit.history.undo')}
          title={t('manualEdit.history.undo')}
          onclick={() => manualEdit.undo()}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M6 4 2.5 7.5 6 11M3 7.5h6a4 4 0 0 1 4 4" />
          </svg>
        </button>
        <button
          type="button"
          class="chrome-icon"
          disabled={!canRedo}
          aria-label={t('manualEdit.history.redo')}
          title={t('manualEdit.history.redo')}
          onclick={() => manualEdit.redo()}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="m10 4 3.5 3.5L10 11m3-3.5H7a4 4 0 0 0-4 4" />
          </svg>
        </button>
        <button
          bind:this={historyTriggerEl}
          type="button"
          class="chrome-icon"
          class:active={historyOpen}
          disabled={!hasPhoto}
          aria-haspopup="dialog"
          aria-expanded={historyOpen}
          aria-label={t('manualEdit.sidebar.history')}
          title={t('manualEdit.sidebar.history')}
          onclick={() => (historyOpen = !historyOpen)}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M3 8a5 5 0 1 0 1.6-3.7" />
            <path d="M2.5 2.5v2.8h2.8M8 5.5V8l2 1.2" />
          </svg>
          {#if historyCount > 0}
            <span class="chrome-history-count" aria-hidden="true">{historyCount}</span>
          {/if}
        </button>
      </div>
    {/if}
    <PhotoVariantPrompt />
    <div class="export-group">
      <!-- The island over the photo fades: what is on it is told here. -->
      {#if proofing}
        <button
          class="chrome-icon active"
          type="button"
          aria-pressed="true"
          aria-label={`${t('softProof.title')}: ${softProof.options.name}`}
          title={`${t('softProof.title')}: ${softProof.options.name}`}
          onclick={() => setSoftProof(false)}
        >
          {@render proofIcon()}
        </button>
      {/if}
      <Button
        variant="ghost"
        size="lg"
        disabled={!hasPhoto}
        aria-label={t('print.open')}
        title={t('print.open')}
        onclick={() => executeShortcutAction('global.print')}
      >
        <MenuIcon name="print" size={18} />
      </Button>
      <Button
        variant="primary"
        size="lg"
        disabled={!hasPhoto}
        aria-keyshortcuts={exportShortcut}
        aria-label={`${exportLabel} (${exportShortcut})`}
        onclick={openExport}
      >
        <span aria-hidden="true">[{exportShortcut}]{exportRest}</span>
      </Button>
      <!-- Pointed at, it opens over Export and names itself. -->
      <button
        type="button"
        class="reset-photo"
        disabled={!hasPhoto}
        aria-label={t('manualEdit.toolbar.resetPhoto')}
        onclick={resetPhoto}
      >
        <span class="reset-cover">
          <span class="reset-label">{t('manualEdit.toolbar.resetPhoto')}</span>
          <span class="reset-icon" aria-hidden="true">{@html ICONS.refresh(18)}</span>
        </span>
      </button>
    </div>
  </div>
</div>

<!-- Floats over the preview's top-right corner (moved into the preview area so
     a side-docked tray never sits under it); only its buttons take pointer
     events, and it steps aside while the crop tool owns the corners. -->
<div
  class="preview-island"
  class:is-away={$manualEditStore.cropTool}
  class:is-asleep={!islandAwake && !modesOpen && !proofOpen && isFit}
  use:intoPreview
>
  {#if hasPhoto}
    <div class="island-zoom-group" role="group" aria-label={t('manualEdit.zoom.navigator')}>
      <button
        type="button"
        class="island-zoom"
        class:is-active={isFit}
        disabled={!zoomView.ready}
        onclick={fitPreviewZoom}
      >
        {t('manualEdit.zoom.fit')}
      </button>
      <button
        type="button"
        class="island-zoom"
        class:is-active={!isFit}
        disabled={!zoomView.ready}
        onclick={() => oneToOnePreviewZoom()}
      >
        {t('manualEdit.zoom.oneToOne')}
      </button>
      <button
        type="button"
        class="island-zoom-step"
        disabled={!zoomView.ready || isFit}
        aria-label={t('manualEdit.zoom.out')}
        onclick={() => setPreviewZoom({ step: -1 })}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9" /></svg>
      </button>
      <output class="island-zoom-readout" class:is-zoomed={!isFit} aria-live="polite">{zoomPercent}%</output>
      <button
        type="button"
        class="island-zoom-step"
        disabled={!zoomView.ready}
        aria-label={t('manualEdit.zoom.in')}
        onclick={() => setPreviewZoom({ step: 1 })}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 3.5v9M3.5 8h9" /></svg>
      </button>
    </div>
  {/if}
  <button
    class="chrome-icon"
    class:active={showingBefore}
    type="button"
    disabled={!canPreviewBaseline}
    aria-pressed={showingBefore}
    aria-keyshortcuts={'\\'}
    aria-label={t('manualEdit.chrome.beforeAfter')}
    title={t('manualEdit.chrome.beforeAfter')}
    onclick={toggleBaseline}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M1.8 8s2.3-3.8 6.2-3.8S14.2 8 14.2 8 11.9 11.8 8 11.8 1.8 8 1.8 8Z" />
      <circle cx="8" cy="8" r="1.9" />
    </svg>
  </button>
  <button
    bind:this={modesTriggerEl}
    class="chrome-icon"
    class:active={!!activeView}
    type="button"
    disabled={!canPreviewBaseline && !canReference}
    aria-haspopup="menu"
    aria-expanded={modesOpen}
    aria-keyshortcuts="Y"
    aria-label={t('manualEdit.chrome.compareModes')}
    title={t('manualEdit.chrome.compareModes')}
    onclick={() => (modesOpen = !modesOpen)}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="1.2" y="2.6" width="13.6" height="10.8" rx="1.6" />
      <path d="M8 2.6v10.8" />
      <path d="M2.9 11 4.6 5l1.7 6M3.5 9h2.2" />
      <path d="M9.9 5v6h1.7a1.5 1.5 0 000-3H9.9M9.9 8h1.4a1.5 1.5 0 000-3H9.9" />
    </svg>
  </button>
  {#if modesOpen}
    <!-- The island grows to hold the views: picked in place, no floating menu. -->
    <div
      class="compare-modes"
      bind:this={modesEl}
      role="group"
      aria-label={t('manualEdit.chrome.compareModes')}
      transition:reveal={{ axis: 'x' }}
    >
      {#each COMPARE_MODES as option (option.mode)}
        <button
          type="button"
          class="chrome-icon compare-mode"
          class:active={activeView === option.mode}
          aria-pressed={activeView === option.mode}
          aria-label={t(option.labelKey)}
          title={t(option.labelKey)}
          disabled={option.mode === 'reference' ? !canReference : !canPreviewBaseline}
          onclick={() => chooseMode(option.mode)}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            {#if option.mode === 'split'}
              <rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.2" />
              <path d="M8 1.6v12.8" />
            {:else if option.mode === 'split-tb'}
              <rect x="1.8" y="3.2" width="12.4" height="9.6" rx="1.2" />
              <path d="M0.4 8h15.2" />
            {:else if option.mode === 'side-tb'}
              <rect x="3.2" y="1.4" width="9.6" height="5.8" rx="1" />
              <rect x="3.2" y="8.8" width="9.6" height="5.8" rx="1" />
            {:else if option.mode === 'reference'}
              <rect x="1.4" y="3.2" width="5.8" height="9.6" rx="1" />
              <rect x="8.8" y="3.2" width="5.8" height="9.6" rx="1" />
              <path d="M2.9 10.6 4.3 8.4l1 1.3 1-1.6" />
            {:else}
              <rect x="1.4" y="3.2" width="5.8" height="9.6" rx="1" />
              <rect x="8.8" y="3.2" width="5.8" height="9.6" rx="1" />
            {/if}
          </svg>
        </button>
      {/each}
    </div>
  {/if}
  {#if oncustomize}
    <button
      class="chrome-icon customize"
      class:active={customizing}
      class:has-hidden={hasHidden && !customizing}
      type="button"
      aria-pressed={customizing}
      aria-label={t(customizing ? 'manualEdit.sidebar.customizeDone' : 'manualEdit.sidebar.customize')}
      title={t(customizing ? 'manualEdit.sidebar.customizeDone' : 'manualEdit.sidebar.customize')}
      onclick={oncustomize}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M10.5 2.5 13.5 5.5 5.5 13.5H2.5V10.5z" />
        <path d="M9 4 12 7" />
      </svg>
    </button>
  {/if}
  <ManualEditMenu onexport={openExport} />
  {#if canProof}
    <div class="proof" class:on={proofing} bind:this={proofEl}>
      <button
        class="chrome-icon"
        type="button"
        aria-pressed={proofing}
        aria-label={t('softProof.title')}
        title={t('softProof.title')}
        onclick={toggleProof}
      >
        {@render proofIcon()}
      </button>
      {#if proofing}
        <button
          type="button"
          class="proof-name"
          dir="auto"
          title={`${t('softProof.title')}: ${softProof.options.name}`}
          aria-haspopup="dialog"
          aria-expanded={proofOpen}
          onclick={() => (proofOpen = !proofOpen)}
        >
          {softProof.options.name}
        </button>
      {/if}
    </div>
  {/if}
</div>


{#if historyOpen}
  <div
    class="chrome-history-popover"
    bind:this={historyPopoverEl}
    use:portal
    role="dialog"
    aria-label={t('manualEdit.sidebar.history')}
  >
    <div class="chrome-history-head">{t('manualEdit.sidebar.history')}</div>
    <EditHistoryControls registerShortcuts={false} showActions={false} />
  </div>
{/if}

{#if proofOpen}
  <SoftProofPanel anchor={proofEl} onclose={() => (proofOpen = false)} />
{/if}

<ExportDialog
  open={exportOpen}
  source="manual"
  photos={exportPhotos}
  onclose={() => (exportOpen = false)}
/>

<style>
  .photo-chrome {
    display: grid;
    flex: 0 0 auto;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
    min-height: calc(var(--space-xl) * 1.65);
    padding: var(--space-xs) var(--space-sm);
    /* Opaque: with the native preview presented the section is transparent, and
       the strip would show the native surface's black under theme text. */
    background: var(--bg);
    color: var(--text);
  }
  .photo-identity {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .photo-name {
    display: block;
    max-width: 100%;
    padding: 0;
    border: 0;
    overflow: hidden;
    background: transparent;
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.15 var(--sans);
    letter-spacing: normal;
    text-align: left;
    text-transform: none;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }
  .photo-name:disabled {
    cursor: default;
  }
  .photo-name:not(:disabled):hover,
  .photo-name:focus-visible {
    color: var(--primary);
    outline: none;
  }
  .photo-name-line {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
  }
  .photo-name-line :global(.kit-tooltip) {
    overflow: hidden;
  }
  .lr-seam-mode {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-sm);
    color: var(--primary);
    background: var(--primary-bg);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .lr-seam-mode i {
    width: var(--space-3xs);
    height: var(--space-3xs);
    background: currentColor;
  }
  .photo-scope {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .photo-scope:hover,
  .photo-scope:focus-visible {
    color: var(--primary);
    outline: none;
  }

  /* 24 px to press (WCAG 2.5.8) around the 16 px mark, inside the gaps beside it. */
  .photo-scope::before {
    content: "";
    position: absolute;
    inset: calc((var(--space-md) - 24px) / 2);
  }
  .photo-scope svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .equipment {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.2 var(--mono);
  }
  .equipment :global(.kit-tooltip) {
    overflow: hidden;
  }
  .equipment-value {
    display: block;
    max-width: calc(var(--space-xl) * 7);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .equipment-divider {
    color: var(--border-light);
  }
  .xmp {
    flex: none;
    margin-left: var(--space-3xs);
    color: var(--primary);
    font-weight: 700;
  }
  .lut {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    max-width: calc(var(--space-xl) * 4);
    margin-left: var(--space-3xs);
    overflow: hidden;
    color: var(--text);
    font-weight: 700;
    letter-spacing: var(--track-snug);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .lut.own {
    color: var(--primary);
  }
  .lut svg {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.2;
    stroke-linejoin: round;
  }
  .lut.own svg {
    fill: currentColor;
    fill-opacity: 0.25;
  }
  .lut em {
    font-style: normal;
    font-weight: 400;
    opacity: 0.7;
  }
  .capture-meta {
    display: grid;
    grid-template-columns: repeat(3, auto);
    gap: var(--space-md);
    margin: 0;
    padding: 0 var(--space-sm);
    border-left: 1px solid var(--border);
  }
  .capture-meta div {
    display: grid;
    gap: var(--space-3xs);
  }
  .capture-meta dt {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .capture-meta dd {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1 var(--mono);
  }
  .chrome-actions {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
  }
  .chrome-history {
    display: flex;
    align-items: center;
    gap: 0;
    margin-right: var(--space-3xs);
    padding-right: var(--space-2xs);
    border-right: 1px solid var(--border);
  }
  .chrome-history-count {
    margin-left: var(--space-3xs);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }
  .chrome-history-popover {
    position: fixed;
    z-index: var(--z-float);
    width: min(21rem, calc(100vw - var(--space-lg)));
    padding: var(--space-xs) var(--space-xs) 0;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }
  .chrome-history-head {
    padding: 0 var(--space-2xs) var(--space-2xs);
    margin-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .island-zoom-group {
    display: inline-flex;
    align-items: center;
    gap: 0;
    margin-right: var(--space-3xs);
    padding-right: var(--space-2xs);
    border-right: 1px solid var(--border-light);
  }
  .island-zoom {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: var(--space-lg);
    padding: 0 var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
  }
  .island-zoom.is-active {
    color: var(--text-bright);
  }
  .island-zoom:hover:enabled,
  .island-zoom:focus-visible,
  .island-zoom-step:hover:enabled,
  .island-zoom-step:focus-visible {
    color: var(--primary);
    background: var(--bg-subtle);
    outline: none;
  }
  .island-zoom-step {
    display: inline-grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-lg);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-bright);
    cursor: pointer;
  }
  .island-zoom-step svg {
    width: var(--space-xs);
    height: var(--space-xs);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
  }
  .island-zoom-readout {
    min-width: 4ch;
    padding: 0 var(--space-3xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  .island-zoom-readout.is-zoomed {
    color: var(--primary);
  }
  .island-zoom:disabled,
  .island-zoom-step:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .export-group {
    position: relative;
    display: flex;
    align-items: stretch;
    gap: var(--space-3xs);
  }
  .export-group .chrome-icon svg {
    width: var(--space-md);
    height: var(--space-md);
  }
  .reset-photo {
    width: var(--space-xl);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    cursor: pointer;
  }
  .reset-photo:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .reset-photo:focus-visible {
    outline: none;
  }
  .reset-cover {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    width: max-content;
    min-width: 100%;
    overflow: hidden;
    border: 1px solid transparent;
    clip-path: inset(0 0 0 calc(100% - var(--space-xl)));
    pointer-events: none;
    transition:
      clip-path var(--dur-base) var(--ease-out),
      background-color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .reset-label {
    padding-left: var(--space-md);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .reset-icon {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-xl);
    transition: transform var(--dur-base) var(--ease-out);
  }
  .reset-photo:not(:disabled):is(:hover, :focus-visible) .reset-cover {
    clip-path: inset(0 0 0 0%);
    pointer-events: auto;
    color: var(--text-bright);
    background: var(--bg-elevated);
    border-color: var(--border-light);
  }
  .reset-photo:not(:disabled):is(:hover, :focus-visible) .reset-label {
    opacity: 1;
  }
  .reset-photo:not(:disabled):is(:hover, :focus-visible) .reset-icon {
    transform: rotate(-180deg);
  }
  .chrome-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: var(--space-lg);
    min-height: var(--space-lg);
    padding: var(--space-3xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .chrome-icon:hover,
  .chrome-icon:focus-visible {
    color: var(--primary);
    background: var(--bg-subtle);
  }
  .chrome-icon.active {
    color: var(--primary);
    background: var(--bg-subtle);
  }
  .chrome-icon:disabled {
    color: var(--text-muted);
    cursor: not-allowed;
    opacity: 0.55;
  }
  .preview-island {
    position: absolute;
    inset-block-start: var(--space-sm);
    inset-inline-end: var(--space-sm);
    max-inline-size: calc(100% - 2 * var(--space-sm));
    z-index: 4;
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--bg-elevated) 88%, transparent);
    backdrop-filter: blur(8px);
    box-shadow: 0 var(--space-3xs) var(--space-sm) color-mix(in srgb, var(--bg-input) 60%, transparent);
    opacity: 0.94;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  /* Over a photo the icons need full contrast, not the strip's muted grey. */
  .preview-island .chrome-icon,
  .preview-island :global(.me-menu-trigger) {
    color: var(--text-bright);
  }
  .preview-island .chrome-icon:hover,
  .preview-island .chrome-icon:focus-visible,
  .preview-island .chrome-icon.active {
    color: var(--primary);
  }
  .preview-island .chrome-icon svg {
    width: var(--space-md);
    height: var(--space-md);
  }
  .preview-island.is-asleep {
    opacity: 0;
    transition-duration: var(--dur-base);
  }
  /* Keyboard focus keeps it awake; the focus a click leaves behind does not. */
  .preview-island:hover,
  .preview-island:has(:focus-visible) {
    opacity: 1;
  }
  .preview-island.is-away {
    opacity: 0;
    pointer-events: none;
  }
  /* The menu keeps its own trigger elsewhere; in the island it matches the icons. */
  .preview-island :global(.me-menu-trigger) {
    min-width: var(--space-lg);
    min-height: var(--space-lg);
    padding: var(--space-3xs);
    color: var(--text-bright);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
  }
  .preview-island :global(.me-menu-trigger:hover),
  .preview-island :global(.me-menu-trigger:focus-visible) {
    color: var(--primary);
    background: var(--bg-subtle);
  }
  .customize {
    position: relative;
  }
  /* The dot keeps hidden panels discoverable once customizing ends. */
  .customize.has-hidden::after {
    content: '';
    position: absolute;
    top: var(--space-3xs);
    right: var(--space-3xs);
    width: var(--space-3xs);
    height: var(--space-3xs);
    border-radius: 50%;
    background: var(--primary);
  }
  .proof {
    display: flex;
    min-width: 0;
    align-items: center;
    border-radius: var(--radius-sm);
  }
  /* The proof stands out of the island as nothing else in it does. */
  .proof.on {
    background: var(--text-bright);
  }
  .preview-island .proof.on .chrome-icon,
  .proof-name {
    color: var(--bg);
    background: transparent;
  }
  .proof-name {
    max-width: 24ch;
    text-transform: none;
    height: var(--space-lg);
    padding: 0;
    padding-inline-end: var(--space-xs);
    border: 0;
    overflow: hidden;
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }
  .proof.on button:hover,
  .proof.on button:focus-visible {
    background: color-mix(in srgb, var(--bg) 14%, transparent);
    outline: none;
  }
  /* The views open inside the island, after the button that opened them. */
  .compare-modes {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: 0 var(--space-3xs);
    border-right: 1px solid var(--border-light);
    border-left: 1px solid var(--border-light);
    overflow: hidden;
    white-space: nowrap;
  }
  .chrome-icon svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  @media (max-width: 1200px) {
    .photo-chrome {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .capture-meta {
      grid-row: 2;
      grid-column: 1 / -1;
      justify-content: start;
      width: 100%;
      padding: var(--space-xs) 0 0;
      border-top: 1px solid var(--border);
      border-left: 0;
    }
    .equipment-value {
      max-width: calc(var(--space-xl) * 5);
    }
  }
  .compact-icon,
  .compact-only,
  .photo-name-line :global(.kit-tooltip:has(> .compact-only)) {
    display: none;
  }
  /* Short windows: one line of about 36 px. The labels go and small icons say
     which value is which; every text is capped so the line never wraps. */
  @media (max-height: 960px) {
    .photo-chrome {
      grid-template-columns: minmax(0, 1fr) auto auto;
      min-height: 0;
      padding-block: var(--space-xs);
    }
    .photo-identity {
      display: flex;
      align-items: center;
      gap: var(--space-sm);
    }
    .photo-name-line {
      flex: 0 1 auto;
      gap: var(--space-2xs);
    }
    .photo-name {
      max-width: 22ch;
    }
    .photo-name-line :global(.kit-tooltip:has(> .compact-only)) {
      display: inline-flex;
    }
    .compact-only {
      display: grid;
    }
    .full-only,
    .photo-name-line :global(.kit-tooltip:has(> .full-only)) {
      display: none;
    }
    .equipment {
      flex: 0 1 auto;
      flex-wrap: nowrap;
      min-width: 0;
      overflow: hidden;
    }
    .equipment-value {
      max-width: 16ch;
    }
    .compact-icon {
      display: block;
      flex: none;
      width: var(--space-sm);
      height: var(--space-sm);
      color: var(--text-muted);
      fill: none;
      stroke: currentColor;
      stroke-width: 1.3;
      stroke-linecap: round;
      stroke-linejoin: round;
    }
    .capture-meta {
      display: flex;
      grid-row: auto;
      grid-column: auto;
      align-items: baseline;
      gap: var(--space-2xs);
      width: auto;
      padding: 0 var(--space-sm);
      border-top: 0;
      border-left: 1px solid var(--border);
    }
    .capture-meta div {
      display: flex;
      align-items: baseline;
      gap: var(--space-3xs);
    }
    .capture-meta div + div::before {
      content: ",";
      color: var(--border-light);
    }
    .capture-meta div + div dt {
      display: none;
    }
    .chrome-actions :global(.kit-btn.lg) {
      min-height: 24px;
      padding: var(--space-2xs) var(--space-sm);
      font-size: var(--fs-xs);
    }
    .reset-label {
      padding-left: var(--space-sm);
      font-size: var(--fs-xs);
    }
  }
</style>
