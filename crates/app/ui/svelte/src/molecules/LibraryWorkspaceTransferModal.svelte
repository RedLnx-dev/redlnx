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
  import Spinner from '../atoms/Spinner.svelte';
  import ModalShell from './ModalShell.svelte';
  import { revealPath, showToast, t } from '../lib/library-bridge.js';

  // A workspace export or import, shown while it runs and with its outcome.
  // `task`: { kicker, working, run } where `run` resolves to
  // { lines: [text], reveal?: path }.
  let { task = null, onclose } = $props();

  // Too quick to read as done otherwise: the spinner holds at least this long.
  const MIN_WORKING_MS = 3000;

  let status = $state('working');
  let outcome = $state(null);
  let error = $state('');
  let run = 0;

  $effect(() => {
    if (!task) return;
    const current = ++run;
    status = 'working';
    outcome = null;
    error = '';
    const floor = new Promise((resolve) => setTimeout(resolve, MIN_WORKING_MS));
    Promise.all([task.run(), floor])
      .then(([result]) => {
        if (current !== run) return;
        outcome = result;
        status = 'done';
      })
      .catch((failure) => {
        if (current !== run) return;
        error = String(failure);
        status = 'error';
      });
  });

  function reveal() {
    revealPath(outcome.reveal).catch((failure) => showToast(String(failure), 'error'));
  }
</script>

<ModalShell
  open={Boolean(task)}
  overlayClass="workspace-transfer-overlay"
  dialogClass="workspace-transfer"
  labelledby="workspace-transfer-title"
  {onclose}
  closeOnBackdrop={status !== 'working'}
  closeOnEscape={status !== 'working'}
  usePortal
>
  <header>
    <p id="workspace-transfer-title">{task?.kicker ?? ''}</p>
  </header>

  <div class="body" aria-live="polite">
    {#if status === 'working'}
      <div class="working">
        <Spinner size="1.2rem" label={task?.working ?? ''} />
        <span>{task?.working ?? ''}</span>
      </div>
    {:else if status === 'done'}
      {#each outcome?.lines ?? [] as line, index (index)}
        <p class:lead={index === 0}>{line}</p>
      {/each}
    {:else}
      <p class="error">{error}</p>
    {/if}
  </div>

  {#if status !== 'working'}
    <footer>
      {#if status === 'done' && outcome?.reveal}
        <Button variant="ghost" onclick={reveal}>{t('catalog.folderReveal')}</Button>
      {/if}
      <Button variant="primary" onclick={onclose}>{t('common.close')}</Button>
    </footer>
  {/if}
</ModalShell>

<style>
  :global(.workspace-transfer-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.workspace-transfer) {
    width: min(calc(var(--space-xl) * 14), calc(100vw - var(--space-xl)));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-sm);
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  header p,
  .body p {
    margin: 0;
  }

  header p {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    min-height: calc(var(--space-xl) * 2);
    justify-content: center;
    padding: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .working {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    color: var(--text);
  }

  .lead {
    color: var(--text-bright);
  }

  .error {
    color: var(--error);
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }
</style>
