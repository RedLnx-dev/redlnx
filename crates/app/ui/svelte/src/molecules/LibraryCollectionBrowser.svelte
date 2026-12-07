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
  import { untrack } from 'svelte';
  import { coreStore } from '../lib/store-bridge.js';
  // Portions adapted from immich-app/immich (AGPL-3.0)
  import AutoCullBar from './AutoCullBar.svelte';
  import LibraryBreadcrumb from './LibraryBreadcrumb.svelte';
  import { collectionColorToken } from '../lib/collection-style.js';
  import GalleryCard from './GalleryCard.svelte';
  import LibraryBrowserCardGrid from './LibraryBrowserCardGrid.svelte';
  import LibraryPhotoBrowser from './LibraryPhotoBrowser.svelte';
  import LibrarySearchBar from './LibrarySearchBar.svelte';
  import LibraryStatusNote from './LibraryStatusNote.svelte';
  import Modal from './Modal.svelte';
  import ModalShell from './ModalShell.svelte';
  import Input from '../atoms/Input.svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import {
    t,
    libraryThumbnail,
    libraryThumbnailUrl,
    librarySearch,
    libraryCollectionRename,
    libraryCollectionDelete,
    libraryCollectionSetCover,
    libraryCollectionSetStyle,
    libraryTrainIncludeSet,
  } from '../lib/library-bridge.js';
  import {
    libraryFilter,
    resetLibraryQuery,
    bumpLibraryData,
  } from '../lib/library/library-filter.svelte.js';
  import {
    libraryBrowser,
    setBrowserLocation,
    setBrowserRoot,
  } from '../lib/library/library-browser.svelte.js';
  import {
    collectionBrowse,
    collectionTreeBrowse,
    ensureCollectionTree,
    ensureCollections,
  } from '../lib/library/library-browse.svelte.js';
  import { browseCardQuery, sortBrowseSecondary } from '../lib/library/browse-filter.js';
  import {
    ensureCollectionCover,
    invalidateScopeCover,
    pinScopeCover,
    scopeCoverUrl,
    scopeStrip,
  } from '../lib/library/scope-cover.svelte.js';
  import { scopeAssets, sendToBatch } from '../lib/library/scope-actions.js';
  import { cullAssist } from '../lib/library/cull-assist.svelte.js';
  import { startCollectionDrag } from '../lib/library/library-dnd.svelte.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { queueScope } from '../lib/library/map-placement.svelte.js';
  import { editSmartRules } from '../lib/library/smart-rules-edit.svelte.js';
  import { setTarget, targetCollectionId } from '../lib/library/library-workspace.svelte.js';

  let editor = $state(null);
  let confirmDelete = $state(null);
  let coverPicker = $state(null);
  let actionError = $state('');
  let { onautoCull } = $props();

  const cards = $derived(collectionBrowse.data);
  const hierarchy = $derived.by(() => {
    const index = new Map(cards.map((card) => [card.id, card]));
    const children = new Map();
    for (const card of cards) {
      const parent = card.parent_id || null;
      if (!children.has(parent)) children.set(parent, []);
      children.get(parent).push(card);
    }
    return { index, children };
  });
  // "1 items" read wrong: one is one.
  // Inside "2012" every child named "2012 - …" repeats it: the card shows
  // what follows (the full name stays on hover and everywhere else).
  function shortName(name) {
    const parent = currentCard?.name?.trim();
    const text = String(name || '');
    if (!parent || !text.toLowerCase().startsWith(parent.toLowerCase())) return text;
    const rest = text.slice(parent.length).replace(/^[\s\-–—_:\xB7|/]+/, '');
    return rest.length >= 2 ? rest : text;
  }

  const counted = (count, oneKey, manyKey) =>
    t(Number(count) === 1 ? oneKey : manyKey, { count: Number(count).toLocaleString() });

  const breadcrumbs = $derived.by(() => {
    const path = [];
    const visited = new Set();
    let card = hierarchy.index.get(libraryBrowser.collectionId);
    while (card && !visited.has(card.id)) {
      visited.add(card.id);
      path.unshift(card);
      card = card.parent_id ? hierarchy.index.get(card.parent_id) : null;
    }
    return path;
  });
  const cardQuery = $derived(browseCardQuery(libraryFilter.text));
  const currentChildren = $derived(
    hierarchy.children.get(libraryBrowser.collectionId) || [],
  );
  const candidates = $derived(cardQuery ? descendants(currentChildren) : currentChildren);
  const matchingCards = $derived(
    cardQuery
      ? candidates.filter((card) => collectionPath(card).toLocaleLowerCase().includes(cardQuery))
      : candidates,
  );
  const visibleGroups = $derived.by(() => {
    if (!libraryBrowser.collectionId && !cardQuery) {
      const sets = matchingCards.filter(hasChildren);
      const collections = matchingCards.filter((card) => !hasChildren(card));
      return [
        sets.length && {
          key: 'sets',
          label: t('catalog.collectionsSets'),
          cards: sortCards(sets),
        },
        collections.length && {
          key: 'collections',
          label: t('catalog.collectionsAtRoot'),
          cards: sortCards(collections),
        },
      ].filter(Boolean);
    }
    return matchingCards.length
      ? [{ key: 'contents', label: '', cards: sortCards(matchingCards) }]
      : [];
  });
  const visibleCount = $derived(
    visibleGroups.reduce((total, group) => total + group.cards.length, 0),
  );
  // Cards carry no icon or colour; the collection tree the sidebar loads does.
  $effect(() => {
    void libraryBrowser.collectionId;
    untrack(ensureCollectionTree);
  });
  const styleById = $derived(new Map((collectionTreeBrowse.data || []).map((row) => [row.id, row])));
  const crumbs = $derived([
    {
      key: 'root',
      label: t('catalog.collectionsRoot'),
      icon: 'collection',
      onselect: () => setBrowserRoot('collection'),
    },
    ...breadcrumbs.map((crumb, index) => ({
      key: crumb.id,
      label: crumb.name,
      icon: index === breadcrumbs.length - 1 ? 'collection' : null,
      glyph: styleById.get(crumb.id)?.icon ?? null,
      smart: crumb.kind === 'smart',
      color: collectionColorToken(styleById.get(crumb.id)?.color),
      onselect: () => setBrowserLocation('collection', crumb.id),
    })),
  ]);
  const currentCard = $derived(hierarchy.index.get(libraryBrowser.collectionId) || null);
  const isLeafCollection = $derived(Boolean(currentCard) && !currentChildren.length);
  const showScopeActions = $derived(
    Boolean(currentCard) &&
      (isLeafCollection ||
        libraryBrowser.includeNested ||
        cullAssist.pendingOpen === String(currentCard.id) ||
        (cullAssist.open && cullAssist.scope === String(currentCard.id))),
  );

  async function scopeCullTargets() {
    const card = currentCard;
    if (!card) return [];
    return (await scopeAssets('collection', card.id)) || [];
  }

  function descendants(nodes) {
    const result = [];
    const pending = [...nodes];
    while (pending.length) {
      const card = pending.shift();
      result.push(card);
      pending.unshift(...(hierarchy.children.get(card.id) || []));
    }
    return result;
  }

  function sortCards(items) {
    return sortBrowseSecondary(
      items,
      libraryBrowser.collectionSort,
      'name',
      (card) => card.count <= 0,
      'latest_capture_ts',
    );
  }

  function hasChildren(card) {
    return Boolean(hierarchy.children.get(card.id)?.length);
  }

  function collectionPath(card) {
    if (!card) return t('catalog.collectionsRoot');
    const names = [];
    const visited = new Set();
    let cursor = card;
    while (cursor && !visited.has(cursor.id)) {
      visited.add(cursor.id);
      names.unshift(cursor.name);
      cursor = cursor.parent_id ? hierarchy.index.get(cursor.parent_id) : null;
    }
    return names.join(' / ');
  }

  function childCount(card) {
    return hierarchy.children.get(card.id)?.length || 0;
  }

  function dragCard(event, card) {
    startCollectionDrag(event, {
      items: [{ id: card.id, parentId: card.parent_id }],
      label: card.name,
      count: card.count,
      blocked: descendants(hierarchy.children.get(card.id) || []).map((entry) => entry.id),
    });
  }

  function containsCollection(ancestorId, collectionId) {
    const visited = new Set();
    let cursor = hierarchy.index.get(collectionId);
    while (cursor && !visited.has(cursor.id)) {
      if (cursor.id === ancestorId) return true;
      visited.add(cursor.id);
      cursor = cursor.parent_id ? hierarchy.index.get(cursor.parent_id) : null;
    }
    return false;
  }

  $effect(() => {
    if ($coreStore.currentSection !== 'catalog') return;
    void libraryFilter.browseRevision;
    ensureCollections();
  });

  // Only cards read after the last change can say a collection is gone: one
  // created a moment ago (the import's own) is missing from the older read.
  $effect(() => {
    if (
      libraryBrowser.collectionId &&
      collectionBrowse.loaded &&
      collectionBrowse.revision === libraryFilter.browseRevision &&
      !hierarchy.index.has(libraryBrowser.collectionId)
    ) {
      setBrowserRoot('collection');
    }
  });

  async function editInBatch(card) {
    actionError = '';
    try {
      const outcome = await sendToBatch('collection', card.id, card.name);
      if (outcome.error) actionError = t(`catalog.${outcome.error}`);
    } catch (failure) {
      actionError = String(failure);
    }
  }

  function collectionRows(card) {
    const smart = card.kind === 'smart';
    const style = styleById.get(card.id);
    return scopeMenu({
      pinned: Boolean(style?.pinned),
      togglePin: style ? () => toggleFavourite(card, style) : null,
      autoCull: () => onautoCull?.('collection', card.id),
      editInBatch: () => editInBatch(card),
      setLocation: () => queueScope('collection', card.id, card.name),
      editRules: smart ? () => editSmartRules({ id: card.id, label: card.name, query: card.query }) : null,
      targeted: targetCollectionId() === card.id,
      toggleTarget: smart ? null : () => setTarget(targetCollectionId() === card.id ? '' : card.id),
      rename: () => (editor = { card, value: card.name }),
      setCover: () => openCoverPicker(card),
      trainIncluded: card.train_include,
      toggleTrain: smart ? null : () => toggleTrainInclude(card),
      remove: () => (confirmDelete = card),
    });
  }

  // A favourite is a pinned collection: the sidebar lists it on top and the
  // Console shows it. The style command takes the whole style, so colour and
  // icon go back unchanged.
  async function toggleFavourite(card, style) {
    actionError = '';
    try {
      await libraryCollectionSetStyle(card.id, {
        pinned: !style.pinned,
        color: style.color ?? null,
        icon: style.icon ?? null,
      });
      bumpLibraryData({ folders: false });
    } catch (failure) {
      actionError = String(failure);
    }
  }

  async function toggleTrainInclude(card) {
    try {
      await libraryTrainIncludeSet('collection', card.id, !card.train_include);
      refresh(card);
    } catch (failure) {
      actionError = String(failure);
    }
  }

  function refresh(card) {
    invalidateScopeCover('collection', card.id, card.cover_asset_id);
    bumpLibraryData({ folders: false });
  }

  async function submitRename(event) {
    event.preventDefault();
    const name = editor?.value.trim();
    if (!name) return;
    const card = editor.card;
    try {
      await libraryCollectionRename(card.id, name);
      editor = null;
      refresh(card);
    } catch (failure) {
      actionError = String(failure);
    }
  }

  async function performDelete() {
    const card = confirmDelete;
    confirmDelete = null;
    try {
      await libraryCollectionDelete(card.id);
      if (libraryFilter.facets?.collection_id === card.id) resetLibraryQuery();
      if (containsCollection(card.id, libraryBrowser.collectionId)) setBrowserRoot('collection');
      refresh(card);
    } catch (failure) {
      actionError = String(failure);
    }
  }

  async function openCoverPicker(card) {
    coverPicker = { card, hits: null, revision: 0 };
    try {
      const response = await librarySearch('', { collection_id: card.id }, 12);
      const hits = response?.hits || [];
      if (!coverPicker || coverPicker.card.id !== card.id) return;
      coverPicker.hits = hits;
      for (const hit of hits) {
        libraryThumbnail(hit.asset_id, 'visible')
          .then(() => {
            if (coverPicker?.card.id === card.id) {
              coverPicker.revision += 1;
            }
          })
          .catch(() => {});
      }
    } catch (failure) {
      actionError = String(failure);
      coverPicker = null;
    }
  }

  function coverPickerThumb(hit) {
    void coverPicker?.revision;
    return libraryThumbnailUrl(hit.asset_id);
  }

  async function chooseCover(assetId) {
    const card = coverPicker.card;
    coverPicker = null;
    try {
      await libraryCollectionSetCover(card.id, assetId);
      collectionBrowse.data = collectionBrowse.data.map((item) =>
        item.id === card.id ? { ...item, cover_asset_id: assetId } : item,
      );
      pinScopeCover('collection', card.id, assetId);
      bumpLibraryData({ folders: false });
    } catch (failure) {
      actionError = String(failure);
    }
  }
