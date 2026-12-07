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
  import Button from '../atoms/Button.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import {
    lastDir,
    libraryImportDuplicateScan,
    libraryImportStart,
    onImportJobProgress,
    rememberDir,
    selectFolder,
    selectPhotoSources,
  } from '../lib/library-bridge.js';
  import {
    cancelScan,
    clearPreflight,
    duplicateScanFailed,
    forgetSelection,
    gradingPayload,
    importPreflight,
    scanSources,
    selectedCandidateBytes,
    selectedCandidateCount,
    selectionPayload,
  } from '../lib/library/import-preflight.svelte.js';
  import { importGridView } from '../lib/library/import-view.svelte.js';
  import { librarySettings, setImportDestination } from '../lib/library/library-settings.svelte.js';

  // A card or a folder copied into the catalog, inside the onboarding step:
  // the same scan and import job as the Import, without the per-photo grid.
  // `source`: a card already inserted, scanned instead of asking for one.
  let { tr, source: inserted = '', oncancel } = $props();

  let source = $state('');
  let destination = $state(librarySettings.importDestination);
  let jobId = $state('');
  let progress = $state(null);
  let starting = $state(false);
  let error = $state('');

  const count = $derived(selectedCandidateCount());
  const scanned = $derived(Boolean(importPreflight.id) && !importPreflight.loading);
  const finished = $derived(['done', 'attention', 'error'].includes(progress?.phase));
  const canImport = $derived(scanned && count > 0 && Boolean(destination) && !starting && !jobId);

  function size(bytes) {
    const gb = bytes / (1024 * 1024 * 1024);
    return gb >= 1
      ? tr('catalog.importSizeGb', { value: gb.toFixed(2) })
      : tr('catalog.importSizeMb', { value: (bytes / (1024 * 1024)).toFixed(1) });
  }

  async function scan(path) {
    source = path;
    error = '';
    const result = await scanSources([path], importGridView.sort);
    if (!result) return;
    void libraryImportDuplicateScan(result.id).catch((failure) => {
      if (importPreflight.id === result.id) duplicateScanFailed(failure);
    });
  }

  async function pickSource() {
    try {
      const paths = await selectPhotoSources(true, lastDir('import.source'));
      if (!paths?.length) return;
      rememberDir('import.source', paths[0]);
      await scan(paths[0]);
    } catch (failure) {
      error = String(failure);
    }
  }

  async function pickDestination() {
    try {
      const picked = await selectFolder(destination || null);
      if (picked) destination = picked;
    } catch (failure) {
      error = String(failure);
    }
  }

  async function start() {
    if (!canImport) return;
    starting = true;
    error = '';
    try {
      const id = await libraryImportStart({
        preflightId: importPreflight.id,
        selection: selectionPayload(),
        grading: gradingPayload(),
        mode: 'copy',
        destination,
        collectionId: null,
        skipDuplicates: true,
        mergeWorkspaces: [],
      });
      setImportDestination(destination);
      forgetSelection();
      cancelScan();
      clearPreflight();
      jobId = id || '';
    } catch (failure) {
      error = String(failure);
    } finally {
      starting = false;
    }
  }

  function cancel() {
    cancelScan();
    clearPreflight();
    oncancel?.();
  }

  onMount(() => {
    // A card inserted while this step is open is taken as the source.
    const onMedia = (event) => {
      const path = event.detail?.mountPath || event.detail?.paths?.[0];
      if (path && !jobId) void scan(path);
    };
    window.addEventListener('redlnx:media-inserted', onMedia);
    let unlisten;
    onImportJobProgress((next) => {
      if (jobId && next?.jobId === jobId) progress = next;
    }).then((dispose) => (unlisten = dispose));
    if (inserted) void scan(inserted);
    else void pickSource();
    return () => {
      window.removeEventListener('redlnx:media-inserted', onMedia);
      unlisten?.();
      if (!jobId) {
        cancelScan();
        clearPreflight();
      }
    };
  });
</script>

<div class="card-import">
  <div class="row">
    <span class="label">{tr('catalog.importSource')}</span>
    <span class="path">{source}</span>
    <Button variant="ghost" size="sm" disabled={Boolean(jobId) || starting} onclick={pickSource}>
      {tr('catalog.importBrowse')}
    </Button>
  </div>

  {#if importPreflight.loading}
    <p class="status" role="status">
      <Spinner size="var(--space-md)" label={tr('wizard.cardScanning')} />
      {tr('wizard.cardScanning')}
    </p>
  {:else if scanned && !jobId}
    <p class="status">
      {tr('catalog.importEstimateValue', { count, size: size(selectedCandidateBytes()) })}
    </p>
  {/if}

  {#if scanned || jobId}
    <div class="row">
      <span class="label">{tr('catalog.importDestination')}</span>
      <span class="path">{destination || tr('catalog.importChooseFolder')}</span>
      <Button variant="ghost" size="sm" disabled={Boolean(jobId) || starting} onclick={pickDestination}>
        {tr('catalog.importBrowse')}
      </Button>
    </div>
  {/if}

  {#if jobId}
    <p class="status" role="status">
      {#if finished}
        {tr('catalog.importJobDone', { count: progress?.done ?? 0 })}
      {:else}
        <Spinner size="var(--space-md)" label={tr('wizard.importing')} />
        {tr('wizard.cardProgress', { done: progress?.done ?? 0, total: progress?.total ?? count })}
      {/if}
    </p>
  {/if}

  {#if error || importPreflight.error}
    <p class="error" role="alert">{error || importPreflight.error}</p>
  {/if}

  <div class="actions">
    {#if !jobId}
      <Button variant="ghost" size="sm" disabled={starting} onclick={cancel}>{tr('common.cancel')}</Button>
      <Button variant="primary" size="sm" disabled={!canImport} onclick={start}>
        {starting ? tr('catalog.importStarting') : tr('catalog.importAction')}
      </Button>
    {/if}
  </div>
</div>

<style>
  .card-import {
    display: grid;
    gap: var(--space-md);
    max-width: 64rem;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-sm);
  }
  .label {
    color: var(--text);
    font-weight: 600;
  }
  .path {
    overflow-wrap: anywhere;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.4 var(--mono);
  }
  .status {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
  .actions {
    display: flex;
    gap: var(--space-sm);
  }
</style>
