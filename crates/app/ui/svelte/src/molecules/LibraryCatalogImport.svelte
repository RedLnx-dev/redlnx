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
  import { t } from '../lib/library-bridge.js';
  import { libraryFilter } from '../lib/library/library-filter.svelte.js';
  import {
    catalogImport,
    catalogConflictCount,
    openCatalogSync,
    refreshCatalogSources,
  } from '../lib/library/catalog-import.svelte.js';

  let picked = $state('');

  $effect(() => {
    void libraryFilter.dataRevision;
    void refreshCatalogSources();
  });

  const sources = $derived(catalogImport.sources ?? []);
  const target = $derived(
    sources.find((source) => String(source.id) === picked) ?? sources[0] ?? null,
  );
  const busy = $derived(Boolean(catalogImport.progress) && !catalogImport.progress.error);
</script>

<div class="lib-catalog-import">
  {#if sources.length}
    <div class="lib-catalog-import-actions">
      <button
        type="button"
        class="action"
        disabled={busy || !target}
        title={target ? t('catalog.lrSyncSource', { name: target.label }) : ''}
        onclick={() => target && openCatalogSync(target)}
      >
        <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
          <path
            d="M13.5 8a5.5 5.5 0 1 1-1.7-3.9M13.5 2v3h-3"
            fill="none"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
          />
        </svg>
        <span>{t('catalog.syncCurrentCatalog')}</span>
      </button>
    </div>
  {/if}

  {#if sources.length > 1}
    <select class="picker" bind:value={picked} aria-label={t('catalog.syncPickSource')}>
      {#each sources as source (source.id)}
        <option value={String(source.id)}>{source.label}</option>
      {/each}
    </select>
  {/if}
  {#if catalogImport.progress?.phase}
    <p class="lib-catalog-import-note">
      {t('catalog.importBatchRunning', {
        label: catalogImport.progress.currentLabel || '',
        done: catalogImport.progress.done,
        total: catalogImport.progress.total,
      })}
    </p>
  {/if}
  {#if catalogImport.report}
    <p class="lib-catalog-import-note">
      {t('catalog.importBatchDone', {
        succeeded: catalogImport.report.succeeded,
        failed: catalogImport.report.failed,
        conflicts: catalogConflictCount(catalogImport.report),
      })}
    </p>
  {/if}
  {#if catalogImport.progress?.error}
    <p class="lib-catalog-import-error">
      {t('catalog.importFailed', { error: catalogImport.progress.error })}
    </p>
  {/if}
</div>

<style>
  .lib-catalog-import {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
  }

  .lib-catalog-import-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }

  .action {
    display: inline-flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    cursor: pointer;
  }

  .action svg {
    flex: none;
    color: var(--text-muted);
  }

  .action:hover:enabled,
  .action:focus-visible {
    color: var(--text-bright);
    border-color: var(--primary-border);
    outline: none;
  }

  .action:hover:enabled svg {
    color: var(--primary);
  }

  .action:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .picker {
    width: 100%;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: 500 var(--fs-2xs) / 1.4 var(--mono);
  }

  .lib-catalog-import-note {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .lib-catalog-import-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-2xs);
  }
</style>
