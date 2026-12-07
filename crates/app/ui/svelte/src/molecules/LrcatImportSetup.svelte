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
  import { t } from '../lib/library-bridge.js';

  // The scope of one .lrcat import: where it lands, which folders and
  // collections, the develop history. `stage`: the import step running
  // (read, map, insert, history, done).
  let { manifest = null, busy = false, stage = null, error = '', oncancel, onimport } = $props();
  let allPhotos = $state(true);
  let folderIds = $state([]);
  let collectionIds = $state([]);
  let includeHistory = $state(false);
  let confirmLargeHistory = $state(false);
  let asWorkspace = $state(false);

  $effect(() => {
    void manifest;
    asWorkspace = false;
    allPhotos = true;
    folderIds = [];
    collectionIds = [];
    includeHistory = false;
    confirmLargeHistory = false;
  });

  function toggle(values, value, checked) {
    return checked ? [...values, value] : values.filter((item) => item !== value);
  }

  function depth(node, nodes) {
    const byId = new Map(nodes.map((item) => [String(item.id), item]));
    let parent = node.parentId;
    let value = 0;
    const seen = new Set();
    while (parent !== null && parent !== undefined && !seen.has(String(parent))) {
      seen.add(String(parent));
      value += 1;
      parent = byId.get(String(parent))?.parentId;
    }
    return value;
  }

  function submit() {
    onimport?.({
      scope: {
        folderIds: allPhotos ? [] : folderIds,
        collectionIds: allPhotos ? [] : collectionIds,
      },
      includeHistory,
      confirmLargeHistory,
      asWorkspace,
    });
  }
</script>

<div class="lr-import-setup">
  <div class="place" role="radiogroup" aria-label={t('catalog.workspaceSwitch')}>
    <label class="all-row">
      <input type="radio" name="lr-import-place" disabled={busy} checked={!asWorkspace} onchange={() => (asWorkspace = false)} />
      <span>{t('catalog.lrImportIntoCatalog')}</span>
    </label>
    <label class="all-row">
      <input type="radio" name="lr-import-place" disabled={busy} checked={asWorkspace} onchange={() => (asWorkspace = true)} />
      <span>{t('catalog.lrImportAsWorkspace', { name: manifest?.label || '' })}</span>
    </label>
  </div>

  <label class="all-row">
    <input type="checkbox" disabled={busy} bind:checked={allPhotos} />
    <span>{t('catalog.lrImportAll', { count: manifest?.totalPhotos || 0 })}</span>
  </label>

  {#if !allPhotos}
    <div class="scope-grid">
      <section>
        <h3>{t('catalog.lrImportFolders')}</h3>
        <div class="tree">
          {#each manifest?.folders || [] as folder (folder.id)}
            <label style:padding-left={`${depth(folder, manifest.folders) * 14}px`}>
              <input
                type="checkbox"
                disabled={busy}
                checked={folderIds.includes(folder.id)}
                onchange={(event) =>
                  (folderIds = toggle(folderIds, folder.id, event.currentTarget.checked))}
              />
              <span>{folder.name}</span><b>{folder.photoCount}</b>
            </label>
          {/each}
        </div>
      </section>
      <section>
        <h3>{t('catalog.lrImportCollections')}</h3>
        <div class="tree">
          {#each manifest?.collections || [] as collection (collection.id)}
            <label style:padding-left={`${depth(collection, manifest.collections) * 14}px`}>
              <input
                type="checkbox"
                disabled={busy}
                checked={collectionIds.includes(collection.id)}
                onchange={(event) =>
                  (collectionIds = toggle(
                    collectionIds,
                    collection.id,
                    event.currentTarget.checked,
                  ))}
              />
              <span>{collection.name}</span><b>{collection.photoCount}</b>
            </label>
          {/each}
        </div>
      </section>
    </div>
    <p class="union">{t('catalog.lrImportUnion')}</p>
  {/if}

  {#if manifest?.history?.available}
    <div class="history-options">
      <label>
        <input type="checkbox" disabled={busy} bind:checked={includeHistory} />
        <span>{t('catalog.lrImportHistory', {
          steps: manifest.history.steps,
          mb: Math.ceil(manifest.history.storedBytes / 1048576),
        })}</span>
      </label>
      {#if includeHistory && manifest.history.requiresConfirmation}
        <label class="history-confirm">
          <input type="checkbox" disabled={busy} bind:checked={confirmLargeHistory} />
          <span>{t('catalog.lrImportHistoryConfirm')}</span>
        </label>
      {/if}
    </div>
  {/if}

  <footer>
    {#if error}
      <span class="stage failed" role="alert">{t('catalog.importFailed', { error })}</span>
    {:else if busy && stage}
      <span class="stage" role="status">
        <Spinner size="var(--space-md)" label={t(`catalog.lrImportStage_${stage}`)} />
        {t(`catalog.lrImportStage_${stage}`)}
      </span>
    {/if}
    <Button variant="ghost" disabled={busy} onclick={oncancel}>{t('common.cancel')}</Button>
    <Button
      disabled={busy ||
        (!allPhotos && !folderIds.length && !collectionIds.length) ||
        (includeHistory && manifest?.history?.requiresConfirmation && !confirmLargeHistory)}
      onclick={submit}
    >{busy ? t('catalog.lrImportStarting') : t('catalog.lrImportStart')}</Button>
  </footer>
</div>

<style>
  .lr-import-setup {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    min-height: 0;
  }

  footer,
  .all-row,
  .tree label {
    display: flex;
    align-items: center;
  }

  footer {
    justify-content: flex-end;
    gap: var(--space-sm);
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  h3,
  .union {
    margin: 0;
  }

  h3 {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .all-row {
    gap: var(--space-xs);
    color: var(--text);
  }

  .place {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs) var(--space-lg);
  }

  .history-options {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .history-options label {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .history-options .history-confirm {
    color: var(--warning);
  }

  .scope-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-md);
    min-height: 0;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    min-height: 0;
  }

  .tree {
    min-height: 12rem;
    max-height: 48vh;
    overflow: auto;
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .tree label {
    gap: var(--space-2xs);
    min-height: 1.8rem;
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .tree label span {
    flex: 1;
  }

  .tree label b {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
  }

  .union {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .stage {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    margin-right: auto;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .stage.failed {
    color: var(--danger);
  }

  @media (max-width: 44rem) {
    .scope-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
