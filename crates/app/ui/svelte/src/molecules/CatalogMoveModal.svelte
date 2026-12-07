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
  import CatalogPlacementNote from './CatalogPlacementNote.svelte';
  import ModalShell from './ModalShell.svelte';
  import { t } from '../lib/settings-bridge.js';
  import { catalogFolder, restartApp, runMove } from '../lib/catalog-folder.svelte.js';

  let { lang } = $props();
  const tr = (key, params) => { void lang; return t(key, params); };

  const move = $derived(catalogFolder.move);
  const percent = $derived(move?.total ? Math.floor((move.done * 100) / move.total) : 0);
  // Once the store has stopped, the run ends in a restart, moved or not.
  const settled = $derived(Boolean(move && !move.running && !move.error));
</script>

<ModalShell
  open={Boolean(move)}
  overlayClass="catalog-move-overlay"
  dialogClass="catalog-move"
  labelledby="catalog-move-title"
  onclose={() => { if (settled) catalogFolder.move = null; }}
  closeOnBackdrop={settled}
  closeOnEscape={settled}
  usePortal
>
  <header>
    <p id="catalog-move-title">{tr('settings.catalogMove')}</p>
  </header>

  <div class="body" aria-live="polite">
    {#if move?.running}
      <div class="working">
        <Spinner size="1.2rem" label={tr('settings.catalogMoving', { percent })} />
        <span>{tr('settings.catalogMoving', { percent })}</span>
      </div>
    {:else if move?.error}
      <p class="error">{move.error}</p>
    {:else}
      <p class="lead">{tr('settings.catalogMoveTo', { path: move?.parent ?? '' })}</p>
      <p>{tr('settings.catalogMoveRestarts')}</p>
      <CatalogPlacementNote path={move?.parent ?? ''} {tr} />
    {/if}
  </div>

  {#if !move?.running}
    <footer>
      {#if move?.error}
        <Button variant="primary" onclick={restartApp}>{tr('settings.libraryRestartNow')}</Button>
      {:else}
        <Button variant="ghost" onclick={() => (catalogFolder.move = null)}>{tr('common.cancel')}</Button>
        <Button variant="primary" onclick={runMove}>{tr('settings.catalogMoveConfirm')}</Button>
      {/if}
    </footer>
  {/if}
</ModalShell>

<style>
  :global(.catalog-move-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.catalog-move) {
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
