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
  import ModalShell from './ModalShell.svelte';
  import {
    CLOSE_BLOCKED_EVENT,
    CLOSE_RESOLVED_EVENT,
    discardDevelopChangesAndClose,
    retryDevelopCloseFlush,
  } from '../../features/manual-edit/close-guard.js';
  import { t } from '../lib/i18n.js';

  let failure = $state('');
  let busy = $state(false);

  $effect(() => {
    const blocked = (event) => {
      failure = String(event.detail?.error || '');
      busy = false;
    };
    const resolved = () => {
      failure = '';
      busy = false;
    };
    window.addEventListener(CLOSE_BLOCKED_EVENT, blocked);
    window.addEventListener(CLOSE_RESOLVED_EVENT, resolved);
    return () => {
      window.removeEventListener(CLOSE_BLOCKED_EVENT, blocked);
      window.removeEventListener(CLOSE_RESOLVED_EVENT, resolved);
    };
  });

  function retry() {
    busy = true;
    void retryDevelopCloseFlush();
  }

  function discard() {
    busy = true;
    void discardDevelopChangesAndClose();
  }
</script>

<ModalShell
  open={Boolean(failure)}
  overlayClass="develop-close-guard-overlay"
  dialogClass="develop-close-guard"
  labelledby="develop-close-guard-title"
  closeOnBackdrop={false}
  closeOnEscape={false}
  usePortal
>
  <h2 id="develop-close-guard-title">{t('manualEdit.autosave.closeFailedTitle')}</h2>
  <p>{t('manualEdit.autosave.closeFailedMessage', { error: failure })}</p>
  <footer>
    <Button variant="danger" disabled={busy} onclick={discard}>
      {t('manualEdit.autosave.closeAnyway')}
    </Button>
    <Button variant="primary" disabled={busy} onclick={retry}>
      {t('manualEdit.autosave.closeRetry')}
    </Button>
  </footer>
</ModalShell>

<style>
  :global(.develop-close-guard-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    background: var(--modal-scrim);
  }

  :global(.develop-close-guard) {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    width: min(32rem, 90vw);
    padding: var(--space-md);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  h2 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-md) / 1.2 var(--mono);
  }

  p {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.5 var(--mono);
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2xs);
  }
</style>
