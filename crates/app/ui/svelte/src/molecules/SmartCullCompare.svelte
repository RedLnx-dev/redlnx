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
  import Spinner from '../atoms/Spinner.svelte';
  import {
    libraryPreviewFull,
    libraryPreviewFullUrl,
    libraryPreviewLarge,
    libraryPreviewLargeUrl,
    t,
  } from '../lib/library-bridge.js';
  import { requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';
  import {
    closeCullCompare,
    dropCullPhoto,
    keepCullPhoto,
    openCullCompare,
  } from '../lib/library/cull-assist.svelte.js';

  let { bursts = [], series = '', focusPath = '', placeholderFor = null } = $props();

  let leftPath = $state('');
  let rightPath = $state('');
  let zoom = $state(1);
  let pan = $state({ x: 0, y: 0 });
  let dragging = null;
  let previewRevision = $state(0);
  let upgrading = $state(false);
  let rootEl = $state(null);
  let stageHeight = $state(0);
  const fullRequested = new Set();

  // Fit the entire burst review bench inside the visible scroll viewport with
  // zero clipping so photos, toggle bars, and burst strip stay on screen.
  $effect(() => {
    const node = rootEl;
    if (!node) return;
    const scroller = node.closest('.lib-grid-scroll');
    const measure = () => {
      const bottom = scroller ? scroller.getBoundingClientRect().bottom : window.innerHeight - 36;
      const top = node.getBoundingClientRect().top;
      const available = Math.floor(bottom - top - 12);
      if (available > 260) stageHeight = available;
    };
    measure();
    const observer = new ResizeObserver(measure);
    if (scroller) observer.observe(scroller);
    window.addEventListener('resize', measure);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', measure);
    };
  });

  const burstIndex = $derived.by(() => {
    const idx = bursts.findIndex((item) => item.series === series);
    return idx >= 0 ? idx : 0;
  });
  const currentBurst = $derived(bursts[burstIndex] || null);
  const members = $derived(currentBurst?.members || []);
  const keptCount = $derived(members.filter((member) => member.bucket === 'keep').length);
  const byPath = $derived(new Map(members.map((member) => [member.asset.path, member])));
  const leftEntry = $derived(byPath.get(leftPath) || members[0] || null);
  const rightEntry = $derived(
    byPath.get(rightPath) ||
      members.find((member) => member.asset.path !== leftEntry?.asset.path) ||
      null,
  );
  const hasPrevBurst = $derived(burstIndex > 0);
  const hasNextBurst = $derived(burstIndex >= 0 && burstIndex < bursts.length - 1);

  // Start every burst anchored on the assistant's current Keep in A, paired
  // against the focused frame (from `vs Keep`) or the next sibling in B.
  $effect(() => {
    void series;
    void focusPath;
    if (!members.length) return;
    const initialLeft =
      members.find((member) => member.bucket === 'keep') || members[0];
    const focus = focusPath && byPath.get(focusPath);
    const initialRight =
      focus && focus.asset.path !== initialLeft.asset.path
        ? focus
        : members.find((member) => member.asset.path !== initialLeft.asset.path) || initialLeft;
    leftPath = initialLeft.asset.path;
    rightPath = initialRight.asset.path;
    zoom = 1;
    pan = { x: 0, y: 0 };
  });

  // Ensure thumbnails exist for every frame of the burst strip.
  $effect(() => {
    if (!members.length) return;
    let active = true;
    const assets = members.map((member) => member.asset);
    void requestAssetThumbnails(assets, { isCurrent: () => active }).then(() => {
      if (active) previewRevision += 1;
    });
    return () => {
      active = false;
    };
  });

  // Load the same two-tier catalog previews used by PhotoViewerModal: large
  // first for immediate display, then full resolution for sharp eye inspection.
  $effect(() => {
    const pair = [leftEntry?.asset, rightEntry?.asset].filter(Boolean);
    if (!pair.length) return;
    let active = true;
    let pendingFull = 0;

    async function loadAsset(asset) {
      const id = String(asset.asset_id);
      if (!libraryPreviewFullUrl(asset.asset_id)) {
        if (!libraryPreviewLargeUrl(asset.asset_id)) {
          await libraryPreviewLarge(asset.asset_id).catch(() => {});
          if (active) previewRevision += 1;
        }
        if (!active || fullRequested.has(id)) return;
        fullRequested.add(id);
        pendingFull += 1;
        upgrading = true;
        try {
          await libraryPreviewFull(asset.asset_id, asset.path);
          if (active) previewRevision += 1;
        } catch {
          fullRequested.delete(id);
        } finally {
          pendingFull = Math.max(0, pendingFull - 1);
          if (active && pendingFull === 0) upgrading = false;
        }
      }
    }

    for (const asset of pair) void loadAsset(asset);
    return () => {
      active = false;
      upgrading = false;
    };
  });

  function previewSrc(asset) {
    void previewRevision;
    if (!asset) return '';
    return (
      libraryPreviewFullUrl(asset.asset_id) ??
      libraryPreviewLargeUrl(asset.asset_id) ??
      placeholderFor?.(asset) ??
      ''
    );
  }

  function thumbSrc(asset) {
    void previewRevision;
    if (!asset) return '';
    return placeholderFor?.(asset) ?? libraryPreviewLargeUrl(asset.asset_id) ?? '';
  }

  function toggleKeep(entry) {
    if (!entry) return;
    if (entry.bucket === 'keep') dropCullPhoto(entry.asset.path);
    else keepCullPhoto(entry.asset.path);
  }

  function selectThumb(path) {
    if (!path || path === leftEntry?.asset.path) return;
    if (path === rightEntry?.asset.path) {
      swapPanes();
      return;
    }
    rightPath = path;
  }

  function swapPanes() {
    if (!leftEntry || !rightEntry) return;
    const a = leftEntry.asset.path;
    const b = rightEntry.asset.path;
    leftPath = b;
    rightPath = a;
  }

  function stepBurst(delta) {
    const target = bursts[burstIndex + delta];
    if (target) openCullCompare(target.series);
  }

  function toggleZoom100() {
    if (zoom > 1.05) {
      zoom = 1;
      pan = { x: 0, y: 0 };
    } else {
      zoom = 2.5;
    }
  }

  function onWheel(event) {
    event.preventDefault();
    zoom = Math.min(8, Math.max(1, zoom * (event.deltaY < 0 ? 1.15 : 0.87)));
    if (zoom === 1) pan = { x: 0, y: 0 };
  }

  function onPointerDown(event) {
    if (zoom <= 1) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    dragging = { id: event.pointerId, x: event.clientX, y: event.clientY, start: { ...pan } };
  }

  function onPointerMove(event) {
    if (!dragging || dragging.id !== event.pointerId || zoom <= 1) return;
    pan = {
      x: dragging.start.x + event.clientX - dragging.x,
      y: dragging.start.y + event.clientY - dragging.y,
    };
  }

  function onPointerUp(event) {
    if (dragging?.id === event.pointerId) dragging = null;
  }

  function onKeyDown(event) {
    const tag = event.target?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || event.target?.isContentEditable) {
      return;
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      closeCullCompare();
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      if (hasPrevBurst) stepBurst(-1);
    } else if (event.key === 'ArrowRight' || event.key === 'Enter') {
      event.preventDefault();
      if (hasNextBurst) stepBurst(1);
    } else if (event.key === '1' || event.key === 'a' || event.key === 'A') {
      event.preventDefault();
      toggleKeep(leftEntry);
    } else if (event.key === '2' || event.key === 'b' || event.key === 'B') {
      event.preventDefault();
      toggleKeep(rightEntry);
    } else if (event.key === 'z' || event.key === 'Z') {
      event.preventDefault();
      toggleZoom100();
    }
  }
