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
  import ImportSourceNode from './ImportSourceNode.svelte';
  import BrandMark from '../atoms/BrandMark.svelte';
  import CountChip from '../atoms/CountChip.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import { t } from '../lib/library-bridge.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';
  import { importBrowse, toggleNode } from '../lib/library/import-browse.svelte.js';

  let { entry, selectedPath = '', onselect, contextRows } = $props();

  const ICON_SIZE = 11;
  const open = $derived(Boolean(importBrowse.expanded[entry.path]));
  const loading = $derived(Boolean(importBrowse.loading[entry.path]));
  const children = $derived(importBrowse.entries[entry.path] || []);
  const label = $derived(entry.kind === 'home' ? t('catalog.importHome') : entry.name);
</script>

<div class="src-node">
  <div class="src-row">
    {#if entry.hasChildren}
      <button
        class="src-toggle"
        class:open
        aria-expanded={open}
        aria-label={t('catalog.importExpand', { name: label })}
        onclick={() => toggleNode(entry.path)}
      >
        <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
          <path d="M2 1l4 3-4 3z" fill="currentColor" />
        </svg>
      </button>
    {:else}
      <span class="src-spacer"></span>
    {/if}
    <button
      class="src-label"
      class:active={selectedPath === entry.path}
      class:volume={entry.kind !== 'folder'}
      title={entry.path}
      onclick={() => onselect?.(entry.path)}
      use:contextTarget={() => contextRows?.(entry)}
    >
      <span class="src-icon" class:mark={entry.catalog} title={entry.catalog ? t('catalog.importSourceCatalog') : null}>
        {#if entry.catalog}<BrandMark />{:else}<FolderIcon size={ICON_SIZE} />{/if}
      </span>
      <span class="src-name" title={entry.path}>{label}{entry.kind === 'volume' ? ` (${entry.path})` : ''}</span>
      {#if entry.redlnxWork}
        <span class="src-work" title={t('catalog.importSourceWork')}><MenuIcon name="develop" size={ICON_SIZE} /></span>
      {/if}
      {#if entry.photoCount > 0}<CountChip value={entry.photoCount} />{/if}
    </button>
  </div>
  {#if open}
    <div class="src-children">
      {#if loading}
        <span class="src-loading"><Spinner size="var(--fs-sm)" label={t('catalog.importSource')} /></span>
      {:else}
        {#each children as child (child.path)}
          <ImportSourceNode entry={child} {selectedPath} {onselect} {contextRows} />
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .src-node {
    min-width: 0;
  }

  .src-row {
    display: flex;
    min-width: 0;
    align-items: center;
    gap: var(--space-3xs);
  }

  .src-toggle {
    display: inline-flex;
    flex: none;
    width: var(--space-md);
    height: var(--space-md);
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .src-toggle.open {
    transform: rotate(90deg);
  }

  .src-toggle:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .src-spacer {
    flex: none;
    width: var(--space-md);
  }

  .src-label {
    display: flex;
    flex: 1;
    min-width: 0;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    text-align: left;
    cursor: pointer;
  }

  .src-label.volume {
    color: var(--text);
  }

  .src-label:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .src-label.active {
    background: var(--primary-bg);
    color: var(--primary);
  }

  .src-icon {
    display: inline-flex;
    flex: none;
    align-items: center;
  }

  .src-icon.mark {
    width: var(--fs-sm);
    height: var(--fs-sm);
    color: var(--text-bright);
  }

  .src-work {
    display: inline-flex;
    flex: none;
    color: var(--primary);
  }

  .src-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .src-children {
    display: flex;
    flex-direction: column;
    margin-left: var(--space-3xs);
    padding-left: var(--space-2xs);
    border-left: 1px solid var(--border);
  }

  .src-loading {
    display: flex;
    align-items: center;
    padding: var(--space-2xs);
  }
</style>
