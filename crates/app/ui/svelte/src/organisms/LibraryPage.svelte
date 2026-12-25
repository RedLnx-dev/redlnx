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
  import { onMount } from 'svelte';
  import LibrarySidebar from './LibrarySidebar.svelte';
  import {
    appearance,
    setSidebarBounds,
    setSidebarWidth,
  } from '../lib/library/library-appearance.svelte.js';
  import LibraryGrid from './LibraryGrid.svelte';
  import GpxGeotagModal from './GpxGeotagModal.svelte';
  import LibraryMap from './LibraryMap.svelte';
  import { coreStore } from '../lib/store-bridge.js';
  import { gpxGeotag } from '../lib/library/gpx-geotag.svelte.js';
  import TimelineScrubber from '../lib/library/TimelineScrubber.svelte';
  import LibraryDock from '../molecules/LibraryDock.svelte';
  import LibraryFilterDrawer from '../molecules/LibraryFilterDrawer.svelte';
  import LibraryHeader from '../molecules/LibraryHeader.svelte';
  import LibraryWorkspaceDropzone from '../molecules/LibraryWorkspaceDropzone.svelte';
  import { activeWorkspace, isEmptyWorkspace } from '../lib/library/library-workspace.svelte.js';
  import { filterDrawer } from '../lib/library/filter-drawer.svelte.js';
  import LibraryFolderBrowser from '../molecules/LibraryFolderBrowser.svelte';
  import LibraryCollectionBrowser from '../molecules/LibraryCollectionBrowser.svelte';
  import LrcatImportSetupDialog from '../molecules/LrcatImportSetupDialog.svelte';
  import { catalogFolder } from '../lib/catalog-folder.svelte.js';
  import LrcatSyncDialog from '../molecules/LrcatSyncDialog.svelte';
  import LibraryMoveFolderModal from '../molecules/LibraryMoveFolderModal.svelte';
  import LibraryMissingPanel from '../molecules/LibraryMissingPanel.svelte';
  import ResizablePane from '../molecules/ResizablePane.svelte';
  import { libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import { libraryTimeline } from '../lib/library/library-timeline.svelte.js';
  import { libraryView } from '../lib/library/library-view.svelte.js';
  import { importIngress, openImport } from '../lib/library/library-ingress.svelte.js';
  import { t, listen, showToast } from '../lib/library-bridge.js';
  import { requestOpenSmartCull } from '../lib/library/cull-assist.svelte.js';
  import { applyFacetFilter, bumpLibraryData, clearLibraryFilter } from '../lib/library/library-filter.svelte.js';
  import LibraryPeopleBrowser from '../molecules/LibraryPeopleBrowser.svelte';
  import { libraryBrowser, requestLibraryReveal, setBrowserLocation } from '../lib/library/library-browser.svelte.js';
  import { people } from '../lib/library/people.svelte.js';
  import {
    catalogImport,
    closeCatalogSetup,
    closeCatalogSync,
    runScopedCatalogImport,
  } from '../lib/library/catalog-import.svelte.js';

  const SIDEBAR_MAX_VIEWPORT_RATIO = 0.35;

  // The count string without its number, which is set apart above it.
  const totalLabel = $derived(
    t('catalog.photoCount', { count: libraryTimeline.total }).replace(String(libraryTimeline.total), '').trim(),
  );

  let layoutRowEl = $state(null);
  let sidebarEl = $state(null);
  let sidebarDefaultWidth = 0;

  function runScopeCull(kind, key) {
    if (!key) return;
    requestOpenSmartCull(String(key));
    setBrowserLocation(kind, key);
  }

  const sidebarWidth = $derived(appearance.sidebarWidth);
  const sidebarMinWidth = $derived(appearance.sidebarMin);
  const sidebarMaxWidth = $derived(appearance.sidebarMax);

  function updateSidebarBounds() {
    if (!layoutRowEl?.clientWidth || !sidebarEl) return;
    if (!sidebarDefaultWidth) {
      // The design width, not the saved one: the pane's basis follows the saved
      // width, and a minimum read from it would never let the sidebar shrink
      // back once it had been widened.
      const saved = sidebarEl.style.getPropertyValue('--resizable-pane-width');
      sidebarEl.style.removeProperty('--resizable-pane-width');
      const basis = Number.parseFloat(getComputedStyle(sidebarEl).flexBasis);
      if (saved) sidebarEl.style.setProperty('--resizable-pane-width', saved);
      sidebarDefaultWidth = Math.round(basis || sidebarEl.getBoundingClientRect().width);
    }
    if (!sidebarDefaultWidth) return;
    const availableViewport = Math.min(window.innerWidth, layoutRowEl.clientWidth);
    setSidebarBounds(
      sidebarDefaultWidth,
      Math.max(
        sidebarDefaultWidth,
        Math.floor(availableViewport * SIDEBAR_MAX_VIEWPORT_RATIO),
      ),
    );
    setSidebarWidth(appearance.sidebarWidth ?? sidebarDefaultWidth, { persist: false });
  }

  onMount(() => {
    updateSidebarBounds();
    const resizeObserver = new ResizeObserver(updateSidebarBounds);
    resizeObserver.observe(layoutRowEl);
    return () => resizeObserver.disconnect();
  });

  $effect(() => {
    const handler = (event) => {
      const { path, collectionId, revealPath, facets, label } = event?.detail || {};
      if (facets) {
        clearLibraryFilter();
        applyFacetFilter(facets, label);
        return;
      }
      const [kind, key] = path ? ['folder', path] : ['collection', collectionId];
      if (!key) return;
      setBrowserLocation(kind, key);
      if (revealPath) requestLibraryReveal(kind, key, revealPath);
    };
    window.addEventListener('redlnx:library-open-folder', handler);
    return () => window.removeEventListener('redlnx:library-open-folder', handler);
  });

  $effect(() => {
    let unlisten;
    listen('tauri://drag-drop', (event) => {
      const root = document.getElementById('library-grid-svelte-root');
      if (catalogFolder.onboarding || importIngress.open || !root || root.offsetParent === null) return;
      openImport(event?.payload?.paths || []);
    }).then((fn) => (unlisten = fn));
    return () => unlisten?.();
  });


</script>

<div class="lib-page">
  <LibraryHeader />
  <div class="lib-page-row" bind:this={layoutRowEl}>
    <ResizablePane
      bind:element={sidebarEl}
      width={sidebarWidth}
      min={sidebarMinWidth}
      max={sidebarMaxWidth}
      defaultValue={sidebarMinWidth}
      label={t('manualEdit.sidebar.resizeLeft')}
      oninput={(width) => setSidebarWidth(width, { persist: false })}
      oncommit={(width) => setSidebarWidth(width)}
    >
      <LibrarySidebar onautoCull={runScopeCull} />
    </ResizablePane>
    <div
      class="lib-page-main"
      class:filters-pushed={filterDrawer.open && filterDrawer.push && filterDrawer.mode !== 'catalog'}
      class:catalog-drawer={filterDrawer.mode === 'catalog'}
    >
      <div class="lib-page-view" style:display={libraryView.mode === 'grid' ? '' : 'none'}>
        <LibraryGrid />
      </div>
      <div class="lib-page-view" style:display={libraryView.mode === 'folders' ? '' : 'none'}>
        <LibraryFolderBrowser onautoCull={runScopeCull} />
      </div>
      <div class="lib-page-view" style:display={libraryView.mode === 'collections' ? '' : 'none'}>
        <LibraryCollectionBrowser onautoCull={runScopeCull} />
      </div>
      <div class="lib-page-view" style:display={libraryView.mode === 'people' ? '' : 'none'}>
        <LibraryPeopleBrowser />
      </div>
      {#if libraryView.mode === 'map' && $coreStore.currentSection === 'catalog' && !gpxGeotag.open}
        <div class="lib-page-view"><LibraryMap /></div>
      {/if}
      {#if isEmptyWorkspace(activeWorkspace())}
        <LibraryWorkspaceDropzone workspace={activeWorkspace()} />
      {/if}
      <!-- A person's faces and an empty workspace hold no photos for the dock. -->
      {#if !isEmptyWorkspace(activeWorkspace()) && libraryView.mode !== 'map' && !(libraryView.mode === 'people' && libraryBrowser.personId && people.faces)}<LibraryDock />{/if}
      <LibraryFilterDrawer />
    </div>
    {#if !isEmptyWorkspace(activeWorkspace()) && libraryTimeline.visible && libraryView.mode !== 'map'}
      <div class="lib-page-scrub">
        <!-- Folders and collections show their count beside their actions; the
             timeline names it only for the whole library, which has no header.
             The line stays so the track does not move between views. -->
        <p class="lib-page-total" class:is-hidden={libraryView.mode !== 'grid'}>
          <strong>{libraryTimeline.total}{libraryTimeline.open ? '+' : ''}</strong>
          <span>{totalLabel}</span>
        </p>
        <div class="lib-page-scrub-track">
          <TimelineScrubber />
        </div>
      </div>
    {/if}
  </div>
</div>

<LrcatImportSetupDialog
  open={Boolean(catalogImport.manifest || catalogImport.readingLabel) && !catalogFolder.onboarding}
  manifest={catalogImport.manifest}
  readingLabel={catalogImport.readingLabel}
  busy={Boolean(catalogImport.progress) && !catalogImport.progress?.error}
  stage={catalogImport.progress?.stage ?? null}
  error={catalogImport.progress?.error ?? ''}
  onclose={closeCatalogSetup}
  onimport={runScopedCatalogImport}
/>

<LrcatSyncDialog
  open={Boolean(catalogImport.syncSource)}
  source={catalogImport.syncSource}
  onclose={closeCatalogSync}
  onapplied={() => {
    bumpLibraryData();
    showToast(t('catalog.lrSyncDone'), 'success');
  }}
/>

<LibraryMoveFolderModal />
<LibraryMissingPanel />
{#if gpxGeotag.open}<GpxGeotagModal />{/if}

{#if libraryDrag.kind}
  <div class="lib-page-drag-ghost" style:transform={`translate3d(${libraryDrag.x}px, ${libraryDrag.y}px, 0)`}>
    {libraryDrag.label}
  </div>
{/if}

<style>
  .lib-page {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .lib-page-drag-ghost {
    position: fixed;
    left: var(--space-2xs);
    top: var(--space-2xs);
    z-index: var(--z-modal);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text-bright);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    will-change: transform;
    pointer-events: none;
  }

  .lib-page-row {
    --resizable-pane-fallback-width: calc(var(--space-xl) * 9);
    display: flex;
    gap: var(--space-sm);
    align-items: stretch;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  /* A wide screen gives the open filter drawer its own room: the grid
     narrows beside it instead of being covered. */
  .lib-page-main.filters-pushed {
    --lib-page-covered: var(--filter-drawer-width);
    padding-right: var(--filter-drawer-width);
  }
  .lib-page-main.catalog-drawer {
    --filter-drawer-width: min(26rem, 90%);
  }
  .lib-page-main {
    --filter-drawer-width: min(22rem, 90%);
    position: relative;
    flex: 1;
    height: 100%;
    min-height: 0;
    min-width: 0;
  }

  .lib-page-view {
    height: 100%;
    min-height: 0;
  }

  .lib-page-scrub {
    display: flex;
    flex: 0 0 calc(var(--space-xl) * 2.5);
    flex-direction: column;
    gap: var(--space-2xs);
    height: 100%;
    min-height: 0;
  }

  .lib-page-total.is-hidden {
    visibility: hidden;
  }
  .lib-page-total {
    display: grid;
    justify-items: center;
    gap: var(--space-3xs);
    margin: 0;
    padding-top: var(--space-xl);
    text-transform: uppercase;
  }

  .lib-page-total strong {
    color: var(--text-bright);
    font: 700 var(--fs-base) / 1 var(--mono);
    letter-spacing: var(--track-dense);
  }

  .lib-page-total span {
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
  }

  .lib-page-scrub-track {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  @media (max-width: 64rem) {
    .lib-page-scrub {
      display: none;
    }

    .lib-page-row {
      --resizable-pane-fallback-width: calc(var(--space-xl) * 7);
    }
  }
</style>