</script>

<svelte:window onkeydown={onKeyDown} />

{#if currentBurst && leftEntry && rightEntry}
  <div
    class="cull-compare"
    bind:this={rootEl}
    style:--cmp-h={stageHeight ? `${stageHeight}px` : undefined}
  >
    <header class="compare-head">
      <div class="compare-nav">
        <button type="button" class="cmp-btn" onclick={closeCullCompare}>
          <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M10 3.5L5.5 8l4.5 4.5" />
          </svg>
          {t('catalog.smartCullCompareBack')}
        </button>
        <span class="cmp-sep" aria-hidden="true"></span>
        <button
          type="button"
          class="cmp-btn cmp-icon-btn"
          disabled={!hasPrevBurst}
          aria-label={t('catalog.smartCullComparePrev')}
          title={t('catalog.smartCullComparePrev')}
          onclick={() => stepBurst(-1)}
        >
          <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M10 3.5L5.5 8l4.5 4.5" />
          </svg>
        </button>
        <span class="cmp-counter">
          {t('catalog.smartCullCompareBurst', { index: burstIndex + 1, total: bursts.length })}
        </span>
        <button
          type="button"
          class="cmp-btn cmp-icon-btn"
          disabled={!hasNextBurst}
          aria-label={t('catalog.smartCullCompareNext')}
          title={t('catalog.smartCullCompareNext')}
          onclick={() => stepBurst(1)}
        >
          <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M6 3.5L10.5 8 6 12.5" />
          </svg>
        </button>
        <span class="cmp-kept">
          {t('catalog.smartCullCompareKeptCount', { kept: keptCount, total: members.length })}
        </span>
      </div>

      <div class="compare-tools">
        {#if upgrading}
          <Spinner size="var(--fs-sm)" />
        {/if}
        {#if zoom > 1.05}
          <span class="cmp-zoom">{Math.round(zoom * 100)}%</span>
        {/if}
        <button
          type="button"
          class="cmp-btn"
          class:active={zoom > 1.05}
          onclick={toggleZoom100}
        >
          {zoom > 1.05 ? t('catalog.smartCullCompareFit') : t('catalog.smartCullCompareZoom100')}
        </button>
        <button type="button" class="cmp-btn" onclick={swapPanes}>
          {t('catalog.compareSwap')}
        </button>
        {#if hasNextBurst}
          <button type="button" class="cmp-btn active" onclick={() => stepBurst(1)}>
            {t('catalog.smartCullCompareNextShort')}
            <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M6 3.5L10.5 8 6 12.5" />
            </svg>
          </button>
        {/if}
      </div>
    </header>

    <div class="compare-stage" onwheel={onWheel}>
      {#each [
        { side: 'A', key: '1', entry: leftEntry },
        { side: 'B', key: '2', entry: rightEntry },
      ] as pane (pane.side)}
        {@const kept = pane.entry.bucket === 'keep'}
        <article class="compare-pane" class:is-out={!kept}>
          <div class="pane-head">
            <span class="pane-side">{pane.side}</span>
            <span class="pane-name">{basename(pane.entry.asset.path)}</span>
          </div>
          <div
            class="pane-viewport"
            class:is-zoomed={zoom > 1.05}
            role="application"
            aria-label={basename(pane.entry.asset.path)}
            ondblclick={toggleZoom100}
            onpointerdown={onPointerDown}
            onpointermove={onPointerMove}
            onpointerup={onPointerUp}
            onpointercancel={onPointerUp}
          >
            {#if previewSrc(pane.entry.asset)}
              <img
                src={previewSrc(pane.entry.asset)}
                alt={basename(pane.entry.asset.path)}
                draggable="false"
                style:transform={`translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`}
              />
            {/if}
          </div>
          <button
            type="button"
            class="pane-decision"
            class:is-kept={kept}
            aria-pressed={kept}
            onclick={() => toggleKeep(pane.entry)}
          >
            {#if kept}
              <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M3 8.5l3.2 3.2L13 4.8" />
              </svg>
              <span>{t('catalog.smartCullStatusKeep')}</span>
            {:else}
              <svg class="cmp-arrow" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
              <span>{t('catalog.smartCullStatusOut')}</span>
            {/if}
            <kbd class="decision-kbd">{pane.key}</kbd>
          </button>
        </article>
      {/each}
    </div>

    <div class="compare-strip" role="list">
      {#each members as member (member.asset.variant_id || member.asset.asset_id)}
        {@const isLeft = member.asset.path === leftEntry.asset.path}
        {@const isRight = member.asset.path === rightEntry.asset.path}
        {@const kept = member.bucket === 'keep'}
        <div class="strip-item" class:is-active={isLeft || isRight} class:is-kept={kept}>
          <button
            type="button"
            class="strip-thumb"
            onclick={() => selectThumb(member.asset.path)}
          >
            {#if thumbSrc(member.asset)}
              <img src={thumbSrc(member.asset)} alt={basename(member.asset.path)} />
            {/if}
            {#if isLeft || isRight}
              <span class="strip-slot">{isLeft ? 'A' : 'B'}</span>
            {/if}
          </button>
          <button
            type="button"
            class="strip-toggle"
            class:is-kept={kept}
            aria-pressed={kept}
            onclick={() => toggleKeep(member)}
          >
            {#if kept}
              <svg class="strip-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M3 8.5l3.2 3.2L13 4.8" />
              </svg>
              {t('catalog.smartCullStatusKeep')}
            {:else}
              {t('catalog.smartCullStatusOut')}
            {/if}
          </button>
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .cull-compare {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    height: var(--cmp-h, calc(100vh - 20.5rem));
    min-height: 22rem;
  }

  .compare-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: 0 0 var(--space-2xs);
  }

  .compare-nav,
  .compare-tools {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .cmp-sep {
    width: 1px;
    height: var(--space-sm);
    background: var(--border);
  }

  .cmp-counter,
  .cmp-zoom,
  .cmp-kept {
    font: 700 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    padding: 0 var(--space-2xs);
  }

  .cmp-counter {
    color: var(--text-bright);
  }

  .cmp-kept,
  .cmp-zoom {
    color: var(--text-muted);
  }

  .cmp-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-xs);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .cmp-icon-btn {
    min-width: var(--space-lg);
  }

  .cmp-arrow {
    flex: none;
    width: var(--fs-sm);
    height: var(--fs-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.7;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .cmp-btn:hover:not(:disabled) {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .cmp-btn.active {
    color: var(--text-bright);
    background: var(--bg-elevated);
  }

  .cmp-btn:disabled {
    opacity: 0.3;
    cursor: not-allowed;
  }

  .compare-stage {
    display: grid;
    flex: 1;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-xs);
    min-height: 0;
  }

  .compare-pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--media-bg);
    overflow: hidden;
  }

  .pane-head {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-3xs) var(--space-xs);
    background: var(--bg);
  }

  .pane-side {
    flex: none;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
  }

  .pane-name {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pane-viewport {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--media-bg);
    cursor: zoom-in;
  }

  .pane-viewport.is-zoomed {
    cursor: grab;
  }

  .pane-viewport.is-zoomed:active {
    cursor: grabbing;
  }

  .pane-viewport img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
    user-select: none;
    transform-origin: center center;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }

  /* Show-don't-tell: an Out photo dims gently at fit view so the kept shots
     read immediately; hovering or zooming restores full brightness. */
  .compare-pane.is-out .pane-viewport:not(.is-zoomed) img {
    opacity: 0.52;
  }

  .compare-pane.is-out .pane-viewport:hover img {
    opacity: 1;
  }

  .pane-decision {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    min-height: calc(var(--space-lg) + var(--space-xs));
    padding: var(--space-xs) var(--space-md);
    background: var(--bg-subtle);
    color: var(--text-muted);
    border: 0;
    font: 700 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .pane-decision:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .pane-decision.is-kept {
    color: var(--text-bright);
    background: var(--bg-elevated);
  }

  .decision-kbd {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    opacity: 0.7;
  }

  .compare-strip {
    display: flex;
    align-items: stretch;
    gap: var(--space-xs);
    overflow-x: auto;
    padding: var(--space-xs) 0 0;
    border-top: 1px solid var(--border);
  }

  .strip-item {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-3xs);
    width: calc(var(--space-xl) * 3.1);
    padding: 0 0 var(--space-3xs);
    border-bottom: 2px solid transparent;
    opacity: 0.45;
    transition:
      opacity var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }

  .strip-item.is-kept {
    opacity: 0.9;
  }

  .strip-item:hover,
  .strip-item.is-active {
    opacity: 1;
  }

  .strip-item.is-active {
    border-bottom-color: var(--text-bright);
  }

  .strip-thumb {
    position: relative;
    display: block;
    width: 100%;
    aspect-ratio: 4 / 3;
    padding: 0;
    border: 0;
    overflow: hidden;
    background: var(--media-bg);
    cursor: pointer;
  }

  .strip-thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }

  .strip-slot {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    padding: 0 var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 700 var(--fs-xs) / 1.35 var(--mono);
  }

  .strip-toggle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-2xs);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .strip-toggle:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .strip-toggle.is-kept {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }

  .strip-icon {
    flex: none;
    width: var(--fs-xs);
    height: var(--fs-xs);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.9;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .cmp-btn:focus-visible,
  .pane-decision:focus-visible,
  .strip-thumb:focus-visible,
  .strip-toggle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
