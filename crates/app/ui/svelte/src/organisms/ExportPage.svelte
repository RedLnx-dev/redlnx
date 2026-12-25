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
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import BatchCompareModal from '../molecules/BatchCompareModal.svelte';
  import CatalogSourcesSidebar from '../molecules/CatalogSourcesSidebar.svelte';
  import ExportDialog from '../molecules/ExportDialog.svelte';
  import ExportQueue from '../molecules/ExportQueue.svelte';
  import ExportAdvanced from '../molecules/ExportAdvanced.svelte';
  import ResizablePane from '../molecules/ResizablePane.svelte';
  import SuiteHeader from '../molecules/SuiteHeader.svelte';
  import { createCatalogSources } from '../lib/catalog-sources.svelte.js';
  import { appearance, setSidebarWidth } from '../lib/library/library-appearance.svelte.js';
  import { dndTarget, libraryDrag, startSourceDrag } from '../lib/library/library-dnd.svelte.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { openPrintSheet } from '../lib/print-sheet.svelte.js';
  import { runStyleBatch, undoStyleBatch } from '../lib/style-batch.js';
  import {
    cancelExport,
    cancelMultiExport,
    lastDir,
    pauseMultiExport,
    pickExportDir,
    rememberDir,
    startHotFolder,
  } from '../lib/export-bridge.js';
  import {
    adjustedPhotos,
    basename,
    cancelBatchApply,
    computeToneBars,
    coreStore,
    onBatchData,
    pickFolder,
    renderStyleSample,
    sampleInfo,
    renderViewerPreview,
    showToast,
    t,
  } from '../lib/batch-bridge.js';

  // Fast path: drop a folder or RAWs (host drop listener), optional style,
  // export. Normal: pick from the catalog sidebar, last worked first. Photos
  // keep their develop unless a style is picked; XMP sidecars are a format.
  // Each Export queues on top.
  const open = $derived($coreStore.currentSection === 'post');
  let query = $state('');
  let version = $state(0);
  $effect(() => onBatchData(() => (version += 1)));
  const packs = $derived.by(() => {
    void version;
    return $coreStore.packs || [];
  });

  const EXPORT_DROP_KEY = 'export:drop';
  const dragArmed = $derived(libraryDrag.kind === 'folder' || libraryDrag.kind === 'collection');
  const sources = createCatalogSources({
    isOpen: () => open,
    getQuery: () => query,
  });

  function dragSource(section, event, node) {
    if (section !== 'folder' && section !== 'collection' && section !== 'workspace') return;
    startSourceDrag(event, {
      kind: section === 'folder' ? 'folder' : 'collection',
      label: node.label,
      count: node.count ?? 0,
      prefix: EXPORT_DROP_KEY,
      drop: () => void sources.chooseScope(section, node),
    });
  }

  // Advanced, closed by default: most exports keep the develop.
  let styleId = $state(null);
  let strength = $state(100);
  let denoise = $state(false);
  let uniform = $state(false);
  const selectedStyle = $derived(
    packs.flatMap((pack) => pack.substyles || []).find((style) => style.id === styleId) || null,
  );

  // A style develops the photos before the export, as an undoable batch.
  let applied = $state(null);
  let undoBusy = $state(false);
  let styleAdjusted = $state(0);
  $effect(() => {
    const photos = open && selectedStyle ? sources.photoPaths : [];
    void applied;
    if (!photos.length) {
      styleAdjusted = 0;
      return;
    }
    let current = true;
    adjustedPhotos(photos)
      .then((paths) => {
        if (current) styleAdjusted = paths.length;
      })
      .catch((error) => console.warn('adjusted photos not read', error));
    return () => (current = false);
  });
  const styleOverwriteNote = $derived(
    selectedStyle && styleAdjusted
      ? t('post.exportApplyAdjusted', { count: styleAdjusted, total: sources.photoPaths.length })
      : '',
  );

  async function undo() {
    if (!applied?.report?.batch_id || undoBusy) return;
    undoBusy = true;
    try {
      const outcome = await undoStyleBatch(applied.report.batch_id);
      if (!outcome.skipped.length) {
        bumpLibraryData();
        applied = null;
      }
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      undoBusy = false;
    }
  }

  // Each Export snapshots photos, settings, destination and style (applied
  // first as an undoable batch); jobs run one at a time, in order.
  let dialog = $state(null);
  let queue = $state([]);
  let draining = false;
  let jobCount = 0;

  async function enqueue() {
    if (!sources.photoPaths.length) return;
    const photosNow = [...sources.photoPaths];
    const style = selectedStyle && { styleId: selectedStyle.id, styleName: selectedStyle.name, photos: photosNow, intensity: strength, uniform };
    // In XMP format the style lands in each photo's sidecar: the apply batch alone.
    if (dialog?.currentFormat() === 'xmp') {
      if (!style) {
        showToast(t('post.exportXmpNeedsStyle'), 'info');
        return;
      }
      enqueueStyle(style, sources.sourceLabel, 'XMP');
      return;
    }
    const prepared = await dialog?.prepare();
    if (!prepared) return;
    const job = { label: sources.sourceLabel, count: photosNow.length, status: 'queued', completed: 0, failed: 0, paused: false, error: '' };
    queue = [...queue, { ...job, ...prepared, id: ++jobCount, style }];
    void drain();
  }

  function enqueueStyle(style, label, formats) {
    queue = [
      ...queue,
      {
        id: ++jobCount,
        label,
        count: style.photos.length,
        total: style.photos.length,
        formats,
        status: 'queued',
        completed: 0,
        failed: 0,
        paused: false,
        error: '',
        applyOnly: true,
        style,
      },
    ];
    void drain();
  }

  // The folder to watch, then the export folder; the panel's settings and style
  // of this moment are what its new photos get. System status drives it after.
  async function watchFolder() {
    try {
      const inputDir = await pickExportDir(lastDir('export.hotFolder'));
      if (!inputDir) return;
      const request = await dialog?.hotFolderRequest();
      if (!request) return;
      await startHotFolder({ inputDir, request, styleId: selectedStyle?.id || null, styleStrength: strength });
      rememberDir('export.hotFolder', inputDir);
      showToast(t('post.hotFolderOn', { dir: basename(inputDir) }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  const updateJob = (id, patch) => (queue = queue.map((job) => (job.id === id ? { ...job, ...patch } : job)));
  const cancelling = (id) => Boolean(queue.find((job) => job.id === id)?.cancelling);

  async function runJob(job) {
    try {
      if (job.style) {
        updateJob(job.id, { status: 'styling', completed: 0 });
        // The photo being read changes many times a second; its preview, once a second.
        let shownAt = 0;
        const { report } = await runStyleBatch(job.style, {
          onprogress: (progress) => {
            const patch = { completed: Number(progress.completed || 0) };
            if (Date.now() - shownAt >= 1000) {
              shownAt = Date.now();
              patch.current = progress.current || null;
            }
            updateJob(job.id, patch);
          },
          cancelled: () => cancelling(job.id),
        });
        applied = { report, styleName: job.style.styleName || '' };
        bumpLibraryData();
        if (job.applyOnly) {
          updateJob(job.id, { status: 'done', completed: Number(report?.applied || 0), current: null });
          return;
        }
        if (cancelling(job.id)) {
          updateJob(job.id, { status: 'cancelled', current: null });
          return;
        }
      }
      updateJob(job.id, { status: 'running', completed: 0, current: null });
      const report = await job.run((payload) =>
        updateJob(job.id, {
          completed: Number(payload.completed || 0),
          failed: Number(payload.failed || 0),
          total: Number(payload.total || job.total),
        }),
      );
      if (report?.error) updateJob(job.id, { status: 'failed', error: report.error });
      else if (report?.cancelled || cancelling(job.id)) updateJob(job.id, { status: 'cancelled' });
      else updateJob(job.id, { status: 'done', completed: Number(report?.successful || 0), skipped: Number(report?.skipped || 0), failed: Number(report?.failed || 0) });
    } catch (error) {
      if (cancelling(job.id)) {
        updateJob(job.id, { status: 'cancelled' });
        return;
      }
      showToast(String(error), 'error');
      updateJob(job.id, { status: 'failed', error: String(error) });
    }
  }

  async function drain() {
    if (draining) return;
    draining = true;
    try {
      for (let job = queue.find((item) => item.status === 'queued'); job; job = queue.find((item) => item.status === 'queued')) {
        await runJob(job);
      }
    } finally {
      draining = false;
    }
  }

  async function cancelJob(job) {
    if (job.status === 'queued') {
      queue = queue.filter((item) => item.id !== job.id);
      return;
    }
    updateJob(job.id, { cancelling: true });
    if (job.status === 'styling') {
      await cancelBatchApply().catch((error) => showToast(String(error), 'error'));
      return;
    }
    try {
      const accepted = await (job.multi ? cancelMultiExport() : cancelExport());
      if (!accepted) {
        updateJob(job.id, { cancelling: false });
        showToast(t('workbench.cancelUnavailable'), 'info');
      }
    } catch (error) {
      updateJob(job.id, { cancelling: false });
      showToast(String(error), 'error');
    }
  }

  async function pauseJob(job) {
    try {
      await pauseMultiExport(!job.paused);
      updateJob(job.id, { paused: !job.paused });
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  let compare = $state(null);
  async function openCompare(index = 0) {
    const path = sources.photoPaths[index];
    if (!path || !selectedStyle) return;
    const style = selectedStyle;
    compare = { index, before: null, after: null, error: '' };
    const [before, after] = await Promise.allSettled([renderViewerPreview([path]), renderStyleSample(path, style, strength)]);
    if (compare?.index !== index) return;
    compare = {
      index,
      before: before.status === 'fulfilled' ? before.value?.[0]?.url || null : null,
      after: after.status === 'fulfilled' ? after.value?.src || null : null,
      adjustments: after.status === 'fulfilled' ? after.value?.adjustments || null : null,
      error: after.status === 'rejected' ? String(after.reason) : '',
    };
  }

  function openPrintFromExport() {
    const list = sources.fromFiles
      ? sources.photoPaths.map((path) => ({ path }))
      : sources.photos;
    if (!list?.length) return;
    openPrintSheet(list);
  }

  $effect(() => {
    if (!open) return;
    const onShortcut = () => openPrintFromExport();
    window.addEventListener('redlnx:print-from-export', onShortcut);
    return () => window.removeEventListener('redlnx:print-from-export', onShortcut);
  });
</script>

<div class="export-page">
  <SuiteHeader bind:search={query} placeholder={t('post.exportSearchSources')} />

  <div class="export-row">
    <ResizablePane
      width={appearance.sidebarWidth}
      min={appearance.sidebarMin}
      max={appearance.sidebarMax}
      label={t('manualEdit.sidebar.resizeLeft')}
      oninput={(width) => setSidebarWidth(width, { persist: false })}
      oncommit={(width) => setSidebarWidth(width)}
    >
      <CatalogSourcesSidebar
        folders={sources.folders}
        collections={sources.collections}
        workspaces={sources.workspaces}
        recent={sources.latest}
        selectedKey={sources.scope?.key || ''}
        onselect={sources.chooseScope}
        ondrag={dragSource}
      />
    </ResizablePane>

    <main class="export-main">
      {#if queue.length}
        <ExportQueue
          jobs={queue}
          onpause={pauseJob}
          oncancel={cancelJob}
          ondismiss={(job) => (queue = queue.filter((item) => item.id !== job.id))}
        />
      {/if}
      <div
        class="export-drop"
        class:armed={dragArmed}
        class:over={libraryDrag.overKey === EXPORT_DROP_KEY}
        use:dndTarget={{ key: EXPORT_DROP_KEY, label: t('post.loadDrop') }}
      >
        <span>{t('post.loadDrop')}</span>
        <Button size="sm" variant="ghost" onclick={pickFolder}>{t('workbench.browse')}</Button>
        <Button size="sm" variant="ghost" onclick={watchFolder}>{t('post.hotFolder')}</Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={!sources.photoPaths.length}
          onclick={openPrintFromExport}
        >
          <MenuIcon name="print" size={14} />
          {t('print.open')}
        </Button>
      </div>
      {#if applied}
        <div class="export-applied">
          <span>{t('post.exportApplied', { count: applied.report.applied, style: applied.styleName })}</span>
          <Button size="sm" variant="ghost" disabled={undoBusy} onclick={undo}>{t('post.exportUndo')}</Button>
        </div>
      {/if}
      {#if sources.loading}
        <p class="export-loading">{t('common.working')}</p>
      {/if}
      <ExportDialog bind:this={dialog} {open} page photos={sources.fromFiles ? sources.photoPaths : sources.photos} {denoise} {styleOverwriteNote} onexport={enqueue}>
        {#snippet advanced()}
          <ExportAdvanced {packs} bind:styleId bind:strength bind:uniform bind:denoise oncompare={() => openCompare(0)} />
        {/snippet}
      </ExportDialog>
    </main>
  </div>
</div>

<BatchCompareModal
  open={Boolean(compare)}
  title={compare ? basename(sources.photoPaths[compare.index] || '') : ''}
  src={compare?.before}
  afterSrc={compare?.after}
  pending={Boolean(compare && !compare.error && !(compare.before && compare.after))}
  error={compare?.error || ''}
  info={compare ? sampleInfo(compare.adjustments, uniform) : []}
  styleName={selectedStyle?.name || ''}
  bars={selectedStyle ? computeToneBars(selectedStyle.adjustment_preview || {}) : []}
  index={compare?.index ?? 0}
  total={sources.photoPaths.length}
  onprev={() => openCompare(Math.max(0, (compare?.index ?? 0) - 1))}
  onnext={() => openCompare(Math.min(sources.photoPaths.length - 1, (compare?.index ?? 0) + 1))}
  onclose={() => (compare = null)}
/>

{#if open && libraryDrag.kind}
  <div class="export-drag-ghost" style:transform={`translate3d(${libraryDrag.x}px, ${libraryDrag.y}px, 0)`}>
    {libraryDrag.label}
  </div>
{/if}

<style>
  .export-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .export-row {
    --resizable-pane-fallback-width: calc(var(--space-xl) * 9);
    display: flex;
    flex: 1;
    gap: var(--space-sm);
    align-items: stretch;
    min-height: 0;
    overflow: hidden;
  }

  .export-main {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-md);
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }

  .export-main :global(.export-dialog-page) {
    width: 100%;
    max-height: none;
    overflow: visible;
    box-shadow: none;
  }

  .export-drop {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    padding: var(--space-md);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-lg);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .export-drop.armed {
    border-color: var(--text-muted);
  }

  .export-drop.armed.over {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .export-drag-ghost {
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

  .export-applied {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .export-loading {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
