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
  import { parentDir } from '../../shared/path.js';
  import { folderAccessMessage } from '../lib/folder-access.js';
  import { onMount } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import EditDialog from './EditDialog.svelte';
  import ImportSourceNode from './ImportSourceNode.svelte';
  import { importCreateFolder, importRenameFolder, t } from '../lib/library-bridge.js';
  import { importFolderMenu } from '../lib/context-menu-rows.js';
  import {
    expandNode,
    importBrowse,
    loadRoots,
    refreshNode,
    rootEntries,
    rootsLoading,
  } from '../lib/library/import-browse.svelte.js';

  let {
    sourceLabel = '',
    sourceCapacity = '',
    deviceId = '',
    selectedPath = '',
    onfolder,
    onbrowse,
    onsuppress,
  } = $props();

  const roots = $derived(rootEntries());
  const loading = $derived(rootsLoading());

  let editor = $state(null);
  let editorError = $state('');
  let editorBusy = $state(false);

  const editorTitle = $derived(
    editor?.mode === 'rename' ? t('catalog.importRenameFolder') : t('catalog.importNewFolder'),
  );

  function startEditor(mode, entry) {
    editorError = '';
    editor = { mode, entry, value: mode === 'rename' ? entry.name : '' };
  }

  function folderRows(entry) {
    return importFolderMenu({
      newFolder: () => startEditor('create', entry),
      rename: entry.kind === 'folder' ? () => startEditor('rename', entry) : null,
    });
  }

  async function submitEditor(event) {
    event?.preventDefault();
    const name = editor?.value.trim();
    if (!name || editorBusy) return;
    editorBusy = true;
    editorError = '';
    try {
      if (editor.mode === 'rename') {
        const renamed = await importRenameFolder(editor.entry.path, name);
        await refreshNode(parentDir(editor.entry.path));
        if (selectedPath === editor.entry.path) onfolder?.(renamed);
      } else {
        await importCreateFolder(editor.entry.path, name);
        await expandNode(editor.entry.path);
      }
      editor = null;
    } catch (failure) {
      editorError = folderAccessMessage(failure);
    } finally {
      editorBusy = false;
    }
  }

  onMount(() => {
    void loadRoots();
  });
</script>

<section class="import-source">
  <header>
    <span>{t('catalog.importSource')}</span>
  </header>
  {#if sourceLabel}
    <p class="import-source-active" title={sourceLabel}>{sourceLabel}</p>
  {/if}
  {#if sourceCapacity}<p class="import-source-capacity">{sourceCapacity}</p>{/if}
  <div class="import-source-list rail">
    {#if loading && !roots.length}
      <span class="import-source-loading"><Spinner size="var(--fs-lg)" label={t('catalog.importSource')} /></span>
    {:else if roots.length}
      {#each roots as root (root.path)}
        <ImportSourceNode entry={root} {selectedPath} onselect={onfolder} contextRows={folderRows} />
      {/each}
    {:else}
      <p class="import-source-empty">{importBrowse.error || t('catalog.importNoSources')}</p>
    {/if}
  </div>
  {#if deviceId}
    <div class="import-source-device">
      <Button variant="ghost" size="sm" onclick={onsuppress}>
        {t('catalog.mediaDoNotShowAgain')}
      </Button>
    </div>
  {/if}
</section>

{#if editor}
  <EditDialog
    open={true}
    compact
    title={editorTitle}
    kicker={editor.entry.name}
    onclose={() => (editor = null)}
  >
    <form onsubmit={submitEditor}>
      <Input
        bind:value={editor.value}
        placeholder={t('catalog.importFolderNamePlaceholder')}
        autofocus
      />
    </form>
    {#if editorError}<p class="import-source-error">{editorError}</p>{/if}
    {#snippet footer()}
      <Button variant="primary" size="sm" disabled={editorBusy} onclick={submitEditor}>
        {t('catalog.collectionsSave')}
      </Button>
    {/snippet}
  </EditDialog>
{/if}

<style>
  .import-source {
    display: flex;
    min-width: 0;
    min-height: 0;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-subtle);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-xs);
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    font: 700 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .import-source-active,
  .import-source-capacity {
    margin: 0;
    overflow: hidden;
    padding: var(--space-2xs) var(--space-xs);
    border-bottom: 1px solid var(--border);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .import-source-active {
    color: var(--text-bright);
  }

  .import-source-capacity {
    font-variant-numeric: tabular-nums;
  }

  .import-source-list {
    display: flex;
    min-height: 0;
    flex: 1;
    flex-direction: column;
    overflow: auto;
    padding: var(--space-2xs);
  }

  .import-source-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-md);
  }

  .import-source-empty {
    margin: 0;
    padding: var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .import-source-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }

  .import-source-device {
    padding: var(--space-2xs);
    border-top: 1px solid var(--border);
  }
</style>
