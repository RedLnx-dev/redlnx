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
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import LibraryWorkspaceDeleteModal from './LibraryWorkspaceDeleteModal.svelte';
  import LibraryWorkspaceTransferModal from './LibraryWorkspaceTransferModal.svelte';
  import SidebarSearch from './SidebarSearch.svelte';
  import { collectionColorToken } from '../lib/collection-style.js';
  import { contextMenu, contextTarget, openContextMenu } from '../lib/context-menu.svelte.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { libraryWorkspaceExport, pickSaveFile, showToast, t } from '../lib/library-bridge.js';
  import { newCatalogFromWorkspace } from '../lib/catalog-folder.svelte.js';
  import { pickLrcatCatalogImport } from '../lib/library/catalog-import.svelte.js';
  import { dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import {
    WORKSPACE_PREFIX,
    WORKSPACE_SEARCH_FROM,
    activeWorkspace,
    createWorkspace,
    libraryWorkspace,
    loadWorkspaces,
    pickWorkspaceImportTask,
    setActiveWorkspace,
    startOrganizing,
    updateWorkspace,
    workspacesNamed,
  } from '../lib/library/library-workspace.svelte.js';

  const WORKSPACE_EXT = 'redlnxworkspace';

  let { open = false, ontoggle, onheaderpointerdown } = $props();

  let query = $state('');
  let naming = $state(false);
  let renaming = $state('');
  let name = $state('');
  let menuFor = $state('');
  let confirmDelete = $state(null);
  let transfer = $state(null);

  const active = $derived(activeWorkspace());
  const shown = $derived(workspacesNamed(query));

  $effect(() => {
    void loadWorkspaces().catch(() => {});
  });

  $effect(() => {
    if (!open) {
      naming = false;
      renaming = '';
      name = '';
      query = '';
    }
  });

  $effect(() => {
    if (!naming && !renaming) return;
    const onEscape = (event) => {
      if (event.key === 'Escape') cancelName();
    };
    window.addEventListener('keydown', onEscape);
    return () => window.removeEventListener('keydown', onEscape);
  });

  async function run(action) {
    try {
      await action();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function menuRows(workspace) {
    return [
      [
        {
          id: 'workspace-organize',
          icon: 'folder',
          label: t('catalog.workspaceAddContent'),
          onselect: () => startOrganizing(workspace.id),
        },
      ],
      ...scopeMenu({
        rename: () => {
          naming = false;
          renaming = workspace.id;
          name = workspace.name;
        },
        color: workspace.color,
        setColor: (color) => run(() => updateWorkspace({ ...workspace, color })),
      }),
      [
        {
          id: 'workspace-pin',
          icon: 'pin',
          label: t(workspace.pinned ? 'catalog.workspaceUnpin' : 'catalog.workspacePin'),
          onselect: () => run(() => updateWorkspace({ ...workspace, pinned: !workspace.pinned })),
        },
      ],
      [
        {
          id: 'workspace-export',
          icon: 'transfer',
          label: t('catalog.workspaceExport'),
          onselect: () => exportWorkspace(workspace),
        },
        {
          id: 'workspace-to-catalog',
          icon: 'folder',
          label: t('catalog.workspaceToCatalog'),
          onselect: () => newCatalogFromWorkspace(workspace),
        },
      ],
      ...scopeMenu({ remove: () => (confirmDelete = workspace) }),
    ];
  }

  function openSettings(event, workspace) {
    naming = false;
    renaming = '';
    menuFor = workspace.id;
    openContextMenu(event, menuRows(workspace));
  }

  function openAddMenu(event) {
    openContextMenu(event, [
      [
        {
          id: 'workspace-new',
          icon: 'collection-add',
          label: t('catalog.workspaceNew'),
          onselect: startNew,
        },
      ],
      [
        {
          id: 'workspace-import',
          icon: 'transfer',
          label: t('catalog.workspaceImport'),
          onselect: async () => {
            const task = await pickWorkspaceImportTask();
            if (task) transfer = task;
          },
        },
        {
          id: 'workspace-import-lrcat',
          icon: 'folder',
          label: t('catalog.workspaceImportLrcat'),
          onselect: () => void pickLrcatCatalogImport(),
        },
      ],
    ]);
  }

  function startNew() {
    if (!open) ontoggle?.();
    renaming = '';
    name = '';
    naming = true;
  }

  function cancelName() {
    naming = false;
    renaming = '';
    name = '';
  }

  async function submitName(event) {
    event.preventDefault();
    const label = name.trim();
    if (!label) return;
    const workspace = libraryWorkspace.list.find((entry) => entry.id === renaming);
    if (!workspace) {
      await run(async () => {
        const created = await createWorkspace(label);
        setActiveWorkspace(created.id);
        cancelName();
      });
    } else {
      await run(async () => {
        await updateWorkspace({ ...workspace, name: label });
        cancelName();
      });
    }
  }

  async function exportWorkspace(workspace) {
    const fileName = `${workspace.name.replace(/[\\/:*?"<>|]/g, '-')}.${WORKSPACE_EXT}`;
    const picked = await pickSaveFile(null, fileName, WORKSPACE_EXT).catch(() => null);
    if (!picked?.path) return;
    transfer = {
      kicker: t('catalog.workspaceExport'),
      working: t('catalog.workspaceExporting', { name: workspace.name }),
      run: async () => {
        const report = await libraryWorkspaceExport(workspace.id, picked.path);
        return { lines: [t('catalog.workspaceExported', { dir: report.dir })], reveal: report.dir };
      },
    };
  }
</script>

<div class="ws-sec-headrow">
  <button
    type="button"
    class="ws-sec-toggle"
    class:open
    aria-expanded={open}
    onclick={ontoggle}
    onpointerdown={onheaderpointerdown}
  >
    <svg class="ws-sec-arrow" viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
      <path d="M2 1l4 3-4 3z" fill="currentColor" />
    </svg>
    <span class="ws-sec-icon">
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        <path d="M2 2.8h12v10.4H2zM6.8 2.8v10.4M6.8 8H14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
      </svg>
    </span>
    <span class="ws-sec-head">{t('catalog.workspaceList')}</span>
    {#if !open && active}
      <span class="ws-sec-badge">
        <span
          class="ws-sec-dot"
          class:muted={!collectionColorToken(active.color)}
          style:background={collectionColorToken(active.color)}
        ></span>
        <span class="ws-sec-badge-name">{active.name}</span>
      </span>
    {/if}
  </button>
  {#if !open && active}
    <button
      type="button"
      class="ws-sec-clear"
      aria-label={t('catalog.workspaceAll')}
      title={t('catalog.workspaceAll')}
      onclick={() => setActiveWorkspace('')}
    >
      <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
        <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
      </svg>
    </button>
  {/if}
  <Button
    variant="ghost"
    size="sm"
    aria-label={t('catalog.workspaceNew')}
    onclick={openAddMenu}
  >
    <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
      <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.6" />
    </svg>
  </Button>
</div>

{#if open}
  <!-- Capped at one third of the viewport so Folders and Collections always keep the rest. -->
  <div class="ws-sec-body">
    <button
      type="button"
      class="ws-sec-row ws-sec-all"
      class:selected={!active}
      aria-current={!active ? 'true' : undefined}
      onclick={() => setActiveWorkspace('')}
    >
      <span class="ws-sec-mark">
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <rect x="2" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.4" />
          <rect x="9" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.4" />
          <rect x="2" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.4" />
          <rect x="9" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.4" />
        </svg>
      </span>
      <span class="ws-sec-name">{t('catalog.workspaceAll')}</span>
      {#if !active}
        <span class="ws-sec-facts ws-sec-check"><MenuIcon name="check" size={12} /></span>
      {/if}
    </button>

    {#if naming}
      <form class="ws-sec-form" onsubmit={submitName}>
        <Input bind:value={name} placeholder={t('catalog.workspaceNamePlaceholder')} autofocus />
        <Button variant="primary" size="sm" type="submit" disabled={!name.trim()}>
          {t('catalog.workspaceCreate')}
        </Button>
      </form>
    {/if}

    {#if libraryWorkspace.list.length}
      <div class="ws-sec-sep" role="separator"></div>
      {#if libraryWorkspace.list.length >= WORKSPACE_SEARCH_FROM}
        <SidebarSearch bind:value={query} placeholder={t('catalog.workspaceSearch')} />
      {/if}
      <div class="ws-sec-list">
        {#each shown as workspace (workspace.id)}
          {#if renaming === workspace.id}
            <form class="ws-sec-form" onsubmit={submitName}>
              <Input bind:value={name} placeholder={t('catalog.workspaceNamePlaceholder')} autofocus />
              <Button variant="primary" size="sm" type="submit" disabled={!name.trim()}>
                {t('catalog.collectionsRename')}
              </Button>
            </form>
          {:else}
            {@const key = WORKSPACE_PREFIX + workspace.id}
            <div
              class="ws-sec-line"
              class:drop-hover={libraryDrag.overKey === key}
              class:menu-target={contextMenu.open && menuFor === workspace.id}
              use:dndTarget={{ key, label: workspace.name }}
              use:contextTarget={() => menuRows(workspace)}
            >
              <button
                type="button"
                class="ws-sec-row"
                class:selected={workspace.id === active?.id}
                aria-current={workspace.id === active?.id ? 'true' : undefined}
                onclick={() => setActiveWorkspace(workspace.id)}
              >
                <span class="ws-sec-mark">
                  {#if workspace.id === active?.id}
                    <MenuIcon name="check" size={12} />
                  {:else}
                    <span
                      class="ws-sec-dot"
                      class:muted={!collectionColorToken(workspace.color)}
                      style:background={collectionColorToken(workspace.color)}
                    ></span>
                  {/if}
                </span>
                <span class="ws-sec-name">{workspace.name}</span>
                <span class="ws-sec-facts">
                  {#if workspace.pinned}<MenuIcon name="pin" size={11} />{/if}
                  {workspace.folders.length + workspace.collections.length}
                </span>
              </button>
              <button
                type="button"
                class="ws-sec-gear"
                aria-label={t('catalog.workspaceSettings')}
                onclick={(event) => openSettings(event, workspace)}
              >
                <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
                  <circle cx="8" cy="8" r="4.4" fill="none" stroke="currentColor" stroke-width="1.5" />
                  <circle cx="8" cy="8" r="1.5" fill="none" stroke="currentColor" stroke-width="1.3" />
                  <path
                    d="M8 1.2v1.7M8 13.1v1.7M1.2 8h1.7M13.1 8h1.7M3.2 3.2l1.2 1.2M11.6 11.6l1.2 1.2M12.8 3.2l-1.2 1.2M4.4 11.6l-1.2 1.2"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.4"
                  />
                </svg>
              </button>
            </div>
          {/if}
        {:else}
          {#if query.trim()}<p class="ws-sec-none">{t('catalog.browseNoMatches')}</p>{/if}
        {/each}
      </div>
    {/if}
  </div>
{/if}

<LibraryWorkspaceDeleteModal workspace={confirmDelete} onclose={() => (confirmDelete = null)} />
<LibraryWorkspaceTransferModal task={transfer} onclose={() => (transfer = null)} />

<style>
  .ws-sec-headrow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
  }

  .ws-sec-toggle {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    padding: var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-bright);
    cursor: pointer;
    touch-action: none;
  }

  .ws-sec-toggle:hover {
    background: var(--surface-hover);
  }

  .ws-sec-arrow {
    flex: none;
    color: var(--text-muted);
    transition: transform var(--dur-press) var(--ease-out);
  }

  .ws-sec-toggle.open .ws-sec-arrow {
    transform: rotate(90deg);
  }

  .ws-sec-icon {
    display: inline-flex;
    flex: none;
    color: var(--primary);
  }

  .ws-sec-head {
    flex: none;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ws-sec-badge {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
    margin-left: auto;
    color: var(--primary);
    font: 600 var(--fs-2xs) / 1 var(--mono);
  }

  .ws-sec-badge-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-sec-clear {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .ws-sec-clear:hover,
  .ws-sec-clear:focus-visible {
    background: var(--surface-hover);
    color: var(--text-bright);
    outline: none;
  }

  .ws-sec-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    max-height: 30vh;
    min-height: 0;
    overflow: hidden;
    padding-top: var(--space-2xs);
  }

  .ws-sec-body :global(.sidebar-search) {
    margin-bottom: 0;
  }

  .ws-sec-sep {
    flex: none;
    height: 1px;
    margin: 0;
    background: var(--border);
  }

  .ws-sec-list {
    display: flex;
    flex: 0 1 auto;
    flex-direction: column;
    gap: var(--space-3xs);
    min-height: 0;
    overflow-y: auto;
  }

  .ws-sec-line {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    border-radius: var(--radius-sm);
  }

  .ws-sec-line.menu-target {
    background: var(--surface-hover);
  }

  .ws-sec-line.drop-hover {
    background: var(--primary-bg);
    outline: 1px solid var(--primary);
    outline-offset: -1px;
  }

  .ws-sec-row {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: 500 var(--lib-sidebar-fs-row) / 1.2 var(--mono);
    text-align: left;
    cursor: pointer;
  }

  .ws-sec-row:hover,
  .ws-sec-row:focus-visible {
    background: var(--surface-hover);
    outline: none;
  }

  .ws-sec-row.selected {
    background: var(--primary-bg);
    color: var(--primary);
  }

  .ws-sec-all {
    flex: none;
    font-weight: 600;
  }

  .ws-sec-all .ws-sec-mark {
    color: var(--text-muted);
  }

  .ws-sec-all.selected .ws-sec-mark,
  .ws-sec-check {
    color: var(--primary);
  }

  .ws-sec-mark {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-sm);
  }

  .ws-sec-dot {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: var(--primary);
  }

  .ws-sec-dot.muted {
    background: var(--border-light);
  }

  .ws-sec-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-sec-facts {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--lib-sidebar-fs-meta);
  }

  .ws-sec-gear {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }

  .ws-sec-line:hover .ws-sec-gear,
  .ws-sec-line:focus-within .ws-sec-gear,
  .ws-sec-line.menu-target .ws-sec-gear {
    opacity: 1;
  }

  .ws-sec-gear:hover,
  .ws-sec-gear:focus-visible {
    color: var(--text-bright);
    outline: none;
  }

  .ws-sec-form {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) 0;
  }

  .ws-sec-none {
    margin: 0;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
  }
</style>
