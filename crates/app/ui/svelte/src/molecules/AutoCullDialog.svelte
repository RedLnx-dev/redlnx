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
  import Button from '../atoms/Button.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import ModalShell from './ModalShell.svelte';
  import {
    librarySemanticStart,
    saveCullRatings,
    showToast,
    t,
  } from '../lib/library-bridge.js';
  import { CULL_QUEUE_CONFIRM_THRESHOLD } from '../lib/library/cull-assist.svelte.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';

  let { report = null, paths = [], onclose } = $props();

  let applying = $state(false);
  let queueArmed = $state(false);

  const rejects = $derived((report?.proposals || []).filter((proposal) => proposal.reject));

  function countLabel(oneKey, manyKey, count) {
    return t(count === 1 ? oneKey : manyKey, { count });
  }

  function fileName(path) {
    return basename(path);
  }

  // Scoped to the assisted set — the import/collection gesture never starts
  // the whole-catalog backfill. Big sets require an explicit second click.
  async function queueAnalysis() {
    if (!paths.length) {
      showToast(t('catalog.cullAssistNoTargets'), 'info');
      return;
    }
    if (paths.length > CULL_QUEUE_CONFIRM_THRESHOLD && !queueArmed) {
      queueArmed = true;
      return;
    }
    queueArmed = false;
    try {
      await librarySemanticStart(paths);
      showToast(t('catalog.cullAssistQueued'), 'info');
    } catch (err) {
      if (!String(err).includes('SEMANTIC_DISABLED')) {
        showToast(String(err), 'error');
        return;
      }
      showToast(t('catalog.cullAssistAnalysisOff'), 'warning', {
        persistent: true,
        action: t('catalog.catalogLinkJobs'),
        onaction: () => {
          onclose?.();
          openSettingsAt('background-jobs');
        },
      });
    }
  }

  async function applyRejects() {
    if (!rejects.length || applying) return;
    applying = true;
    try {
      const { saved } = await saveCullRatings(
        rejects.map((proposal) => ({ rawPath: proposal.path, rating: 1, label: null })),
      );
      showToast(
        countLabel('catalog.cullAssistAppliedOne', 'catalog.cullAssistAppliedMany', saved.length),
        'success',
      );
      bumpLibraryData({ folders: false });
      onclose?.();
    } catch (err) {
      showToast(String(err), 'error');
    } finally {
      applying = false;
    }
  }
</script>

<ModalShell
  open={Boolean(report)}
  overlayClass="cull-overlay"
  dialogClass="cull-dialog"
  label={t('catalog.cullAssistDialogTitle')}
  {onclose}
  closeOnBackdrop={!applying}
  closeOnEscape={!applying}
>
      <header>
        <span class="kicker">{t('catalog.cullAssistKicker')}</span>
        <h1>{t('catalog.cullAssistDialogTitle')}</h1>
        <span class="subtitle">
          {countLabel('catalog.cullAssistReadyOne', 'catalog.cullAssistReadyMany', rejects.length)}
        </span>
      </header>

      <div class="cull-body">
        {#if report.unscored > 0}
          <p class="cull-unscored">
            {countLabel(
              'catalog.cullAssistAnalyzeOne',
              'catalog.cullAssistAnalyzeMany',
              report.unscored,
            )}
            <Button variant="ghost" size="sm" onclick={queueAnalysis}>
              {queueArmed
                ? t('catalog.cullAssistQueueConfirm', { count: paths.length })
                : t('catalog.cullAssistAnalyze')}
            </Button>
          </p>
        {/if}
        {#if rejects.length}
          <ul>
            {#each rejects as proposal (proposal.path)}
              <li>
                <span class="cull-name">{fileName(proposal.path)}</span>
                <span class="cull-score">{proposal.reasons.map((reason) => t(`catalog.cullReason.${reason.code}`)).join(', ')}</span>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="cull-none">{t('catalog.cullAssistNoRejects')}</p>
        {/if}
      </div>

      <footer>
        <Button variant="ghost" disabled={applying} onclick={() => onclose?.()}>
          {t('catalog.cullAssistCancel')}
        </Button>
        <Button variant="primary" disabled={!rejects.length || applying} onclick={applyRejects}>
          {#if applying}<Spinner size="var(--space-md)" />{:else}
            {countLabel(
              'catalog.cullAssistApplyOne',
              'catalog.cullAssistApplyMany',
              rejects.length,
            )}
          {/if}
        </Button>
      </footer>
</ModalShell>

<style>
  :global(.cull-overlay) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 1);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.cull-dialog) {
    width: min(420px, 100%);
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    box-shadow: var(--modal-shadow);
    font-family: var(--mono);
  }

  header {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-sm) var(--space-md);
    border-bottom: 1px solid var(--border);
  }

  .kicker {
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  h1 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }

  .subtitle {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .cull-body {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-sm) var(--space-md);
  }

  .cull-unscored {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin: 0;
    color: var(--warning);
    font-size: var(--fs-xs);
  }

  .cull-body ul {
    max-height: calc(var(--space-xl) * 6);
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .cull-body li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-3xs) 0;
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
  }

  .cull-name {
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cull-score {
    flex: none;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .cull-none {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-md) var(--space-sm);
    border-top: 1px solid var(--border);
  }
</style>
