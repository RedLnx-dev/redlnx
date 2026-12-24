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
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import ImportThumbnail from './ImportThumbnail.svelte';
  import LibrarySortSelect from './LibrarySortSelect.svelte';
  import { t } from '../lib/library-bridge.js';
  import { formatBytes } from '../lib/format-bytes.js';
  import { createZoomWheel } from '../lib/grid-zoom.svelte.js';
  import AssetLayout from '../lib/library/AssetLayout.svelte';
  import { appearance } from '../lib/library/library-appearance.svelte.js';
  import { LibraryScrollManager } from '../lib/library/library-scroll-manager.svelte.js';
  import { groupsByDay } from '../lib/library/import-day-groups.js';
  import { IMPORT_SORT_OPTIONS } from '../lib/library/import-sort.js';
  import {
    canImportZoom,
    importGridView,
    importRowHeight,
    importZoomBy,
    setImportSort,
  } from '../lib/library/import-view.svelte.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { selectionRange } from '../lib/tray-range.js';
  import { importCandidateMenu } from '../lib/context-menu-rows.js';
  import { candidateFlag } from '../lib/library/import-preflight.svelte.js';

  let {
    items = [],
    selectedOf,
    rejected = new Set(),
    gradingOf = () => ({}),
    ongrading,
    thumbUrl,
    folder = '',
    totalCount = 0,
    failedCount = 0,
    cloudOnlyCount = 0,
    loading = false,
    selectingDay = false,
    found = 0,
    hasPreflight = false,
    active = true,
    cursor = 0,
    ontoggle,
    onvisible,
    onall,
    onnone,
    onday,
    oncursor,
    onpreview,
    onflag,
    onrange,
    onmore,
    oncancel,
    onbrowse,
    onhelp,
  } = $props();

  const CARD_ASPECT = 4 / 3;
  const PAGE_TRIGGER_PX = 1200;
  const SECTION_BUFFER_PX = 600;

  const managers = new Map();
  let itemsEl = $state(null);
  let scrollEl = $state(null);
  let scrollTop = $state(0);
  let viewportWidth = $state(0);
  let viewportHeight = $state(0);
  let headerHeight = $state(0);
  let collapsed = $state(new Set());
  let anchorPath = '';

  const onZoomWheel = createZoomWheel(importZoomBy);

  function managerFor(key) {
    const known = managers.get(key);
    if (known) return known;
    const manager = new LibraryScrollManager();
    managers.set(key, manager);
    return manager;
  }

  const sections = $derived.by(() => {
    let top = 0;
    return groupsByDay(items, importGridView.sort).map((group) => {
      const manager = managerFor(group.key);
      const head = group.label ? headerHeight : 0;
      const shut = group.label ? collapsed.has(group.key) : false;
      const body = shut ? 0 : manager.bodySectionHeight;
      const bytes = group.items.reduce((sum, item) => sum + (item.bytes || 0), 0);
      const section = { ...group, manager, head, top, body, bytes, collapsed: shut };
      top += head + section.body;
      return section;
    });
  });

  const contentHeight = $derived(
    sections.length ? sections[sections.length - 1].top + sections[sections.length - 1].head + sections[sections.length - 1].body : 0,
  );

  function inView(section) {
    return (
      section.top < scrollTop + viewportHeight + SECTION_BUFFER_PX &&
      section.top + section.head + section.body > scrollTop - SECTION_BUFFER_PX
    );
  }

  function daySelected(section) {
    return section.items.every((item) => selectedOf?.(item));
  }

  function toggleCollapse(key) {
    const next = new Set(collapsed);
    if (!next.delete(key)) next.add(key);
    collapsed = next;
  }

  function toggleDay(section, event) {
    const on = event.currentTarget.checked;
    event.currentTarget.checked = daySelected(section);
    onday?.(section.items[0], on);
  }

  function cellsOf(section) {
    return section.manager.visibleIndices
      .filter((index) => section.items[index] && section.manager.positions[index])
      .map((index) => ({
        id: section.items[index].path,
        asset: section.items[index],
        position: section.manager.positions[index],
      }));
  }

  function measureHeader(node) {
    const observer = new ResizeObserver(([entry]) => {
      const height = entry?.borderBoxSize?.[0]?.blockSize ?? node.offsetHeight;
      if (height) headerHeight = Math.ceil(height);
    });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }

  $effect(() => {
    const rowHeight = importRowHeight();
    const gap = appearance.photoGap;
    const width = viewportWidth;
    const height = viewportHeight;
    const list = sections;
    untrack(() => {
      const live = new Set(list.map((section) => section.key));
      for (const key of [...managers.keys()]) if (!live.has(key)) managers.delete(key);
      for (const section of list) {
        section.manager.setLayoutOptions({ rowHeight, gap });
        section.manager.viewportWidth = width;
        section.manager.viewportHeight = height;
        section.manager.setAssets(section.items.map(() => ({ aspectRatio: CARD_ASPECT })));
      }
    });
  });

  $effect(() => {
    const top = scrollTop;
    const list = sections;
    untrack(() => {
      for (const section of list) {
        if (!inView(section)) continue;
        section.manager.scrollTopValue = top - section.top - section.head;
        section.manager.updateSlidingWindow();
      }
    });
  });

  $effect(() => {
    const el = scrollEl;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const rect = entry?.contentRect;
      if (!rect?.width || !rect?.height) return;
      viewportWidth = Math.floor(rect.width);
      viewportHeight = Math.floor(rect.height);
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  // A page that lands in a collapsed day leaves the height as it was: the
  // count keeps asking until the next day fills the view or the scan ends.
  $effect(() => {
    const filled = contentHeight;
    const viewport = viewportHeight;
    void items.length;
    if (loading || !viewport || !filled || filled > viewport) return;
    untrack(() => onmore?.());
  });

  function onScroll() {
    if (!scrollEl) return;
    scrollTop = scrollEl.scrollTop;
    const remaining = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    if (remaining <= PAGE_TRIGGER_PX) onmore?.();
  }

  function sectionOf(index) {
    return sections.find(
      (section) => index >= section.offset && index < section.offset + section.items.length,
    );
  }

  function cellAt(index) {
    const path = items[index]?.path;
    if (!path || !itemsEl) return null;
    return itemsEl.querySelector(`[data-path="${CSS.escape(path)}"]`);
  }

  function columns() {
    const positions = sections[0]?.manager.positions ?? [];
    if (!positions.length) return 1;
    let count = 0;
    for (const position of positions) {
      if (position.top !== positions[0].top) break;
      count += 1;
    }
    return Math.max(1, count);
  }

  function revealIndex(index) {
    const section = sectionOf(index);
    const position = section?.manager.positions[index - section.offset];
    if (!position || !scrollEl) return;
    const top = section.top + section.head + position.top;
    const bottom = scrollEl.scrollTop + scrollEl.clientHeight;
    if (top < scrollEl.scrollTop) scrollEl.scrollTop = top;
    else if (top + position.height > bottom) {
      scrollEl.scrollTop = top + position.height - scrollEl.clientHeight;
    }
  }

  function focusCursor(index) {
    const next = Math.min(Math.max(index, 0), items.length - 1);
    oncursor?.(next);
    revealIndex(next);
    requestAnimationFrame(() => cellAt(next)?.focus());
  }

  function moveCursor(delta) {
    if (!items.length) return;
    focusCursor(cursor + (itemsEl?.contains(document.activeElement) ? delta : 0));
  }

  function moveCursorByRow(direction) {
    moveCursor(direction * columns());
  }

  function indexOfPath(path) {
    return items.findIndex((item) => item.path === path);
  }

  function toggleAt(path, event) {
    const index = indexOfPath(path);
    if (index >= 0) oncursor?.(index);
    if (event?.shiftKey && anchorPath && anchorPath !== path) {
      const range = selectionRange(
        items.map((item) => item.path),
        anchorPath,
        path,
      );
      if (range.length > 1) {
        onrange?.(range);
        return;
      }
    }
    anchorPath = path;
    ontoggle?.(path);
  }

  function previewAt(path) {
    const index = indexOfPath(path);
    if (index < 0) return;
    oncursor?.(index);
    onpreview?.(index);
  }

  function flagAt(path, flag) {
    const index = indexOfPath(path);
    if (index >= 0) oncursor?.(index);
    onflag?.(path, flag);
  }

  function candidateRows(item) {
    return importCandidateMenu({
      preview: () => previewAt(item.path),
      pick: () => flagAt(item.path, 'pick'),
      reject: () => flagAt(item.path, 'reject'),
      unflag: () => flagAt(item.path, 'none'),
      flag: candidateFlag(item.path),
    });
  }

  $effect(() => {
    const navigable = () => active && items.length > 0;
    const zoomable = () => active;
    const cleanups = [
      registerShortcutHandler('cull.previous', { when: navigable, run: () => moveCursor(-1) }),
      registerShortcutHandler('cull.next', { when: navigable, run: () => moveCursor(1) }),
      registerShortcutHandler('cull.zoomIn', {
        when: zoomable,
        enabled: () => canImportZoom(1),
        run: () => importZoomBy(1),
      }),
      registerShortcutHandler('cull.zoomOut', {
        when: zoomable,
        enabled: () => canImportZoom(-1),
        run: () => importZoomBy(-1),
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });
</script>

<section class="import-grid" inert={selectingDay} aria-busy={selectingDay}>
  <div class="import-grid-scroll" bind:this={scrollEl} onwheel={onZoomWheel} onscroll={onScroll}>
    {#if loading}
      <div class="import-grid-state">
        <Spinner />
        <span>{t('catalog.importPreflight')}</span>
        <span class="import-grid-tally">{t('catalog.importScanFound', { count: found })}</span>
        <Button variant="secondary" size="sm" onclick={oncancel}>
          <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true">
            <rect x="2" y="2" width="8" height="8" rx="1" fill="currentColor" />
          </svg>
          {t('catalog.importScanCancel')}
        </Button>
      </div>
    {:else if items.length}
      <div class="import-grid-items" bind:this={itemsEl}>
        {#each sections as section (section.key)}
          <div class="import-day">
            {#if section.label}
              <h4 class="import-day-head" use:measureHeader>
                <button
                  type="button"
                  class="import-day-toggle"
                  aria-expanded={!section.collapsed}
                  aria-label={section.label}
                  onclick={() => toggleCollapse(section.key)}
                >
                  <svg
                    class="import-day-chevron"
                    class:shut={section.collapsed}
                    viewBox="0 0 16 16"
                    width="11"
                    height="11"
                    aria-hidden="true"
                  >
                    <path d="M4 6l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" />
                  </svg>
                </button>
                <label class="import-day-select">
                  <input
                    type="checkbox"
                    checked={daySelected(section)}
                    indeterminate={!daySelected(section) && section.items.some((item) => selectedOf?.(item))}
                    disabled={selectingDay}
                    onchange={(event) => toggleDay(section, event)}
                  />
                  <MenuIcon name="calendar" size={13} />
                  <span class="import-day-label">{section.label}</span>
                  <span class="import-day-count">{section.items.length}, {formatBytes(section.bytes)}</span>
                </label>
              </h4>
            {/if}
            <div class="import-day-body" style:height={`${section.body}px`}>
              {#if !section.collapsed && inView(section)}
                <AssetLayout
                  viewerAssets={cellsOf(section)}
                  manager={section.manager}
                  width={viewportWidth}
                  height={section.body}
                >
                  {#snippet thumbnail({ asset })}
                    <ImportThumbnail
                      item={asset}
                      selected={selectedOf?.(asset) ?? false}
                      rejected={rejected.has(asset.path)}
                      grading={gradingOf(asset.path)}
                      {ongrading}
                      src={thumbUrl?.(asset.path)}
                      ontoggle={toggleAt}
                      onpreview={previewAt}
                      onrow={moveCursorByRow}
                      contextRows={candidateRows}
                      {onvisible}
                    />
                  {/snippet}
                </AssetLayout>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {:else if hasPreflight}
      <div class="import-grid-state">
        <span>
          {failedCount > 0
            ? t('catalog.importEmptyUnreadable', { count: failedCount })
            : t('catalog.importEmpty')}
        </span>
      </div>
    {:else}
      <div class="import-dropzone-wrap">
        <div class="import-dropzone">
          <svg viewBox="0 0 32 32" width="34" height="34" aria-hidden="true">
            <path
              d="M16 21V6M10.5 11.5L16 6l5.5 5.5"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
            <path
              d="M5 20v4a2 2 0 002 2h18a2 2 0 002-2v-4"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
            />
          </svg>
          <span>{t('catalog.importDropHint')}</span>
          <div class="import-dropzone-actions">
            <Button variant="secondary" size="sm" onclick={() => onbrowse?.(true)}>
              {t('catalog.importBrowseFolder')}
            </Button>
            <Button variant="ghost" size="sm" onclick={() => onbrowse?.(false)}>
              {t('catalog.importBrowseFiles')}
            </Button>
          </div>
        </div>
        <button type="button" class="import-help" onclick={onhelp}>{t('catalog.importHelp')}</button>
      </div>
    {/if}
  </div>
  <header class="import-grid-header">
    <div class="import-grid-title">
      <strong title={folder}>{folder || t('catalog.importNoFolder')}</strong>
      {#if hasPreflight}
        <span>{t('catalog.importFolderCount', { count: totalCount })}</span>
      {/if}
    </div>
    <div class="import-grid-actions">
      {#if failedCount > 0}
        <span class="import-warning">{t('catalog.importUnreadable', { count: failedCount })}</span>
      {/if}
      {#if cloudOnlyCount > 0}
        <span class="import-warning">{t('catalog.importCloudOnly', { count: cloudOnlyCount })}</span>
      {/if}
      {#if hasPreflight}
        <LibrarySortSelect
          options={IMPORT_SORT_OPTIONS}
          value={importGridView.sort}
          onchange={setImportSort}
          drop="up"
        />
        <div class="import-grid-zoom" role="group" aria-label={t('catalog.zoomLabel')}>
          <Button
            variant="ghost"
            size="sm"
            disabled={!canImportZoom(-1)}
            aria-label={t('catalog.zoomOut')}
            onclick={() => importZoomBy(-1)}
          >
            <MenuIcon name="zoom-out" size={14} />
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={!canImportZoom(1)}
            aria-label={t('catalog.zoomIn')}
            onclick={() => importZoomBy(1)}
          >
            <MenuIcon name="zoom-in" size={14} />
          </Button>
        </div>
        <Button variant="ghost" size="sm" onclick={onall}>
          <MenuIcon name="check" size={14} />
          {t('catalog.importSelectAll')}
        </Button>
        <Button variant="ghost" size="sm" onclick={onnone}>
          <MenuIcon name="unflag" size={14} />
          {t('catalog.importClear')}
        </Button>
      {/if}
    </div>
  </header>
</section>

<style>
  .import-grid {
    display: flex;
    min-width: 0;
    min-height: 0;
    flex-direction: column;
  }

  .import-dropzone-wrap {
    display: grid;
    min-height: 100%;
    align-content: center;
    justify-items: center;
    gap: var(--space-sm);
  }

  .import-help {
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    text-decoration: underline;
    text-underline-offset: 0.2em;
    cursor: pointer;
  }

  .import-help:hover,
  .import-help:focus-visible {
    color: var(--text-bright);
    outline: none;
  }

  .import-dropzone {
    display: grid;
    align-content: center;
    justify-items: center;
    gap: var(--space-sm);
    width: 100%;
    max-width: calc(var(--space-xl) * 18);
    margin: 0 auto;
    padding: var(--space-xl);
    color: var(--text-muted);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-lg);
  }

  .import-dropzone svg {
    color: var(--border-light);
  }

  .import-grid-state :global(.kit-btn) {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--error);
    border-color: var(--error-border);
  }

  .import-grid-state :global(.kit-btn:hover) {
    color: var(--text-bright);
    border-color: var(--error);
  }

  .import-dropzone span {
    font-size: var(--fs-sm);
  }

  .import-dropzone-actions {
    display: flex;
    gap: var(--space-2xs);
  }

  .import-grid-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    padding: var(--space-2xs) var(--space-md);
    border-top: 1px solid var(--border);
  }

  .import-grid-title {
    display: flex;
    align-items: baseline;
    min-width: 0;
    gap: var(--space-2xs);
  }

  .import-grid-title strong {
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .import-grid-title span {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .import-grid-actions {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-sm);
    padding-left: var(--space-sm);
  }

  .import-grid-zoom {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .import-warning {
    color: var(--warning);
    font-size: var(--fs-2xs);
  }

  .import-grid-scroll {
    min-height: 0;
    flex: 1;
    overflow-y: auto;
    padding: var(--space-sm);
    background: var(--bg);
  }

  .import-grid-tally {
    color: var(--text-bright);
    font-variant-numeric: tabular-nums;
  }

  .import-day-head {
    position: sticky;
    /* Flush with the scrollport, not under the scroller's padding. */
    top: calc(var(--space-sm) * -1);
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    margin: 0;
    padding: var(--space-lg) var(--space-3xs) var(--space-xs);
    background: var(--bg);
    color: var(--text);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    user-select: none;
  }

  .import-day-toggle {
    display: inline-grid;
    flex: none;
    width: var(--hit-min);
    height: var(--hit-min);
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .import-day-toggle:hover,
  .import-day-toggle:focus-visible {
    background: var(--surface-hover);
    color: var(--text-bright);
    outline: none;
  }

  .import-day-chevron {
    transition: transform var(--dur-press) var(--ease-out);
  }

  .import-day-chevron.shut {
    transform: rotate(-90deg);
  }

  .import-day-select {
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: var(--hit-min);
    align-items: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-2xs);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .import-day-select:hover,
  .import-day-select:has(input:focus-visible) {
    background: var(--surface-hover);
    color: var(--text-bright);
  }

  .import-day-select :global(svg) {
    flex: none;
    color: var(--text-muted);
  }

  .import-day-label {
    flex: 1;
    min-width: 0;
  }

  .import-day-count {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }

  .import-day-body {
    position: relative;
  }

  .import-grid-state {
    display: flex;
    min-height: 100%;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }
</style>
