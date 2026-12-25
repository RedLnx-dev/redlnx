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
  import CloseButton from '../atoms/CloseButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import ModalShell from './ModalShell.svelte';
  import LrcatImportSetup from './LrcatImportSetup.svelte';
  import { t } from '../lib/library-bridge.js';

  let { open, manifest = null, readingLabel = '', busy = false, stage = null, error = '', onclose, onimport } = $props();
</script>

<ModalShell
  {open}
  overlayClass="lr-import-overlay"
  dialogClass="lr-import-dialog"
  labelledby="lr-import-title"
  {onclose}
  closeOnBackdrop={false}
  usePortal
>
  <header>
    <h2 id="lr-import-title">{manifest?.label || readingLabel || t('catalog.lrImportKicker')}</h2>
    <CloseButton label={t('common.close')} onclick={onclose} />
  </header>
  {#if manifest}
    <LrcatImportSetup {manifest} {busy} {stage} {error} oncancel={onclose} {onimport} />
  {:else}
    <div class="lr-import-reading">
      <Spinner size="var(--space-md)" label={t('catalog.lrImportStage_read')} />
      <span>{t('catalog.lrImportStage_read')}</span>
    </div>
  {/if}
</ModalShell>

<style>
  .lr-import-reading {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-md) 0;
    color: var(--text-muted);
    font: 500 var(--fs-sm) / 1.4 var(--mono);
  }

  :global(.lr-import-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.lr-import-dialog) {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    width: min(58rem, 94vw);
    max-height: 88vh;
    padding: var(--space-lg);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  h2 {
    margin: 0;
  }
</style>
