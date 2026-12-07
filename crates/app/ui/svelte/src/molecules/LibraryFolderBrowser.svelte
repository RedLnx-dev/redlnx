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
  import { coreStore } from '../lib/store-bridge.js';
  // Portions adapted from immich-app/immich (AGPL-3.0)
  import AutoCullBar from './AutoCullBar.svelte';
  import LibraryBreadcrumb from './LibraryBreadcrumb.svelte';
  import GalleryCard from './GalleryCard.svelte';
  import LibraryBrowserCardGrid from './LibraryBrowserCardGrid.svelte';
  import LibraryPhotoBrowser from './LibraryPhotoBrowser.svelte';
  import LibrarySearchBar from './LibrarySearchBar.svelte';
  import LibraryStatusNote from './LibraryStatusNote.svelte';
  import FolderCreateDialog from './FolderCreateDialog.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import Button from '../atoms/Button.svelte';
  import {
    t,
    folderSummaryScans,
    libraryTrainIncludeSet,
    libraryTrashPurge,
    libraryTrashRestore,
    showToast,
  } from '../lib/library-bridge.js';
  import { formatBytes } from '../lib/format-bytes.js';
  import { refreshTrashStatus, trashStatus } from '../lib/library/library-trash.svelte.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { queueScope } from '../lib/library/map-placement.svelte.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';
  import { scopeAssets, sendToBatch } from '../lib/library/scope-actions.js';
  import { cullAssist } from '../lib/library/cull-assist.svelte.js';
  import { libraryFilter } from '../lib/library/library-filter.svelte.js';
  import { folderBrowse, ensureFolders } from '../lib/library/library-browse.svelte.js';
  import {
    dndTarget,
    libraryDrag,
    startFolderDrag,
  } from '../lib/library/library-dnd.svelte.js';
  import { isFolderBusy, folderBusyReason } from '../lib/library/fileops-move.svelte.js';
  import { ensureScopeCover, scopeCoverUrl, scopeStrip } from '../lib/library/scope-cover.svelte.js';
  import { browseCardQuery, filterBrowse, sortBrowse } from '../lib/library/browse-filter.js';
  import {
    libraryBrowser,
    setBrowserLocation,
    setBrowserRoot,
  } from '../lib/library/library-browser.svelte.js';

  let { onautoCull } = $props();
  let actionError = $state('');
  let newFolderParent = $state(null);

  const trail = $derived(findTrail(folderBrowse.data, libraryBrowser.folderPath));
  const currentNode = $derived(trail.at(-1) || null);
  const current = $derived(currentNode ? currentNode.children : folderBrowse.data);
  const cardQuery = $derived(browseCardQuery(libraryFilter.text));
  const candidates = $derived(cardQuery ? flatten(current) : current);
  const visible = $derived(
    sortBrowse(
      filterBrowse(candidates, cardQuery, 'label'),
      libraryBrowser.folderSort,
      'label',
      'lastImportTs',
    ),
  );

  const isLeafFolder = $derived(Boolean(currentNode) && !current.length);
  const showScopeActions = $derived(
    Boolean(currentNode) &&
      (isLeafFolder ||
        libraryBrowser.includeNested ||
        cullAssist.pendingOpen === String(currentNode.path) ||
        (cullAssist.open && cullAssist.scope === String(currentNode.path))),
  );

  const crumbs = $derived([
    {
      key: 'root',
      label: t('catalog.foldersRoot'),
      icon: 'folder',
      onselect: () => setBrowserRoot('folder'),
    },
    ...trail.map((node, index) => ({
      key: node.key,
      label: node.label,
      icon: index === trail.length - 1 ? 'folder' : null,
      onselect: () => setBrowserLocation('folder', node.path),
    })),
  ]);

  async function folderCullTargets() {
    const node = currentNode;
    if (!node) return [];
    return (await scopeAssets('folder', node.path)) || [];
  }

  function findTrail(nodes, path, parents = []) {
    if (!path) return [];
    for (const node of nodes) {
      const next = [...parents, node];
      if (node.path === path) return next;
      const nested = findTrail(node.children || [], path, next);
      if (nested.length) return nested;
    }
    return [];
  }

  function flatten(nodes) {
    const result = [];
    const pending = [...nodes];
    while (pending.length) {
      const node = pending.shift();
      result.push(node);
      pending.unshift(...(node.children || []));
    }
    return result;
  }

  // The trash is read again only after a new folder scan, not on every
  // browse change; restore and purge refresh it themselves.
  const inCatalog = $derived($coreStore.currentSection === 'catalog');
  let trashScan = 0;
  $effect(() => {
    if (!inCatalog) return;
    void libraryFilter.browseRevision;
    ensureFolders();
    const scan = folderSummaryScans();
    if (scan !== trashScan) {
      trashScan = scan;
      void refreshTrashStatus();
    }
  });

  $effect(() => {
    void folderBrowse.revision;
    if (folderBrowse.loaded && libraryBrowser.folderPath && !trail.length) setBrowserRoot('folder');
  });
  async function runAction(run) {
    actionError = '';
    try {
      await run();
    } catch (failure) {
      actionError = String(failure);
    }
  }

  function editInBatch(node) {
    return runAction(async () => {
      const outcome = await sendToBatch('folder', node.path, node.label);
      if (outcome.error) actionError = t(`catalog.${outcome.error}`);
    });
  }

  function folderRows(node) {
    return scopeMenu({
      trashed: trashStatus(),
      restoreTrashed: () =>
        runAction(async () => {
          const report = await libraryTrashRestore();
          await refreshTrashStatus();
          bumpLibraryData();
          showToast(
            t('catalog.trashRestoreDone', {
              files: report.restoredFiles,
              count: report.registeredPhotos,
            }),
            'success',
          );
        }),
      purgeTrashed: () =>
        runAction(async () => {
          const report = await libraryTrashPurge();
          await refreshTrashStatus();
          showToast(
            t('catalog.trashPurgeDone', {
              count: report.purged,
              size: formatBytes(report.bytes),
            }),
            'success',
          );
        }),
      autoCull: () => onautoCull?.('folder', node.path),
      editInBatch: () => editInBatch(node),
      setLocation: () => queueScope('folder', node.path, node.label),
      trainIncluded: node.trainInclude,
      toggleTrain: () =>
        runAction(async () => {
          await libraryTrainIncludeSet('folder', node.path, !node.trainInclude);
          bumpLibraryData();
        }),
      reveal: () => runAction(() => revealInFileManager(node.path)),
      newFolder: () => (newFolderParent = node.path),
    });
  }

  function browseRows() {
    return scopeMenu({
      newFolder: currentNode ? () => (newFolderParent = currentNode.path) : null,
    });
  }
