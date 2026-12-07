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
  import CatalogStatusRow from './CatalogStatusRow.svelte';
  import PreviewsCoverage from './PreviewsCoverage.svelte';
  import {
    t,
    libraryStatus,
    libraryIngestStart,
    libraryIngestPause,
    libraryIngestProgress,
    onIngestProgress,
  } from '../lib/library-bridge.js';
  import { libraryFilter, mergedFacets } from '../lib/library/library-filter.svelte.js';
  import { librarySettings } from '../lib/library/library-settings.svelte.js';

  let { variant = 'inline' } = $props();

  let status = $state(null);
  let ingestRunning = $state(false);
  let ingestSnapshot = $state(null);
  let ingestError = $state('');

  const previewScope = $derived(mergedFacets()?.folder ?? null);

  async function refreshIngest() {
    try {
      const st = await libraryIngestProgress();
      ingestRunning = st.running;
      if (st.running && st.last) ingestSnapshot = st.last;
      status = { ...(status ?? {}), embedded_count: st.progress.done };
    } catch {
      // store not open yet — the button stays; start surfaces real errors.
    }
  }

  $effect(() => {
    void libraryFilter.dataRevision;
    libraryStatus()
      .then((st) => (status = { ...(status ?? {}), ...st }))
      .catch(() => {});
  });

  $effect(() => {
    let unlisten;
    onIngestProgress((payload) => {
      if (payload?.phase === 'error') {
        ingestError = String(payload.message || 'indexing failed');
        ingestRunning = false;
        return;
      }
      ingestSnapshot = payload;
      ingestRunning = payload.phase === 'embedding' || payload.phase === 'hnsw';
      status = { ...(status ?? {}), embedded_count: payload.done };
    }).then((fn) => {
      unlisten = fn;
    });
    refreshIngest();
    return () => unlisten?.();
  });

  async function startIngest() {
    ingestError = '';
    try {
      await libraryIngestStart();
      ingestRunning = true;
    } catch (error) {
      ingestError = String(error);
      ingestRunning = false;
    }
  }

  async function pauseIngest() {
    try {
      await libraryIngestPause();
    } catch (error) {
      ingestError = String(error);
    }
  }

  function formatEta(seconds) {
    const total = Math.max(0, Math.round(seconds));
    if (total >= 3600) return `${Math.floor(total / 3600)}h ${Math.floor((total % 3600) / 60)}m`;
    if (total >= 60) return `${Math.floor(total / 60)}m`;
    return `${total}s`;
  }

  function ingestLabel(snapshot) {
    if (snapshot.phase === 'hnsw') return t('catalog.indexBuilding');
    return t('catalog.indexRunning', {
      done: snapshot.done,
      total: snapshot.total,
      rate: snapshot.img_per_s.toFixed(1),
      eta: formatEta(snapshot.eta_s),
      ep: snapshot.ep,
    });
  }

  const indexIncomplete = $derived(
    Boolean(status && status.asset_count > 0 && status.embedded_count < status.asset_count),
  );
  const indexResumable = $derived(
    (status?.embedded_count ?? 0) > 0 || ingestSnapshot?.phase === 'paused',
  );

  // Resumes an index already begun: the first start, which downloads the
  // search model, is the user's.
  let autoIndexFired = false;
  $effect(() => {
    if (!librarySettings.autoIndex || autoIndexFired) return;
    if (indexIncomplete && indexResumable && !ingestRunning && ingestSnapshot?.phase !== 'paused') {
      autoIndexFired = true;
      startIngest();
    }
  });
</script>

{#if variant === 'row'}
  {#if status && status.asset_count > 0}
    <CatalogStatusRow
      label={t('catalog.statusSearch')}
      value={t('catalog.statusOf', {
        done: (status.embedded_count ?? 0).toLocaleString(),
        total: status.asset_count.toLocaleString(),
      })}
      percent={indexIncomplete || ingestRunning ? ((status.embedded_count ?? 0) / status.asset_count) * 100 : null}
      detail={ingestRunning && ingestSnapshot ? ingestLabel(ingestSnapshot) : ''}
      error={ingestError ? t('catalog.indexFailed', { error: ingestError }) : ''}
      actions={ingestRunning
        ? [{ label: t('catalog.statusPause'), onclick: pauseIngest }]
        : indexIncomplete
          ? [{ label: indexResumable ? t('catalog.statusResume') : t('catalog.statusStart'), onclick: startIngest }]
          : []}
    />
  {/if}
  <PreviewsCoverage scope={previewScope} variant="row" />
{:else if status && status.asset_count > 0}
  <div class="lib-maint">
    {#if ingestRunning && ingestSnapshot}
      <span class="lib-maint-progress">{ingestLabel(ingestSnapshot)}</span>
      <Button variant="secondary" size="sm" onclick={pauseIngest}>
        {t('catalog.indexPause')}
      </Button>
    {:else if indexIncomplete}
      <Button variant="secondary" size="sm" onclick={startIngest}>
        {indexResumable ? t('catalog.indexResume') : t('catalog.indexAction')}
      </Button>
    {/if}
    <PreviewsCoverage scope={previewScope} />
    {#if ingestError}
      <p class="lib-maint-error">{t('catalog.indexFailed', { error: ingestError })}</p>
    {/if}
  </div>
{/if}

<style>
  .lib-maint {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
  }

  .lib-maint-progress {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .lib-maint-error {
    margin: 0;
    flex-basis: 100%;
    color: var(--error);
    font-size: var(--fs-xs);
  }
</style>