</script>

<section class="lib-collections">
  <LibrarySearchBar view="collections" browseSortable={visibleCount > 0} />
  <LibraryPhotoBrowser
    kind="collection"
    scopeKey={libraryBrowser.collectionId}
    semanticScope={currentCard?.kind === 'smart' && Boolean(currentCard.query?.residual_text?.trim())}
    allowSelectAll={isLeafCollection || libraryBrowser.includeNested}
    hasBrowseItems={visibleCount > 0}
  >
    {#snippet photoActions()}
      {#if showScopeActions}
        <div class="lib-collections-actions">
          <AutoCullBar targets={scopeCullTargets} scope={String(libraryBrowser.collectionId ?? '')} />
          <Button variant="secondary" size="sm" onclick={() => editInBatch(currentCard)}>
            {t('catalog.batchEditAction')}
          </Button>
        </div>
      {/if}
    {/snippet}
    {#snippet header()}
      {#if collectionBrowse.loaded && cards.length}
        <LibraryBreadcrumb items={crumbs} label={t('catalog.collectionsBreadcrumb')} />
      {/if}

      {#if !collectionBrowse.loaded}
        {#if collectionBrowse.error}
          <LibraryStatusNote kind="error" message={collectionBrowse.error} />
        {:else}
          <LibraryStatusNote kind="loading" message={t('catalog.viewCollections')} />
        {/if}
      {:else if !cards.length}
        <LibraryStatusNote message={t('catalog.collectionsPickerEmpty')} />
      {:else if cardQuery && !visibleCount}
        <LibraryStatusNote message={t('catalog.browseNoMatches')} />
      {:else if visibleCount}
        <div class="lib-collections-groups">
          {#each visibleGroups as group (group.key)}
            <section class="lib-collections-group">
              {#if group.label}
                <header>
                  <h2>{group.label}</h2>
                  <span>{group.cards.length}</span>
                </header>
              {/if}
              <LibraryBrowserCardGrid>
                {#each group.cards as card (card.id)}
                  <GalleryCard
                    layout="browser"
                    cover={scopeCoverUrl('collection', card.id)}
                    label={shortName(card.name)}
                    fullLabel={card.name}
                    thumbs={scopeStrip('collection', card.id)}
                    extra={Math.max(card.count - scopeStrip('collection', card.id).length - 1, 0)}
                    meta={card.query_error ? t('catalog.smartQueryError') : hasChildren(card)
                      ? `${counted(childCount(card), 'catalog.collectionCountOne', 'catalog.collectionCountMany')}, ${counted(card.count, 'catalog.photoCountOne', 'catalog.photoCount')}`
                      : counted(card.count, 'catalog.photoCountOne', 'catalog.photoCount')}
                    menuLabel={t('catalog.collectionsOptions')}
                    muted={card.count <= 0}
                    flagged={Boolean(card.train_include)}
                    flagLabel={t('catalog.trainFlagged')}
                    onactivate={() => setBrowserLocation('collection', card.id)}
                    contextRows={() => collectionRows(card)}
                    onvisible={() => ensureCollectionCover(card)}
                    dnd={card.kind === 'smart' ? null : { key: `collection:${card.id}`, label: card.name }}
                    ondrag={(event) => dragCard(event, card)}
                  >
                    {#snippet placeholder()}
                      <svg viewBox="0 0 24 24" width="32" height="32" aria-hidden="true">
                        <path
                          d="M4 8l8-4 8 4-8 4z M4 12l8 4 8-4 M4 16l8 4 8-4"
                          fill="none"
                          stroke="currentColor"
                          stroke-width="1.4"
                          stroke-linejoin="round"
                        />
                      </svg>
                    {/snippet}
                  </GalleryCard>
                {/each}
              </LibraryBrowserCardGrid>
            </section>
          {/each}
        </div>
      {/if}
      {#if actionError}
        <LibraryStatusNote kind="error" message={actionError} />
      {/if}
    {/snippet}
  </LibraryPhotoBrowser>
</section>

{#if editor}
  <ModalShell
    overlayClass="lib-collections-overlay"
    dialogClass="lib-collections-editor"
    label={t('catalog.collectionsRename')}
    onclose={() => (editor = null)}
  >
    <form class="lib-collections-editor-form" onsubmit={submitRename}>
      <Input
        bind:value={editor.value}
        placeholder={t('catalog.collectionsNamePlaceholder')}
        autofocus
      />
      <Button variant="secondary" size="sm" type="submit">
        {t('catalog.collectionsSave')}
      </Button>
      <Button variant="ghost" size="sm" onclick={() => (editor = null)}>
        {t('catalog.collectionsDeleteCancel')}
      </Button>
    </form>
  </ModalShell>
{/if}

{#if coverPicker}
  <ModalShell
    overlayClass="lib-collections-overlay"
    dialogClass="lib-collections-coverpick"
    labelledby="lib-collections-covertitle"
    onclose={() => (coverPicker = null)}
  >
    <p class="lib-collections-covertitle" id="lib-collections-covertitle">
      {t('catalog.collectionsCoverTitle')}
    </p>
    {#if !coverPicker.hits}
      <LibraryStatusNote kind="loading" message={t('catalog.collectionsSetCover')} />
    {:else if !coverPicker.hits.length}
      <LibraryStatusNote message={t('catalog.collectionsCoverEmpty')} />
    {:else}
      <div class="lib-collections-covergrid">
        {#each coverPicker.hits as hit (hit.variant_id || hit.asset_id)}
          <button
            type="button"
            class="lib-collections-coverchoice"
            onclick={() => chooseCover(hit.asset_id)}
          >
            {#if coverPickerThumb(hit)}
              <img src={coverPickerThumb(hit)} alt="" loading="lazy" />
            {/if}
          </button>
        {/each}
      </div>
    {/if}
    <div class="lib-collections-coveractions">
      <Button variant="secondary" size="sm" onclick={() => chooseCover(null)}>
        {t('catalog.collectionsCoverAuto')}
      </Button>
      <CloseButton label={t('common.close')} onclick={() => (coverPicker = null)} />
    </div>
  </ModalShell>
{/if}

{#if confirmDelete}
  <Modal
    open={true}
    kicker={t('catalog.collectionsDeleteKicker')}
    title={confirmDelete.name}
    message={t('catalog.collectionsDeleteMessage', { count: confirmDelete.count })}
    confirmLabel={t('catalog.collectionsDelete')}
    cancelLabel={t('catalog.collectionsDeleteCancel')}
    onconfirm={performDelete}
    oncancel={() => (confirmDelete = null)}
  />
{/if}

<style>
  .lib-collections {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .lib-collections-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .lib-collections-groups,
  .lib-collections-group {
    display: flex;
    flex-direction: column;
  }

  .lib-collections-groups {
    gap: var(--space-xl);
  }

  .lib-collections-group {
    gap: var(--space-xs);
  }

  .lib-collections-group > header {
    display: flex;
    align-items: baseline;
    gap: var(--space-2xs);
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }

  .lib-collections-group h2,
  .lib-collections-group header span {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-collections-group header span {
    font-variant-numeric: tabular-nums;
    opacity: 0.7;
  }

  :global(.lib-collections-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-float);
    display: grid;
    place-items: center;
    background: var(--modal-scrim);
  }

  :global(.lib-collections-editor) {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  :global(.lib-collections-coverpick) {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    width: min(28rem, 90vw);
    padding: var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  .lib-collections-covertitle {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-collections-covergrid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: var(--space-2xs);
  }

  .lib-collections-coverchoice {
    aspect-ratio: 3 / 2;
    overflow: hidden;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--media-bg);
    cursor: pointer;
  }

  .lib-collections-coverchoice:hover {
    border-color: var(--primary-border);
  }

  .lib-collections-coverchoice img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .lib-collections-coveractions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2xs);
  }
</style>
