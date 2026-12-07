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
  import SidebarTree from './SidebarTree.svelte';
  import CollectionGlyph from '../atoms/CollectionGlyph.svelte';
  import CountChip from '../atoms/CountChip.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import { reveal } from '../lib/motion-transitions.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';
  import { collectionColorToken } from '../lib/collection-style.js';
  import { consumeDragClick, reorderDrag } from '../lib/library/sidebar-reorder.svelte.js';
  import { consumeDndClick, dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';

  let {
    node,
    depth = 0,
    selectedKey = null,
    selectedKeys = [],
    openPath = [],
    onopenchange,
    onselect,
    onaction,
    onreorder,
    ondrag,
    dropKey,
    busy,
    contextRows,
    actionLabel = '',
    icon = null,
    markedKey = null,
    markLabel = '',
    checkedKeys = null,
    // With `oncheck` the tick is a control of its own beside the row, and a
    // click on the row never ticks; `partialKeys` mark rows holding ticked ones.
    oncheck,
    partialKeys = [],
    badge,
    dots = null,
  } = $props();
  const checked = $derived(Boolean(checkedKeys?.includes(node.key)));
  const partial = $derived(!checked && partialKeys.includes(node.key));
  const ICON_SIZE = 11;
  const open = $derived(openPath.includes(node.key));
  const colorToken = $derived(collectionColorToken(node.color));
  const reorderable = $derived(Boolean(onreorder));
  const dragging = $derived(reorderable && reorderDrag.key === node.key);
  const dropEdge = $derived(
    reorderable && reorderDrag.key && reorderDrag.overKey === node.key ? reorderDrag.edge : '',
  );
  const dndKey = $derived(dropKey ? dropKey(node) : null);
  const dropHover = $derived(Boolean(dndKey) && libraryDrag.overKey === dndKey);
  const rowBusy = $derived(Boolean(busy?.(node)));

  function toggleOpen() {
    onopenchange?.(open ? openPath.filter((key) => key !== node.key) : [...openPath, node.key]);
  }

  function activate(event) {
    if (consumeDragClick() || consumeDndClick()) return;
    onselect?.(node, event);
  }
</script>

<div class="tree-node">
  <div class="tree-row">
    {#if node.children?.length}
      <button
        class="tree-toggle"
        class:open
        aria-label={node.label}
        aria-expanded={open}
        onclick={toggleOpen}
      >
        <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
          <path d="M2 1l4 3-4 3z" fill="currentColor" />
        </svg>
      </button>
    {:else}
      <span class="tree-spacer"></span>
    {/if}
    <button
      class="tree-label"
      class:active={node.key === selectedKey || selectedKeys.includes(node.key)}
      class:root={depth === 0}
      class:volume={depth === 0 && icon === 'folder'}
      class:nested={depth > 0}
      class:dragging
      class:drop-before={dropEdge === 'before'}
      class:drop-after={dropEdge === 'after'}
      class:drop-hover={dropHover}
      class:busy={rowBusy}
      class:error={Boolean(node.queryError)}
      title={typeof busy?.(node) === 'string' ? busy(node) : node.queryError || node.title || node.path}
      data-tree-key={reorderable ? node.key : null}
      onclick={activate}
      onpointerdown={(event) => {
        onreorder?.(event, node);
        ondrag?.(event, node);
      }}
      use:dndTarget={dndKey ? { key: dndKey, label: node.label } : null}
      use:contextTarget={() => contextRows?.(node)}
    >
      {#if icon}
        <!-- A chosen colour tints the glyph itself rather than adding a dot beside it. -->
        <span class="tree-icon" style:color={colorToken}>
          {#if icon === 'collection'}
            <CollectionGlyph slug={node.icon} size={12} smart={node.kind === 'smart'} />
          {:else}
            <FolderIcon size={ICON_SIZE} />
          {/if}
        </span>
      {/if}
      <span class="tree-name">{node.label}</span>
      <span class="tree-chips">
        {#if checkedKeys && !oncheck}
          <span class="tree-check" class:on={checked} aria-hidden="true">
            <svg viewBox="0 0 16 16" width={ICON_SIZE} height={ICON_SIZE}>
              <path d="m3.5 8.5 3 3 6-7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </span>
        {/if}
        {#if markedKey && node.key === markedKey}
          <span class="tree-mark" title={markLabel} aria-label={markLabel}>
            <svg viewBox="0 0 24 24" width={ICON_SIZE} height={ICON_SIZE} aria-hidden="true">
              <circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="2" />
              <circle cx="12" cy="12" r="3" fill="currentColor" />
            </svg>
          </span>
        {/if}
        {#each dots?.(node) ?? [] as dot (dot.key)}
          <span
            class="tree-dot"
            role="button"
            tabindex="-1"
            title={dot.title}
            aria-label={dot.title}
            style:background={dot.color}
            onclick={(event) => {
              event.stopPropagation();
              dot.onclick?.();
            }}
            onkeydown={() => {}}
          ></span>
        {/each}
        {#if badge}{@render badge(node)}{/if}
        <!-- A node that counts no photos says so with null. -->
        {#if node.count !== null}<CountChip value={node.count ?? 0} icon="photo" />{/if}
      </span>
    </button>
    {#if oncheck}
      <button
        type="button"
        class="tree-check"
        class:on={checked}
        class:partial
        aria-pressed={checked}
        aria-label={node.label}
        onclick={() => oncheck(node)}
      >
        <svg viewBox="0 0 16 16" width={ICON_SIZE} height={ICON_SIZE} aria-hidden="true">
          {#if partial}
            <path d="M4 8h8" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
          {:else}
            <path d="m3.5 8.5 3 3 6-7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
          {/if}
        </svg>
      </button>
    {/if}
    {#if onaction}
      <button
        class="tree-action"
        aria-label={actionLabel}
        onclick={(event) => {
          event.stopPropagation();
          onaction(node);
        }}
      >
        <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
          <path
            d="M3 13l1-4 7-7 3 3-7 7-4 1z"
            fill="none"
            stroke="currentColor"
            stroke-width="1.4"
          />
        </svg>
      </button>
    {/if}
  </div>
  {#if open && node.children?.length}
    <div
      class="tree-children"
      transition:reveal
    >
      {#each node.children as child (child.key)}
        <SidebarTree
          node={child}
          depth={depth + 1}
          {selectedKey}
          {selectedKeys}
          {openPath}
          {onopenchange}
          {onselect}
          {onaction}
          {onreorder}
          {ondrag}
          {dropKey}
          {busy}
          {contextRows}
          {actionLabel}
          {icon}
          {markedKey}
          {markLabel}
          {checkedKeys}
          {oncheck}
          {partialKeys}
          {dots}
        />
      {/each}
    </div>
  {/if}
</div>

<style>
  .tree-node {
    min-width: 0;
  }

  .tree-row {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .tree-chips {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
  }

  .tree-dot {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
    border-radius: var(--radius-pill);
    background: var(--border-light);
    cursor: pointer;
  }

  .tree-dot:hover {
    outline: 1px solid var(--text-bright);
    outline-offset: 1px;
  }

  .tree-mark {
    display: inline-flex;
    color: var(--primary);
  }

  /* A tick box on every row of a checkable tree, filled when it is on. */
  .tree-check {
    display: inline-flex;
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    color: transparent;
  }

  .tree-check.on {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--primary-contrast);
  }

  button.tree-check {
    position: relative;
    flex: none;
    padding: 0;
    background: transparent;
    cursor: pointer;
  }

  /* 24 px hit areas (WCAG 2.5.8) drawn by nothing: they grow toward the empty
     side of the row (the indent for the toggle, the panel edge for the tick
     box) so they never take clicks from the name between them. */
  button.tree-check::before,
  .tree-toggle::before {
    content: "";
    position: absolute;
  }
  button.tree-check::before {
    inset: -5.5px -9px -5.5px -2px;
  }
  .tree-toggle::before {
    inset: -4px -2px -4px -10px;
  }

  button.tree-check:hover {
    border-color: var(--text-muted);
  }

  button.tree-check.on:hover {
    border-color: var(--primary);
  }

  .tree-check.partial {
    border-color: var(--primary);
    color: var(--primary);
  }

  .tree-toggle {
    position: relative;
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-sm);
    height: var(--space-md);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  /* The arrow turns, not the button: a turned button would turn its hit area. */
  .tree-toggle svg {
    transition: transform var(--dur-press) var(--ease-out);
  }

  .tree-toggle.open svg {
    transform: rotate(90deg) scale(1.05);
  }

  .tree-toggle:hover {
    background: var(--surface-hover);
    color: var(--text);
  }

  .tree-spacer {
    flex: none;
    width: var(--space-sm);
  }

  .tree-label {
    position: relative;
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-3xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: 500 var(--lib-sidebar-fs-row) / 1.2 var(--mono);
    text-align: left;
    cursor: pointer;
    touch-action: none;
  }

  .tree-label.dragging {
    opacity: 0.5;
  }

  .tree-label.drop-hover {
    background: var(--primary-bg);
    outline: 1px solid var(--primary);
    outline-offset: -1px;
  }

  .tree-label.busy {
    opacity: 0.5;
    cursor: wait;
  }

  .tree-label.drop-before::after,
  .tree-label.drop-after::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    height: var(--space-3xs);
    border-radius: var(--radius-pill);
    background: var(--primary);
    pointer-events: none;
  }

  .tree-label.drop-before::after {
    top: 0;
  }

  .tree-label.drop-after::after {
    bottom: 0;
  }

  .tree-label.root {
    font-weight: 600;
  }

  .tree-label.volume {
    padding-bottom: var(--space-xs);
    font-size: var(--lib-sidebar-fs-volume);
  }

  .tree-label.nested {
    color: var(--text-muted);
  }

  .tree-label:hover {
    background: var(--surface-hover);
  }

  .tree-label.active {
    background: var(--primary-bg);
    color: var(--text-bright);
  }

  .tree-label.error {
    color: var(--error);
  }

  .tree-icon {
    display: inline-flex;
    flex: none;
    align-items: center;
    color: var(--text-muted);
  }

  .tree-label.active .tree-icon {
    color: var(--primary);
  }

  /* A name the user or the disk gave keeps its own case. */
  .tree-name {
    flex: 1;
    text-transform: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tree-action {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    visibility: hidden;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .tree-row:hover .tree-action,
  .tree-row:focus-within .tree-action {
    visibility: visible;
    opacity: 1;
  }

  .tree-action:hover {
    color: var(--text-bright);
  }

  .tree-children {
    display: flex;
    flex-direction: column;
    margin-left: var(--space-3xs);
    padding-left: var(--space-3xs);
    overflow: hidden;
  }
</style>