</script>

<section
  class="lib-folders"
  class:drop-hover={libraryDrag.overKey === `folder:${libraryBrowser.folderPath}`}
  use:dndTarget={libraryBrowser.folderPath
    ? { key: `folder:${libraryBrowser.folderPath}`, label: currentNode?.label ?? '' }
    : null}
>
  <LibrarySearchBar view="folders" browseSortable={visible.length > 0} />
  <LibraryPhotoBrowser
    kind="folder"
    scopeKey={libraryBrowser.folderPath}
    allowSelectAll={isLeafFolder || libraryBrowser.includeNested}
    hasBrowseItems={visible.length > 0}
  >
    {#snippet photoActions()}
      {#if showScopeActions}
        <div class="lib-folders-actions">
          <AutoCullBar targets={folderCullTargets} scope={String(libraryBrowser.folderPath ?? '')} />
          <Button variant="secondary" size="sm" onclick={() => editInBatch(currentNode)}>
            {t('catalog.batchEditAction')}
          </Button>
        </div>
      {/if}
    {/snippet}
    {#snippet header()}
      <div class="lib-folders-browse" use:contextTarget={browseRows}>
        <LibraryBreadcrumb items={crumbs} label={t('catalog.foldersBreadcrumb')} />

        {#if !folderBrowse.loaded}
          {#if folderBrowse.error}
            <LibraryStatusNote kind="error" message={folderBrowse.error} />
          {:else}
            <LibraryStatusNote kind="loading" message={t('catalog.viewFolders')} />
          {/if}
        {:else if !current.length && !currentNode}
          <LibraryStatusNote message={t('catalog.foldersEmpty')} />
        {:else if cardQuery && !visible.length}
          <LibraryStatusNote message={t('catalog.browseNoMatches')} />
        {:else if visible.length}
          <LibraryBrowserCardGrid>
            {#each visible as node (node.key)}
              <GalleryCard
                layout="browser"
                cover={scopeCoverUrl('folder', node.path)}
                label={node.label}
                meta={folderBusyReason(node.path) || t('catalog.folderCount', { count: node.count })}
                thumbs={scopeStrip('folder', node.path)}
                extra={Math.max(node.count - scopeStrip('folder', node.path).length - 1, 0)}
                flagged={Boolean(node.trainInclude)}
                flagLabel={t('catalog.trainFlagged')}
                menuLabel={t('catalog.collectionsOptions')}
                onactivate={() => setBrowserLocation('folder', node.path)}
                contextRows={() => folderRows(node)}
                onvisible={() => ensureScopeCover('folder', node.path)}
                busy={isFolderBusy(node.path)}
                dnd={{ key: `folder:${node.path}`, label: node.label }}
                ondrag={(event) => startFolderDrag(event, node)}
              >
                {#snippet placeholder()}
                  <FolderIcon />
                {/snippet}
              </GalleryCard>
            {/each}
          </LibraryBrowserCardGrid>
        {/if}
      </div>
    {/snippet}
  </LibraryPhotoBrowser>
</section>

<FolderCreateDialog parent={newFolderParent} onclose={() => (newFolderParent = null)} />

{#if actionError}
  <LibraryStatusNote kind="error" message={actionError} />
{/if}

<style>
  .lib-folders {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .lib-folders.drop-hover {
    outline: 1px solid var(--primary);
    outline-offset: calc(var(--space-3xs) * -1);
  }

  .lib-folders-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .lib-folders-browse {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
  }
</style>
