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
  import { folderAccessMessage } from '../lib/folder-access.js';
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import EditDialog from './EditDialog.svelte';
  import { importCreateFolder, showToast, t } from '../lib/library-bridge.js';
  import { insertCreatedFolder } from '../lib/library/library-browse.svelte.js';

  let { parent = null, onclose, oncreated } = $props();

  let value = $state('');
  let busy = $state(false);
  let error = $state('');

  const open = $derived(Boolean(parent));
  const label = $derived(String(parent || '').split(/[\\/]/).filter(Boolean).at(-1) ?? '');

  $effect(() => {
    if (!parent) return;
    value = '';
    error = '';
  });

  function close() {
    if (busy) return;
    onclose?.();
  }

  async function submit(event) {
    event?.preventDefault();
    const name = value.trim();
    if (!name || busy) return;
    busy = true;
    error = '';
    try {
      const path = await importCreateFolder(parent, name);
      insertCreatedFolder(path);
      oncreated?.(path);
      showToast(t('catalog.folderCreateDone', { name }), 'success');
      onclose?.();
    } catch (failure) {
      error = folderAccessMessage(failure);
    } finally {
      busy = false;
    }
  }
</script>

<EditDialog {open} compact title={t('catalog.importNewFolder')} kicker={label} onclose={close}>
  <form onsubmit={submit}>
    <Input bind:value placeholder={t('catalog.importFolderNamePlaceholder')} autofocus />
  </form>
  {#if error}<p class="folder-create-error">{error}</p>{/if}
  {#snippet footer()}
    <Button variant="primary" size="sm" disabled={busy} onclick={submit}>
      {t('catalog.collectionsSave')}
    </Button>
  {/snippet}
</EditDialog>

<style>
  .folder-create-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }
</style>
