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
  import { t, libraryCollectionTree, libraryCollectionCreate } from '../lib/library-bridge.js';

  let { onpick, onclose, title = '', excludedId = null } = $props();

  let rows = $state([]);
  let newName = $state('');
  let error = $state('');

  function flatten(nodes, byParent, depth, out) {
    for (const node of nodes) {
      out.push({ ...node, depth });
      flatten(byParent.get(node.id) || [], byParent, depth + 1, out);
    }
  }

  $effect(() => {
    libraryCollectionTree()
      .then((all) => {
        const byParent = new Map();
        const roots = [];
        // A smart collection takes no photos by hand: its query picks them.
        for (const row of (all || []).filter((entry) => entry.kind !== 'smart')) {
          if (row.parent_id) {
            if (!byParent.has(row.parent_id)) byParent.set(row.parent_id, []);
            byParent.get(row.parent_id).push(row);
          } else {
            roots.push(row);
          }
        }
        const sort = (list) => list.sort((a, b) => a.name.localeCompare(b.name));
        sort(roots);
        for (const list of byParent.values()) sort(list);
        const out = [];
        flatten(roots, byParent, 0, out);
        rows = out;
      })
      .catch((failure) => (error = String(failure)));
  });

  async function createAndPick(event) {
    event.preventDefault();
    const name = newName.trim();
    if (!name) return;
    error = '';
    try {
      const id = await libraryCollectionCreate(name);
      onpick?.(id, name);
    } catch (failure) {
      error = String(failure);
    }
  }
</script>

<div class="picker" role="dialog" aria-label={title || t('catalog.collectionsAddTo')}>
  <strong class="picker-title">{title || t('catalog.collectionsAddTo')}</strong>
  <form class="picker-create" onsubmit={createAndPick}>
    <input
      class="picker-input"
      type="text"
      bind:value={newName}
      placeholder={t('catalog.collectionsNamePlaceholder')}
    />
    <button type="submit" class="picker-action">{t('catalog.collectionsNew')}</button>
  </form>
  <div class="picker-list">
    {#if !rows.length}
      <p class="picker-empty">{t('catalog.collectionsPickerEmpty')}</p>
    {/if}
    {#each rows as row (row.id)}
      <button
        type="button"
        class="picker-row"
        disabled={row.id === excludedId}
        style:padding-left={`calc(var(--space-xs) + ${row.depth} * var(--space-sm))`}
        onclick={() => onpick?.(row.id, row.name)}
      >
        <span class="picker-name">{row.name}</span>
        {#if row.origin === 'lrcat'}
          <span class="picker-badge">{t('catalog.collectionsLrBadge')}</span>
        {/if}
      </button>
    {/each}
  </div>
  {#if error}
    <p class="picker-error">{error}</p>
  {/if}
  <div class="picker-footer">
    <CloseButton label={t('common.close')} onclick={onclose} />
  </div>
</div>

<style>
  .picker {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    width: calc(var(--space-xl) * 8);
    max-height: calc(var(--space-xl) * 10);
    padding: var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  .picker-create {
    display: flex;
    gap: var(--space-3xs);
  }

  .picker-title {
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .picker-input {
    flex: 1;
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .picker-action {
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    cursor: pointer;
  }

  .picker-action:hover {
    color: var(--text);
    border-color: var(--primary);
  }

  .picker-list {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
  }

  .picker-footer {
    display: flex;
    justify-content: flex-end;
  }

  .picker-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
  }

  .picker-row:hover:enabled {
    background: var(--bg-subtle);
  }

  .picker-row:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .picker-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .picker-badge {
    flex: none;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
  }

  .picker-empty,
  .picker-error {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .picker-error {
    color: var(--error);
  }
</style>
