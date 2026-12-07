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
  import { basename } from '../../shared/path.js';
  import { ICONS } from '../../icons.js';
  import CollectionIcon from '../atoms/CollectionIcon.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import ScrollStrip from './ScrollStrip.svelte';
  import { t } from '../lib/library-bridge.js';
  import { applyFacetFilter } from '../lib/library/library-filter.svelte.js';
  import { collectionTreeBrowse, ensureCollectionTree } from '../lib/library/library-browse.svelte.js';
  import { GRADING_COLORS } from '../lib/library/library-grading.js';

  // The places a search may have meant: a colour label, collections, folders
  // and keywords whose name holds the query. One line, each told by its glyph.
  let {
    query = '',
    collections = [],
    folders = [],
    keywords = [],
    colorLabel = null,
    compact = false,
  } = $props();

  const color = $derived(GRADING_COLORS.find((entry) => entry.value > 0 && entry.value === colorLabel));

  // Two collections of one name are told apart by the collection that holds
  // each, which the tree knows.
  const parents = $derived(
    new Map(collectionTreeBrowse.data.map((row) => [String(row.id), row.parent_id ? String(row.parent_id) : ''])),
  );
  const names = $derived(new Map(collectionTreeBrowse.data.map((row) => [String(row.id), row.name])));
  const repeated = $derived.by(() => {
    const seen = new Map();
    for (const collection of collections || []) seen.set(collection.name, (seen.get(collection.name) || 0) + 1);
    return new Set([...seen].filter(([, count]) => count > 1).map(([name]) => name));
  });
  $effect(() => {
    if (repeated.size) ensureCollectionTree();
  });

  const suggestions = $derived([
    ...(color
      ? [{
          key: `label:${color.value}`,
          kind: 'label',
          name: t(`statusbar.grade.colors.${color.name}`),
          token: color.token,
          facets: { color_label: color.value },
        }]
      : []),
    ...(collections || []).map((collection) => ({
      key: `collection:${collection.id}`,
      kind: 'collection',
      name: collection.name,
      within: repeated.has(collection.name) ? names.get(parents.get(String(collection.id)) || '') || '' : '',
      count: collection.count,
      facets: { collection_id: collection.id },
    })),
    ...(folders || []).map((folder) => ({
      key: `folder:${folder.dir}`,
      kind: 'folder',
      name: pathTail(folder.dir),
      count: folder.count,
      facets: { folder: folder.dir },
    })),
    ...(keywords || []).map((keyword) => ({
      key: `keyword:${keyword.name}`,
      kind: 'keyword',
      name: keyword.name,
      count: keyword.count,
      facets: { keyword: keyword.name },
    })),
  ]);

  const KIND_LABELS = {
    label: 'catalog.filtersColor',
    collection: 'catalog.searchSuggestionCollection',
    folder: 'catalog.searchSuggestionFolder',
    keyword: 'catalog.searchSuggestionKeyword',
  };

  function pathTail(path) {
    return basename(path);
  }
</script>

{#if suggestions.length}
  <nav class="lib-jump" class:compact aria-label={t('catalog.searchSuggestions')}>
    <span class="lib-jump-kind">{t('catalog.searchSuggestions')}</span>
    {#key query}
      <ScrollStrip previousLabel={t('workbench.exportPrevious')} nextLabel={t('workbench.exportNext')}>
        {#each suggestions as suggestion (suggestion.key)}
          <button
            type="button"
            class="lib-jump-hit"
            title={`${t(KIND_LABELS[suggestion.kind])}, ${suggestion.within ? `${suggestion.within} / ` : ''}${suggestion.name}`}
            onclick={() => applyFacetFilter(suggestion.facets, suggestion.name)}
          >
            <span class="lib-jump-glyph" aria-hidden="true">
              {#if suggestion.kind === 'label'}
                <span class="lib-jump-swatch" style:background={suggestion.token}></span>
              {:else if suggestion.kind === 'collection'}
                <CollectionIcon size={12} />
              {:else if suggestion.kind === 'folder'}
                <FolderIcon size={12} />
              {:else}
                {@html ICONS.tag(12)}
              {/if}
            </span>
            {#if suggestion.within}<span class="lib-jump-within">{suggestion.within} /</span>{/if}
            <span class="lib-jump-name">{suggestion.name}</span>
            {#if suggestion.count != null}<span class="lib-jump-count">{suggestion.count}</span>{/if}
          </button>
        {/each}
      </ScrollStrip>
    {/key}
  </nav>
{/if}

<style>
  .lib-jump {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    width: min(100%, 64rem);
    pointer-events: auto;
  }

  .lib-jump.compact {
    width: min(100%, 52rem);
  }

  .lib-jump-kind {
    flex: none;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  /* A name keeps the case it was given. */
  .lib-jump-hit {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    max-width: 22rem;
    min-height: var(--space-lg);
    padding: 0 var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: transparent;
    color: var(--text);
    font: 500 var(--fs-xs) / 1.1 var(--mono);
    text-transform: none;
    white-space: nowrap;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }

  .lib-jump-hit:hover {
    border-color: var(--border-light);
    background: var(--bg-elevated);
    color: var(--text-bright);
  }

  .lib-jump-hit:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .lib-jump-glyph {
    display: inline-flex;
    flex: none;
    color: var(--text-muted);
  }

  .lib-jump-swatch {
    display: block;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
  }

  .lib-jump-within {
    flex: none;
    max-width: 8rem;
    overflow: hidden;
    color: var(--text-muted);
    text-overflow: ellipsis;
  }

  .lib-jump-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .lib-jump-count {
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }
</style>
