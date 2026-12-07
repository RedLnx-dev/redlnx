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
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import SidebarTree from './SidebarTree.svelte';
  import { t } from '../lib/library-bridge.js';

  // The catalog's folders, collections and workspaces as the library sidebar
  // draws them, for the pages that take their photos from it: Train ticks
  // them (`checkedKeys`), Export picks one (`selectedKey`), with what was last
  // worked on above (`recent`). `ondrag(section, event, node)` lets a page drag
  // a row onto its own drop targets. With `oncheck(section, node)` only the
  // tick ticks: a click on a row opens or closes it, and rows holding ticked
  // ones are marked (`partialKeys`). `picked` lists the ticked rows flat on
  // top (each with its `section`), and `onclear` unticks them all.
  let {
    folders = [],
    collections = [],
    workspaces = [],
    recent = [],
    picked = [],
    checkedKeys = null,
    partialKeys = [],
    selectedKey = '',
    onselect,
    oncheck,
    onclear,
    ondrag,
    actions,
  } = $props();

  function toggleOpen(node) {
    if (!node.children?.length) return;
    openPath = openPath.includes(node.key) ? openPath.filter((key) => key !== node.key) : [...openPath, node.key];
  }

  const SECTIONS = $derived(
    [
      picked.length && ['picked', 'train.sourcePicked', 'check', picked],
      recent.length && ['recent', 'post.exportRecent', 'time', recent],
      ['folder', 'catalog.sidebarFolders', 'folder', folders],
      ['collection', 'catalog.sidebarCollections', 'collection', collections],
      ['workspace', 'train.sourceWorkspaces', 'batch', workspaces],
    ].filter(Boolean),
  );

  let openSections = $state(['picked', 'recent', 'folder', 'collection', 'workspace']);
  let openPath = $state([]);

  function toggleSection(section) {
    openSections = openSections.includes(section)
      ? openSections.filter((open) => open !== section)
      : [...openSections, section];
  }
</script>

<aside class="sources-sidebar">
  {#if actions}<div class="sources-sidebar-actions">{@render actions()}</div>{/if}
  <div class="sources-sidebar-scroll">
    {#each SECTIONS as [section, labelKey, icon, nodes] (section)}
      <section class="sources-sidebar-section">
        <div class="sources-sidebar-headrow">
          <button
            type="button"
            class="sources-sidebar-toggle"
            class:open={openSections.includes(section)}
            aria-expanded={openSections.includes(section)}
            onclick={() => toggleSection(section)}
          >
            <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
              <path d="M2 1l4 3-4 3z" fill="currentColor" />
            </svg>
            <span class="sources-sidebar-icon"><MenuIcon name={icon} size={14} /></span>
            <span class="sources-sidebar-head">{t(labelKey)}</span>
          </button>
          {#if section === 'picked' && onclear}
            <button type="button" class="sources-sidebar-clear" onclick={onclear}>{t('train.clearAll')}</button>
          {/if}
        </div>
        {#if openSections.includes(section)}
          {#each nodes as node (node.key)}
            {@const kind = section === 'picked' ? node.section : section}
            <SidebarTree
              {node}
              {openPath}
              {checkedKeys}
              {selectedKey}
              icon={kind === 'folder' || kind === 'collection' ? kind : null}
              {partialKeys}
              onopenchange={(next) => (openPath = next)}
              onselect={oncheck ? toggleOpen : (target) => onselect?.(target.section || section, target)}
              oncheck={oncheck && ((target) => oncheck(target.section || section, target))}
              ondrag={ondrag && ((event, target) => ondrag(target.section || section, event, target))}
            />
          {/each}
        {/if}
      </section>
    {/each}
  </div>
</aside>

<style>
  .sources-sidebar {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-xs);
    height: 100%;
    min-width: 0;
    min-height: 0;
    padding: var(--space-xs);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .sources-sidebar-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }

  .sources-sidebar-scroll {
    display: flex;
    min-height: 0;
    flex: 1;
    flex-direction: column;
    gap: var(--space-md);
    overflow-x: hidden;
    overflow-y: auto;
  }

  .sources-sidebar-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .sources-sidebar-headrow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
  }

  .sources-sidebar-clear {
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    background: transparent;
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
  }

  .sources-sidebar-clear:hover {
    color: var(--text-bright);
  }

  .sources-sidebar-toggle {
    flex: 1;
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .sources-sidebar-toggle > svg {
    flex: none;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .sources-sidebar-toggle.open > svg {
    transform: rotate(90deg);
  }

  .sources-sidebar-toggle:hover {
    background: var(--surface-hover);
  }

  .sources-sidebar-icon {
    display: inline-flex;
    color: var(--primary);
  }

  .sources-sidebar-head {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
</style>
