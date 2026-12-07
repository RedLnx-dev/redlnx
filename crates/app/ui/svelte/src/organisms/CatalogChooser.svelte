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
  import ModalShell from '../molecules/ModalShell.svelte';
  import CatalogMoveModal from '../molecules/CatalogMoveModal.svelte';
  import CatalogNewDialog from '../molecules/CatalogNewDialog.svelte';
  import LibraryWorkspaceTransferModal from '../molecules/LibraryWorkspaceTransferModal.svelte';
  import { invoke, t } from '../lib/settings-bridge.js';
  import {
    adoptPendingWorkspace,
    catalogFolder,
    loadCatalogStatus,
    openCatalog,
  } from '../lib/catalog-folder.svelte.js';

  let { lang } = $props();
  const tr = (key, params) => { void lang; return t(key, params); };

  // A catalog made from a workspace takes it in here, at its first open.
  let adopting = $state(null);

  onMount(() => {
    // Set before any status arrives, so the chooser never opens over it.
    if (document.getElementById('onboarding-svelte-root')) {
      catalogFolder.onboarding = true;
      invoke('user_profile_status')
        .then((status) => { if (!status?.needed) catalogFolder.onboarding = false; })
        .catch(() => (catalogFolder.onboarding = false));
    }
    loadCatalogStatus()
      .then(async (status) => {
        if (!status?.path || !(await invoke('catalog_pending_workspace'))) return;
        adopting = {
          kicker: tr('catalog.workspaceImport'),
          working: tr('catalog.workspaceImporting'),
          run: async () => {
            const adopted = await adoptPendingWorkspace();
            return {
              lines: [
                tr('catalog.workspaceImported', { name: adopted?.name ?? '' }),
                adopted?.added ? tr('wizard.photosAdded', { count: adopted.added }) : '',
              ].filter(Boolean),
            };
          },
        };
      })
      .catch((error) => console.error('Catalog status unavailable', error));
  });

  // Nothing in the app works without a catalog: once the onboarding is closed
  // this stays until one is opened or made, both of which restart the app on it.
  const none = $derived(
    Boolean(catalogFolder.status && !catalogFolder.status.path) && !catalogFolder.onboarding,
  );
  const missing = $derived(catalogFolder.status?.missing ?? '');
</script>

<ModalShell
  open={none && !catalogFolder.creating}
  overlayClass="catalog-chooser-overlay"
  dialogClass="catalog-chooser"
  labelledby="catalog-chooser-title"
  onclose={() => {}}
  closeOnBackdrop={false}
  closeOnEscape={false}
  usePortal
>
  <div class="body">
    <h2 id="catalog-chooser-title">
      {tr(missing ? 'settings.catalogNotFound' : 'settings.catalogChoose')}
    </h2>
    {#if missing}<p class="path">{missing}</p>{/if}
  </div>
  <footer>
    <Button variant="secondary" onclick={openCatalog}>{tr('settings.catalogOpen')}</Button>
    <Button variant="primary" onclick={() => (catalogFolder.creating = true)}>{tr('settings.catalogNew')}</Button>
  </footer>
</ModalShell>

<CatalogNewDialog {lang} />
<CatalogMoveModal {lang} />
<LibraryWorkspaceTransferModal task={adopting} onclose={() => (adopting = null)} />

<style>
  :global(.catalog-chooser-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.catalog-chooser) {
    width: min(calc(var(--space-xl) * 14), calc(100vw - var(--space-xl)));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-sm);
    padding: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-md) var(--space-sm);
  }

  h2 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
    font-weight: 600;
  }

  .path {
    margin: 0;
    overflow-wrap: anywhere;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.4 var(--mono);
  }

</style>
