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
  import CollectionGlyph from '../atoms/CollectionGlyph.svelte';
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import { closeContextMenu, contextMenu } from '../lib/context-menu.svelte.js';
  import { menuReveal } from '../lib/menu-reveal.js';
  import { portal } from '../lib/portal.js';
  import { formatShortcut, listActions, subscribeShortcuts } from '../lib/shortcut-bridge.js';

  const EDGE = 8;
  const FOCUSABLE = '.ctx-row:not(:disabled), .ctx-chip';

  let panel = $state(null);
  let left = $state(0);
  let top = $state(0);
  let origin = $state('left top');
  let placed = $state(false);
  let bindings = $state(new Map());

  const hasIcons = $derived(contextMenu.rows.some((row) => row.icon || row.glyph || row.selected));

  // A chip row can hold a longer list behind its "more" button; it opens in
  // place, the menu stays up, and a new menu starts folded again.
  let expandedRows = $state(new Set());
  $effect(() => {
    void contextMenu.rows;
    expandedRows = new Set();
  });
  const chipsOpen = (row) => Boolean(row.moreOpen || expandedRows.has(row.id));
  const chipItems = (row) => (row.more && chipsOpen(row) ? [...row.items, ...row.more] : row.items);

  $effect(() =>
    subscribeShortcuts(() => {
      bindings = new Map(
        listActions({ includeHidden: true }).map((action) => [action.id, action.shortcut]),
      );
    }),
  );

  function hintFor(row) {
    return row.shortcut ? formatShortcut(bindings.get(row.shortcut)) : '';
  }

  // Height a folded chip row will add once its "more" opens. The menu is placed
  // for its open size from the start, so expanding never moves it.
  function reservedGrowth() {
    let growth = 0;
    for (const row of contextMenu.rows) {
      if (row.kind !== 'chips' || !row.more || chipsOpen(row)) continue;
      const section = panel.querySelector(`[data-chips="${row.id}"]`);
      const grid = section?.querySelector('.ctx-chips-grid');
      const chip = grid?.querySelector('.ctx-chip');
      if (!grid || !chip) continue;
      const style = getComputedStyle(grid);
      const columns = style.gridTemplateColumns.split(' ').length || 1;
      const gap = parseFloat(style.rowGap) || 0;
      const added = Math.ceil((row.items.length + row.more.length) / columns) - Math.ceil(row.items.length / columns);
      const button = section.querySelector('.ctx-chips-more');
      const buttonSpace = button ? button.offsetHeight + (parseFloat(getComputedStyle(section).rowGap) || 0) : 0;
      growth += Math.max(0, added * (chip.offsetHeight + gap) - buttonSpace);
    }
    return growth;
  }

  function place() {
    if (!panel) return;
    const box = panel.getBoundingClientRect();
    const height = box.height + reservedGrowth();
    const flipX = contextMenu.x + box.width + EDGE > window.innerWidth;
    const flipY = contextMenu.y + height + EDGE > window.innerHeight;
    left = flipX
      ? Math.max(EDGE, contextMenu.x - box.width)
      : Math.min(contextMenu.x, window.innerWidth - box.width - EDGE);
    top = flipY
      ? Math.max(EDGE, contextMenu.y - height)
      : Math.min(contextMenu.y, window.innerHeight - height - EDGE);
    origin = `${flipX ? 'right' : 'left'} ${flipY ? 'bottom' : 'top'}`;
    placed = true;
  }

  $effect(() => {
    if (!contextMenu.open) {
      placed = false;
      return;
    }
    void contextMenu.rows;
    void contextMenu.x;
    void contextMenu.y;
    place();
  });

  $effect(() => {
    if (!contextMenu.open || !panel) return;
    const previous = document.activeElement;
    panel.focus({ preventScroll: true });
    return () => {
      if (previous?.isConnected && !document.activeElement?.closest?.('[role="dialog"]')) {
        previous.focus({ preventScroll: true });
      }
    };
  });

  $effect(() => {
    if (!contextMenu.open) return;
    const outside = (event) => {
      if (!panel?.contains(event.target)) closeContextMenu();
    };
    window.addEventListener('pointerdown', outside, true);
    window.addEventListener('contextmenu', outside, true);
    window.addEventListener('scroll', outside, true);
    window.addEventListener('resize', closeContextMenu);
    window.addEventListener('blur', closeContextMenu);
    return () => {
      window.removeEventListener('pointerdown', outside, true);
      window.removeEventListener('contextmenu', outside, true);
      window.removeEventListener('scroll', outside, true);
      window.removeEventListener('resize', closeContextMenu);
      window.removeEventListener('blur', closeContextMenu);
    };
  });

  function moveFocus(step) {
    const items = [...(panel?.querySelectorAll(FOCUSABLE) ?? [])];
    if (!items.length) return;
    const current = items.indexOf(document.activeElement);
    const next = current < 0 ? (step > 0 ? 0 : items.length - 1) : current + step;
    items[(next + items.length) % items.length].focus();
  }

  function focusEdge(last) {
    const items = [...(panel?.querySelectorAll(FOCUSABLE) ?? [])];
    items[last ? items.length - 1 : 0]?.focus();
  }

  function onKeydown(event) {
    if (event.key === 'ArrowDown') moveFocus(1);
    else if (event.key === 'ArrowUp') moveFocus(-1);
    else if (event.key === 'Home') focusEdge(false);
    else if (event.key === 'End') focusEdge(true);
    else if (event.key === 'Escape' || event.key === 'Tab') closeContextMenu();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  function select(row) {
    closeContextMenu();
    row.onselect?.();
  }

  function pick(row, item) {
    closeContextMenu();
    row.onpick?.(item.key || null);
  }
</script>

{#if contextMenu.open}
  <div
    bind:this={panel}
    use:portal
    class="ctx-menu"
    class:with-icons={hasIcons}
    role="menu"
    tabindex="-1"
    style:left={`${left}px`}
    style:top={`${top}px`}
    style:transform-origin={origin}
    style:visibility={placed ? 'visible' : 'hidden'}
    onkeydown={onKeydown}
    transition:menuReveal={{ origin: null, enter: false }}
  >
    {#each contextMenu.rows as row, index (row.separator ? `sep-${index}` : row.id)}
      {#if row.separator}
        <div class="ctx-sep" role="separator"></div>
      {:else if row.kind === 'chips'}
        <div class="ctx-chips" role="group" aria-label={row.label} data-chips={row.id}>
          <span class="ctx-chips-head">{row.label}</span>
          <div class="ctx-chips-grid">
            {#each chipItems(row) as item (item.key)}
              <button
                type="button"
                class="ctx-chip"
                class:selected={item.selected}
                aria-label={item.label}
                aria-pressed={item.selected}
                title={item.label}
                onclick={() => pick(row, item)}
              >
                {#if item.glyph}
                  <GradingGlyph
                    kind={item.glyph.kind}
                    value={item.glyph.value}
                    tone={item.glyph.tone}
                    size={13}
                  />
                {:else if item.token}
                  <span class="ctx-swatch" style:background={item.token}></span>
                {:else if item.text}
                  <span class="ctx-chip-text">{item.text}</span>
                {:else if item.icon}
                  <CollectionGlyph slug={item.icon} size={12} />
                {:else}
                  <MenuIcon name="unflag" size={13} />
                {/if}
              </button>
            {/each}
          </div>
          {#if row.more && !chipsOpen(row)}
            <button
              type="button"
              class="ctx-chips-more"
              onclick={() => (expandedRows = new Set([...expandedRows, row.id]))}
            >{row.moreLabel}</button>
          {/if}
        </div>
      {:else}
        <button
          type="button"
          class="ctx-row"
          class:danger={row.danger}
          role="menuitem"
          disabled={Boolean(row.disabled)}
          title={row.disabled ? row.reason : null}
          aria-current={row.selected ? 'true' : null}
          onclick={() => select(row)}
        >
          {#if hasIcons}
            <span class="ctx-glyph">
              {#if row.selected}
                <MenuIcon name="check" />
              {:else if row.glyph}
                <row.glyph.component {...row.glyph.props} />
              {:else if row.icon}
                <MenuIcon name={row.icon} />
              {/if}
            </span>
          {/if}
          <span class="ctx-label">{row.label}</span>
          {#if hintFor(row)}
            <span class="ctx-hint">{hintFor(row)}</span>
          {/if}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .ctx-menu {
    position: fixed;
    z-index: calc(var(--z-modal) + 1);
    display: flex;
    min-width: calc(var(--space-xl) * 4);
    max-width: calc(var(--space-xl) * 9);
    max-height: calc(100vh - var(--space-md));
    flex-direction: column;
    padding: var(--space-3xs);
    overflow-y: auto;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  .ctx-menu:focus-visible {
    outline: none;
  }

  .ctx-row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }

  .with-icons .ctx-row {
    padding-left: var(--space-2xs);
  }

  .ctx-glyph {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    color: var(--text-muted);
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .ctx-label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-hint {
    flex: none;
    padding-left: var(--space-sm);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .ctx-row:hover:not(:disabled),
  .ctx-row:focus-visible {
    background: var(--surface-hover);
    color: var(--text-bright);
    outline: none;
  }

  .ctx-row:hover:not(:disabled) .ctx-glyph,
  .ctx-row:focus-visible .ctx-glyph {
    color: var(--text-bright);
  }

  .ctx-row:hover:not(:disabled) .ctx-hint,
  .ctx-row:focus-visible .ctx-hint {
    color: var(--text);
  }

  .ctx-row:active:not(:disabled) {
    background: var(--surface-glint-strong);
  }

  .ctx-row:disabled {
    color: var(--text-muted);
    cursor: default;
    opacity: 0.55;
  }

  .ctx-row.danger {
    color: var(--danger);
  }

  .ctx-row.danger .ctx-glyph {
    color: var(--danger);
  }

  .ctx-row.danger:hover:not(:disabled),
  .ctx-row.danger:focus-visible {
    background: var(--danger-bg);
    color: var(--danger);
  }

  .ctx-row.danger:hover:not(:disabled) .ctx-glyph,
  .ctx-row.danger:focus-visible .ctx-glyph {
    color: var(--danger);
  }

  .ctx-sep {
    margin: var(--space-3xs) var(--space-2xs);
    border-top: 1px solid var(--border);
  }

  .ctx-chips {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-xs);
  }

  .ctx-chips-head {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .ctx-chips-grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: var(--space-3xs);
  }

  .ctx-chips-more {
    justify-self: start;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
  }

  .ctx-chips-more:hover,
  .ctx-chips-more:focus-visible {
    color: var(--primary);
    outline: none;
  }

  .ctx-chip {
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .ctx-chip:hover,
  .ctx-chip:focus-visible {
    border-color: var(--border-light);
    background: var(--surface-hover);
    color: var(--text-bright);
    outline: none;
  }

  .ctx-chip.selected {
    border-color: var(--primary);
    color: var(--text-bright);
  }

  .ctx-swatch {
    display: block;
    width: var(--space-sm);
    height: var(--space-sm);
    border-radius: var(--radius-pill);
  }

  .ctx-chip-text {
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }
</style>
