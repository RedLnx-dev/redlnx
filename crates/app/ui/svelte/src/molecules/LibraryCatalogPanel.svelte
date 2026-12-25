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
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import CatalogStatusRow from './CatalogStatusRow.svelte';
  import LibraryCatalogImport from './LibraryCatalogImport.svelte';
  import LibraryMaintenance from './LibraryMaintenance.svelte';
  import LibraryTrainFlags from './LibraryTrainFlags.svelte';
  import Modal from './Modal.svelte';
  import Slider from '../Slider.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { showToast, t } from '../lib/library-bridge.js';
  import { catalogSpace, checkCatalogSpace, optimizeCatalog } from '../lib/library/catalog-compact.svelte.js';
  import { libraryTrainFlags } from '../lib/train-bridge.js';
  import { catalogImport } from '../lib/library/catalog-import.svelte.js';
  import { dedupReview } from '../lib/library/filter-drawer.svelte.js';
  import {
    appearance,
    PHOTO_BORDER_RANGE,
    PHOTO_GAP_DEFAULT,
    PHOTO_GAP_RANGE,
    setPhotoBorder,
    setPhotoGap,
    setSidebarScale,
    SIDEBAR_SCALE_DEFAULT,
    SIDEBAR_SCALE_RANGE,
  } from '../lib/library/library-appearance.svelte.js';
  import {
    cancelMissingScan,
    missingScan,
    openMissingPanel,
    startMissingScan,
  } from '../lib/library/library-missing.svelte.js';
  import {
    librarySettings,
    loadMediaWatcherEnabled,
    setAutoIndex,
    setMediaWatcherEnabled,
    setShowBadges,
  } from '../lib/library/library-settings.svelte.js';
  import { libraryWorkspace, workspaceFromSource } from '../lib/library/library-workspace.svelte.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';
  import { dropStaleFaceVectors, staleFaces, staleFaceVectors } from '../lib/library/people.svelte.js';

  // The catalog panel, in the drawer beside the grid. Ordered by how often a
  // photographer comes here: is the catalog healthy (each line a state and
  // the action it calls for), the catalogs it was built from, the look of the
  // grid — seen changing next to it — and, last, where the deeper settings live.
  let { onclose } = $props();

  // One accordion section stays open at a time so the drawer never turns into
  // a wall of controls; the last choice is kept on this machine.
  const GROUPS_KEY = 'redlnx.library.catalogPanelGroup';
  let openGroup = $state(readOpenGroup());

  function readOpenGroup() {
    try {
      const stored = localStorage.getItem(GROUPS_KEY);
      if (stored !== null) return stored;
    } catch {
      // Unreadable or blocked storage: fall back to the default.
    }
    return 'prepare';
  }

  function toggleGroup(key) {
    openGroup = openGroup === key ? '' : key;
    try {
      localStorage.setItem(GROUPS_KEY, openGroup);
    } catch {
      // The choice still holds for this session.
    }
  }

  let hasTrainFlags = $state(false);

  $effect(() => {
    loadMediaWatcherEnabled().catch(() => {});
  });

  const sources = $derived(catalogImport.sources ?? []);

  // The flags alone, a light read: the sources' summary walks every photo.
  $effect(() => {
    libraryTrainFlags()
      .then((rows) => (hasTrainFlags = (rows || []).length > 0))
      .catch(() => (hasTrainFlags = false));
  });

  const missingValue = $derived(
    missingScan.running
      ? t('catalog.missingScanCounts', { checked: missingScan.checked, total: missingScan.total })
      : missingScan.missing > 0
        ? t('catalog.statusMissingCount', { count: missingScan.missing.toLocaleString() })
        : missingScan.lastChecked
          ? t('catalog.statusAllInPlace')
          : t('catalog.statusNotChecked'),
  );

  function reviewMissing() {
    openMissingPanel();
    onclose?.();
  }

  let confirmOptimize = $state(false);

  let staleBusy = $state(false);

  $effect(() => {
    void staleFaceVectors();
  });

  async function dropStaleFaces() {
    staleBusy = true;
    try {
      await dropStaleFaceVectors();
      showToast(t('catalog.staleFacesRemoved'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      staleBusy = false;
    }
  }

  const databaseValue = $derived(
    catalogSpace.running
      ? t('catalog.statusOf', { done: catalogSpace.done, total: catalogSpace.total })
      : catalogSpace.estimate
        ? catalogSpace.estimate.tables.length
          ? t('catalog.statusDatabaseReclaim', {
              size: formatBytes(catalogSpace.estimate.reclaimableBytes),
              total: formatBytes(catalogSpace.estimate.databaseBytes),
            })
          : t('catalog.statusDatabaseCompact', { total: formatBytes(catalogSpace.estimate.databaseBytes) })
        : catalogSpace.report
          ? t('catalog.statusDatabaseOptimized', {
              before: formatBytes(catalogSpace.report.beforeBytes),
              after: formatBytes(catalogSpace.report.afterBytes),
            })
          : t('catalog.statusNotChecked'),
  );

  const databaseActions = $derived(
    catalogSpace.running
      ? []
      : [
          ...(catalogSpace.estimate?.tables.length
            ? [{ label: t('catalog.statusOptimize'), onclick: () => (confirmOptimize = true) }]
            : []),
          {
            label: catalogSpace.estimate ? t('catalog.statusCheckAgain') : t('catalog.statusCheck'),
            disabled: catalogSpace.checking,
            onclick: () => void checkCatalogSpace(),
          },
        ],
  );

  function reviewDuplicates() {
    dedupReview.open = true;
    onclose?.();
  }

  // A catalog makes its workspace once; asked again it opens that one.
  let making = $state('');

  async function openSourceWorkspace(source) {
    making = source.id;
    try {
      await workspaceFromSource(source.id);
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      making = '';
    }
  }

  function openSettings(anchor) {
    onclose?.();
    openSettingsAt(anchor);
  }

  // Same atomic slider Develop uses: double-click resets to the default,
  // clicking the value types an exact number.
  const gridSliders = $derived([
    {
      labelKey: 'catalog.appearancePhotoGap',
      min: PHOTO_GAP_RANGE.min,
      max: PHOTO_GAP_RANGE.max,
      step: 1,
      suffix: 'px',
      defaultValue: PHOTO_GAP_DEFAULT,
      value: appearance.photoGap,
      commit: setPhotoGap,
    },
    {
      labelKey: 'catalog.appearancePhotoBorder',
      min: PHOTO_BORDER_RANGE.min,
      max: PHOTO_BORDER_RANGE.max,
      step: 1,
      suffix: 'px',
      defaultValue: 0,
      value: appearance.photoBorder,
      commit: setPhotoBorder,
    },
    {
      labelKey: 'catalog.appearanceSidebarScale',
      min: SIDEBAR_SCALE_RANGE.min,
      max: SIDEBAR_SCALE_RANGE.max,
      step: 5,
      suffix: '%',
      defaultValue: SIDEBAR_SCALE_DEFAULT,
      value: appearance.sidebarScale,
      commit: setSidebarScale,
    },
  ]);
</script>

<div class="cp">
  <div class="cp-head">
    <span class="cp-title">{t('catalog.catalogPanelTitle')}</span>
    <span class="cp-gap"></span>
    <CloseButton label={t('common.close')} onclick={() => onclose?.()} />
  </div>

  {#snippet group(key, icon, title, summary, content)}
    <section class="group" class:open={openGroup === key}>
      <button type="button" class="group-head" aria-expanded={openGroup === key} onclick={() => toggleGroup(key)}>
        <svg class="icon" viewBox="0 0 16 16" aria-hidden="true">
          {#if icon === 'prepare'}
            <circle cx="7" cy="7" r="4.5" /><path d="M10.4 10.4 14 14M7 4.6v1.2M7 8.2v1.2M4.6 7h1.2M8.2 7h1.2" />
          {:else if icon === 'cleanup'}
            <rect x="2" y="5" width="7" height="8" rx="1" /><path d="M5 5V3h8v8h-4" />
          {:else if icon === 'catalogs'}
            <ellipse cx="8" cy="4" rx="5" ry="1.8" />
            <path d="M3 4v8c0 1 2.2 1.8 5 1.8s5-.8 5-1.8V4M3 8c0 1 2.2 1.8 5 1.8s5-.8 5-1.8" />
          {:else if icon === 'grid'}
            <path d="M2.5 2.5h4.5v4.5H2.5zM9 2.5h4.5v4.5H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z" />
          {:else}
            <circle cx="8" cy="8" r="5.5" /><circle cx="8" cy="8" r="2" />
          {/if}
        </svg>
        <span class="group-title">{title}</span>
        {#if summary}<span class="group-summary">{summary}</span>{/if}
        <svg class="chevron" viewBox="0 0 8 8" aria-hidden="true"><path d="M2.5 1 5.5 4 2.5 7" /></svg>
      </button>
      {#if openGroup === key}
        <div class="group-body">{@render content()}</div>
      {/if}
    </section>
  {/snippet}

  {#snippet prepare()}
    <LibraryMaintenance variant="row" />
    <div class="group-toggle">
      <Checkbox
        checked={librarySettings.autoIndex}
        label={t('catalog.gearAutoIndex')}
        onchange={(event) => setAutoIndex(event.currentTarget.checked)}
      />
    </div>
  {/snippet}

  {#snippet cleanup()}
    <CatalogStatusRow
      label={t('catalog.statusMissing')}
      value={missingValue}
      percent={missingScan.running && missingScan.total
        ? (missingScan.checked / missingScan.total) * 100
        : null}
      detail={!missingScan.running && missingScan.lastChecked
        ? t('catalog.missingCheckedAt', { date: new Date(missingScan.lastChecked).toLocaleString() })
        : ''}
      actions={missingScan.running
        ? [{ label: t('catalog.missingScanCancel'), onclick: cancelMissingScan }]
        : [
            ...(missingScan.missing > 0 ? [{ label: t('catalog.statusReview'), onclick: reviewMissing }] : []),
            {
              label: missingScan.lastChecked ? t('catalog.statusCheckAgain') : t('catalog.statusCheck'),
              onclick: () => void startMissingScan(),
            },
          ]}
    />
    <CatalogStatusRow
      label={t('catalog.statusDuplicates')}
      actions={[{ label: t('catalog.statusReview'), onclick: reviewDuplicates }]}
    />
    {#if staleFaces.found?.vectors > 0}
      <CatalogStatusRow
        label={t('catalog.statusStaleFaces')}
        value={t('catalog.staleFacesValue', {
          count: staleFaces.found.vectors.toLocaleString(),
          size: formatBytes(staleFaces.found.bytes),
        })}
        actions={[{ label: t('catalog.staleFacesRemove'), disabled: staleBusy, onclick: dropStaleFaces }]}
      />
    {/if}
    <CatalogStatusRow
      label={t('catalog.statusDatabase')}
      value={databaseValue}
      percent={catalogSpace.running && catalogSpace.total ? (catalogSpace.done / catalogSpace.total) * 100 : null}
      error={catalogSpace.error}
      actions={databaseActions}
    />
  {/snippet}

  {#snippet catalogs()}
    {#each sources as source (source.id)}
      <div class="source-row">
        <p class="source" title={source.normalized_path}>
          <strong>{source.label}</strong>
          <span>
            {t('catalog.sourceImported', {
              count: source.asset_count.toLocaleString(),
              date: new Date(source.imported_ts).toLocaleDateString(),
            })}
          </span>
        </p>
        <Button variant="secondary" size="sm" disabled={making === source.id} onclick={() => openSourceWorkspace(source)}>
          {libraryWorkspace.list.some((workspace) => workspace.source_id === source.id)
            ? t('catalog.workspaceOpenFromCatalog')
            : t('catalog.workspaceFromCatalog')}
        </Button>
      </div>
    {/each}
    <LibraryCatalogImport />
    <div class="group-toggle">
      <Checkbox
        checked={librarySettings.mediaWatcherEnabled}
        label={t('catalog.gearDeviceDetection')}
        onchange={(event) =>
          setMediaWatcherEnabled(event.currentTarget.checked).catch((error) => showToast(String(error), 'error'))}
      />
    </div>
  {/snippet}

  {#snippet grid()}
    <Checkbox
      checked={librarySettings.showBadges}
      label={t('catalog.gearShowBadges')}
      onchange={(event) => setShowBadges(event.currentTarget.checked)}
    />
    <div class="grid-sliders">
      {#each gridSliders as spec (spec.labelKey)}
        <Slider {spec} variant="develop" />
      {/each}
    </div>
  {/snippet}

  {#snippet training()}
    <LibraryTrainFlags />
  {/snippet}

  {@render group('prepare', 'prepare', t('catalog.groupPrepare'), '', prepare)}
  {@render group(
    'cleanup',
    'cleanup',
    t('catalog.groupCleanup'),
    missingScan.missing > 0 ? t('catalog.statusMissingCount', { count: missingScan.missing.toLocaleString() }) : '',
    cleanup,
  )}
  {@render group(
    'catalogs',
    'catalogs',
    t('catalog.groupCatalogs'),
    sources.length ? t('catalog.groupCatalogsCount', { count: sources.length }) : '',
    catalogs,
  )}
  {@render group('grid', 'grid', t('catalog.catalogGrid'), '', grid)}
  {#if hasTrainFlags}
    {@render group('training', 'training', t('catalog.groupTraining'), '', training)}
  {/if}

  <footer>
    <span>{t('catalog.catalogMoreSettings')}</span>
    <button type="button" onclick={() => openSettings('previews')}>{t('catalog.catalogLinkPreviews')}</button>
    <button type="button" onclick={() => openSettings('background-jobs')}>{t('catalog.catalogLinkJobs')}</button>
    <button type="button" onclick={() => openSettings('storage')}>{t('catalog.catalogLinkStorage')}</button>
  </footer>
</div>

<Modal
  open={confirmOptimize}
  kicker={t('catalog.statusDatabase')}
  title={t('catalog.optimizeConfirmTitle')}
  message={t('catalog.optimizeConfirmBody', { size: formatBytes(catalogSpace.estimate?.reclaimableBytes) })}
  confirmLabel={t('catalog.statusOptimize')}
  cancelLabel={t('common.cancel')}
  onconfirm={() => {
    confirmOptimize = false;
    void optimizeCatalog();
  }}
  oncancel={() => (confirmOptimize = false)}
/>

<style>
  .cp {
    display: grid;
    font-family: var(--mono);
  }

  .cp-head {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  /* Same top fade the Collection and Settings sidebars wear. */
  .cp-head::before {
    content: "";
    position: absolute;
    inset: 0 0 auto;
    height: var(--space-3xs);
    background: linear-gradient(90deg, var(--primary), var(--bg-elevated));
    opacity: 0.9;
    pointer-events: none;
  }

  .cp-title {
    color: var(--primary);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .grid-sliders {
    display: grid;
    gap: var(--space-xs);
    padding-top: var(--space-2xs);
  }

  .cp-gap {
    flex: 1;
  }

  .group {
    border-bottom: 1px solid var(--border);
  }

  .group.open {
    background: var(--bg-subtle);
  }

  .group-head {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    width: 100%;
    padding: var(--space-sm);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    text-align: left;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .group.open .group-head {
    color: var(--text-bright);
  }

  .group-head:hover,
  .group-head:focus-visible {
    color: var(--text-bright);
    outline: none;
  }

  .icon {
    flex: none;
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    color: var(--text-muted);
  }

  .group.open .icon {
    color: var(--primary);
  }

  .group-title {
    font: 700 var(--fs-xs) / 1.2 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .group-summary {
    margin-left: auto;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .chevron {
    flex: none;
    width: var(--space-2xs);
    height: var(--space-2xs);
    margin-left: auto;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    color: var(--text-muted);
    transition: transform var(--dur-press) var(--ease-out);
  }

  .group-summary + .chevron {
    margin-left: 0;
  }

  .group.open .chevron {
    transform: rotate(90deg);
  }

  .group-body {
    display: grid;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-sm);
  }

  .group-toggle {
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
  }

  .source-row {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
  }

  .source {
    display: grid;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
    margin: 0;
  }

  .source strong {
    overflow: hidden;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .source span {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-xs);
    padding: var(--space-sm);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.4 var(--mono);
  }

  footer button {
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  footer button:hover {
    color: var(--primary);
  }
</style>
