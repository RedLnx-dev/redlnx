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
  import CloseButton from '../atoms/CloseButton.svelte';
  import Input from '../atoms/Input.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import LibraryWorkspaceDeleteModal from './LibraryWorkspaceDeleteModal.svelte';
  import LibraryWorkspaceTransferModal from './LibraryWorkspaceTransferModal.svelte';
  import SidebarSearch from './SidebarSearch.svelte';
  import { collectionColorToken } from '../lib/collection-style.js';
  import { contextMenu, openContextMenu } from '../lib/context-menu.svelte.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { menuReveal } from '../lib/menu-reveal.js';
  import { portal } from '../lib/portal.js';
  import { libraryWorkspaceExport, pickSaveFile, showToast, t } from '../lib/library-bridge.js';
  import { newCatalogFromWorkspace } from '../lib/catalog-folder.svelte.js';
  import {
    WORKSPACE_SEARCH_FROM,
    activeWorkspace,
    createWorkspace,
    libraryWorkspace,
    loadWorkspaces,
    setActiveWorkspace,
    startOrganizing,
    updateWorkspace,
    workspacesNamed,
  } from '../lib/library/library-workspace.svelte.js';

  const EDGE = 8;
  const WORKSPACE_EXT = 'redlnxworkspace';

  let open = $state(false);
  let anchor = $state(null);
  let panel = $state(null);
  let top = $state(0);
  let right = $state(0);
  let naming = $state(false);
  let renaming = $state('');
  let name = $state('');
  let confirmDelete = $state(null);
  let transfer = $state(null);
  let menuFor = $state('');
  let query = $state('');

  const active = $derived(activeWorkspace());
  const shown = $derived(workspacesNamed(query));

  $effect(() => {
    void loadWorkspaces().catch(() => {});
  });

  $effect(() => {
    if (!open) return;
    // A workspace's own menu keeps the list open, so its row stays in view as
    // the subject of what the menu does.
    const outside = (event) => {
      if (contextMenu.open) return;
      if (!panel?.contains(event.target) && !anchor?.contains(event.target)) close();
    };
    const escape = (event) => {
      if (event.key === 'Escape') close();
    };
    window.addEventListener('pointerdown', outside, true);
    window.addEventListener('keydown', escape);
    window.addEventListener('resize', close);
    return () => {
      window.removeEventListener('pointerdown', outside, true);
      window.removeEventListener('keydown', escape);
      window.removeEventListener('resize', close);
    };
  });

  function close() {
    open = false;
    naming = false;
    renaming = '';
    name = '';
    query = '';
  }

  function show() {
    const box = anchor.getBoundingClientRect();
    top = box.bottom + EDGE / 2;
    // The switch closes the bar: the list hangs from its right edge.
    right = Math.max(EDGE, window.innerWidth - box.right);
    open = true;
    void loadWorkspaces().catch(() => {});
  }

  function toggle() {
    if (open) close();
    else show();
  }

  function choose(id) {
    setActiveWorkspace(id);
    close();
  }

  async function run(action) {
    try {
      await action();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  // A workspace's own menu: the same rows as a collection's, plus export.
  function settings(event, workspace) {
    naming = false;
    renaming = '';
    menuFor = workspace.id;
    openContextMenu(event, [
      ...scopeMenu({
        rename: () => {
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
          onselect: () => {
            close();
            newCatalogFromWorkspace(workspace);
          },
        },
      ],
      ...scopeMenu({ remove: () => (confirmDelete = workspace) }),
    ]);
  }

  async function create(label) {
    await run(async () => {
      const workspace = await createWorkspace(label);
      setActiveWorkspace(workspace.id);
      close();
    });
  }

  function submitName(event) {
    event.preventDefault();
    const label = name.trim();
    if (!label) return;
    const workspace = libraryWorkspace.list.find((entry) => entry.id === renaming);
    if (!workspace) void create(label);
    else void run(() => updateWorkspace({ ...workspace, name: label })).then(close);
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

<span class="ws-switch" bind:this={anchor}>
  <Button
    variant="ghost"
    size="sm"
    selected={open || Boolean(active)}
    aria-haspopup="menu"
    aria-expanded={open}
    onclick={toggle}
  >
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
      <path d="M2 2.8h12v10.4H2zM6.8 2.8v10.4M6.8 8H14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
    </svg>
    {#if active}
      <span class="ws-dot" style:background={collectionColorToken(active.color)}></span>
    {/if}
    <span class="ws-switch-label">{active ? active.name : t('catalog.workspaceSwitch')}</span>
  </Button>
  {#if active}
    <CloseButton label={t('catalog.workspaceAll')} onclick={() => choose('')} />
  {/if}
</span>

{#if open}
  <div
    bind:this={panel}
    use:portal
    class="ws-panel"
    role="menu"
    style:top={`${top}px`}
    style:right={`${right}px`}
    transition:menuReveal={{ origin: 'right top' }}
  >
    <button
      type="button"
      class="ws-row"
      class:selected={!active}
      role="menuitemradio"
      aria-checked={!active}
      onclick={() => choose('')}
    >
      <span class="ws-mark">{#if !active}<MenuIcon name="check" />{/if}</span>
      <span class="ws-name">{t('catalog.workspaceAll')}</span>
    </button>
    {#if libraryWorkspace.list.length >= WORKSPACE_SEARCH_FROM}
      <div class="ws-search">
        <SidebarSearch bind:value={query} placeholder={t('catalog.workspaceSearch')} autofocus />
      </div>
    {/if}
    <div class="ws-list">
      {#each shown as workspace (workspace.id)}
        {#if renaming === workspace.id}
          <form class="ws-new" onsubmit={submitName}>
            <Input bind:value={name} placeholder={t('catalog.workspaceNamePlaceholder')} autofocus />
            <Button variant="primary" size="sm" type="submit" disabled={!name.trim()}>
              {t('catalog.collectionsRename')}
            </Button>
          </form>
        {:else}
          <div class="ws-line" class:menu-target={contextMenu.open && menuFor === workspace.id}>
            <button
              type="button"
              class="ws-row"
              class:selected={workspace.id === active?.id}
              role="menuitemradio"
              aria-checked={workspace.id === active?.id}
              onclick={() => choose(workspace.id)}
            >
              <span class="ws-mark">
                {#if workspace.id === active?.id}
                  <MenuIcon name="check" />
                {:else if collectionColorToken(workspace.color)}
                  <span class="ws-dot" style:background={collectionColorToken(workspace.color)}></span>
                {/if}
              </span>
              <span class="ws-name">{workspace.name}</span>
              <span class="ws-facts">
                {#if workspace.pinned}<MenuIcon name="pin" size={12} />{/if}
                {workspace.folders.length + workspace.collections.length}
              </span>
            </button>
            <button
              type="button"
              class="ws-gear"
              aria-label={t('catalog.workspaceSettings')}
              onclick={(event) => settings(event, workspace)}
            >
              <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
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
        {#if query.trim()}<p class="ws-none">{t('catalog.browseNoMatches')}</p>{/if}
      {/each}
    </div>
    <div class="ws-sep" role="separator"></div>
    {#if naming}
      <form class="ws-new" onsubmit={submitName}>
        <Input bind:value={name} placeholder={t('catalog.workspaceNamePlaceholder')} autofocus />
        <Button variant="primary" size="sm" type="submit" disabled={!name.trim()}>
          {t('catalog.workspaceCreate')}
        </Button>
      </form>
    {:else}
      <button
        type="button"
        class="ws-row"
        role="menuitem"
        onclick={() => {
          renaming = '';
          name = '';
          naming = true;
        }}
      >
        <span class="ws-mark"><MenuIcon name="collection-add" /></span>
        <span class="ws-name">{t('catalog.workspaceNew')}</span>
      </button>
    {/if}
    {#if libraryWorkspace.list.length}
      <button
        type="button"
        class="ws-row"
        role="menuitem"
        onclick={() => {
          startOrganizing(active?.id ?? '');
          close();
        }}
      >
        <span class="ws-mark"><MenuIcon name="folder" /></span>
        <span class="ws-name">{t('catalog.workspaceOrganize')}</span>
      </button>
    {/if}
  </div>
{/if}

<LibraryWorkspaceDeleteModal workspace={confirmDelete} onclose={() => (confirmDelete = null)} />
<LibraryWorkspaceTransferModal task={transfer} onclose={() => (transfer = null)} />

<style>
  .ws-switch {
    display: inline-flex;
    align-items: center;
  }

  .ws-switch-label {
    max-width: 14rem;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ws-panel {
    position: fixed;
    z-index: calc(var(--z-float) + 2);
    display: flex;
    flex-direction: column;
    min-width: 16rem;
    max-width: 24rem;
    max-height: 70vh;
    padding: var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  .ws-panel > .ws-row {
    flex: none;
  }

  /* The one part that gives way: what is above and below it stays in view. */
  .ws-list {
    flex: 0 1 auto;
    min-height: 0;
    overflow-y: auto;
  }

  .ws-search {
    padding: var(--space-2xs) 0;
  }

  .ws-none {
    margin: 0;
    padding: var(--space-2xs) var(--space-xs);
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.2 var(--mono);
  }

  .ws-line {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    border-radius: var(--radius-sm);
  }

  .ws-line.menu-target {
    background: var(--surface-hover);
  }

  .ws-row {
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
    font: 500 var(--fs-xs) / 1.2 var(--mono);
    text-align: left;
    cursor: pointer;
  }

  .ws-row:hover,
  .ws-row:focus-visible {
    background: var(--surface-hover);
    outline: none;
  }

  .ws-row.selected {
    color: var(--primary);
  }

  .ws-mark {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-md);
  }

  .ws-dot {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: var(--primary);
  }

  .ws-facts {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    margin-left: auto;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .ws-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ws-gear {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .ws-gear:hover,
  .ws-gear:focus-visible {
    color: var(--text-bright);
    outline: none;
  }

  .ws-sep {
    height: 1px;
    margin: var(--space-2xs) 0;
    background: var(--border);
  }

  .ws-new {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs);
  }

</style>
