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
  import Input from '../atoms/Input.svelte';
  import CatalogPlacementNote from './CatalogPlacementNote.svelte';
  import EditDialog from './EditDialog.svelte';
  import { t } from '../lib/settings-bridge.js';
  import { catalogFolder, createCatalog, pickFolder } from '../lib/catalog-folder.svelte.js';

  let { lang } = $props();
  const tr = (key, params) => { void lang; return t(key, params); };

  let name = $state('');
  let parent = $state('');
  let busy = $state(false);
  let error = $state('');

  $effect(() => {
    if (!catalogFolder.creating) return;
    name = catalogFolder.fromWorkspace?.name ?? '';
    parent = catalogFolder.status?.defaultParent ?? '';
    busy = false;
    error = '';
  });

  function cancel() {
    catalogFolder.creating = false;
    catalogFolder.fromWorkspace = null;
  }

  async function chooseParent() {
    const picked = await pickFolder(parent || null);
    if (picked) parent = picked;
  }

  // The app restarts on the new catalog; only a refusal comes back.
  async function create() {
    if (busy || !name.trim() || !parent) return;
    busy = true;
    error = '';
    try {
      await createCatalog(parent, name.trim());
    } catch (failure) {
      error = String(failure);
      busy = false;
    }
  }
</script>

<EditDialog
  open={catalogFolder.creating}
  title={catalogFolder.fromWorkspace ? tr('catalog.workspaceToCatalog') : tr('settings.catalogNew')}
  compact
  onclose={() => { if (!busy) cancel(); }}
>
  <Input label={tr('settings.catalogName')} bind:value={name} disabled={busy} />
  <div class="place">
    <span class="label">{tr('settings.catalogLocation')}</span>
    <span class="path">{parent}</span>
    <Button variant="ghost" size="sm" disabled={busy} onclick={chooseParent}>{tr('settings.catalogChooseLocation')}</Button>
  </div>
  <CatalogPlacementNote path={parent} {tr} />
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <Button variant="ghost" disabled={busy} onclick={cancel}>{tr('common.cancel')}</Button>
    <Button variant="primary" disabled={busy || !name.trim() || !parent} onclick={create}>
      {busy ? tr('common.working') : tr('settings.catalogCreate')}
    </Button>
  {/snippet}
</EditDialog>

<style>
  .place {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    margin-top: var(--space-sm);
  }

  .label {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .path {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--text);
    font: var(--fs-sm) / 1.4 var(--mono);
  }

  .error {
    margin: var(--space-sm) 0 0;
    color: var(--error);
    font-size: var(--fs-sm);
  }
</style>
