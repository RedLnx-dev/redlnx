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
  import CloseButton from '../atoms/CloseButton.svelte';
  import HoldButton from '../atoms/HoldButton.svelte';
  import ModalShell from './ModalShell.svelte';
  import { t } from '../lib/library-bridge.js';
  import { deleteWorkspace } from '../lib/library/library-workspace.svelte.js';

  // Deleting a workspace drops only the workspace: its folders, collections
  // and photos stay in the catalog. Still held to confirm, as a photo delete.
  let { workspace = null, onclose } = $props();

  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!workspace) return;
    busy = false;
    error = '';
  });

  async function remove() {
    if (busy || !workspace) return;
    busy = true;
    error = '';
    try {
      await deleteWorkspace(workspace.id);
      onclose?.();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }
</script>

<ModalShell
  open={Boolean(workspace)}
  overlayClass="workspace-delete-overlay"
  dialogClass="workspace-delete"
  labelledby="workspace-delete-title"
  {onclose}
  closeOnBackdrop={!busy}
  closeOnEscape={!busy}
  usePortal
>
  <header>
    <p id="workspace-delete-title">{t('catalog.workspaceDelete')}</p>
    <CloseButton label={t('common.close')} disabled={busy} onclick={onclose} />
  </header>

  <div class="body">
    <p class="name">{workspace?.name ?? ''}</p>
    <p>{t('catalog.workspaceDeleteKeeps')}</p>
    {#if error}<p class="error">{error}</p>{/if}
  </div>

  <footer>
    <Button variant="ghost" disabled={busy} onclick={onclose}>{t('common.cancel')}</Button>
    <HoldButton disabled={busy} onconfirm={remove}>
      {busy ? t('common.working') : t('catalog.workspaceDelete')}
    </HoldButton>
  </footer>
</ModalShell>

<style>
  :global(.workspace-delete-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.workspace-delete) {
    width: min(calc(var(--space-xl) * 14), calc(100vw - var(--space-xl)));
    border: 1px solid var(--error);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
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
    color: var(--error);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .name {
    overflow-wrap: anywhere;
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.4 var(--mono);
  }

  .error {
    color: var(--error);
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }
</style>
