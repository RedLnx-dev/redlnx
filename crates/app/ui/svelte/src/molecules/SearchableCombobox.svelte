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
  import { onDestroy, onMount, tick } from 'svelte';
  import { orderOptions } from '../lib/combobox-order.js';
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';

  let {
    id,
    options = [],
    value = '',
    defaultValue = '',
    placeholder = '',
    searchPlaceholder = '',
    emptyLabel = '',
    selectedLabel = '',
    defaultLabel = '',
    footerLabel = '',
    footerCount = null,
    createLabel,
    preserveOrder = false,
    stacked = false,
    showGroupInValue = false,
    matchesSearch,
    onchange,
    onfooter,
    oncreate,
  } = $props();

  let open = $state(false);
  let query = $state('');
  let activeIndex = $state(0);
  let scrollTop = $state(0);
  let rowHeight = $state(28);
  let viewportHeight = $state(224);
  let root = $state(null);
  let panel = $state(null);
  let input = $state(null);
  let viewport = $state(null);

  $effect(() => {
    if (!open || !root || !panel) return;
    panel.style.minWidth = `${root.getBoundingClientRect().width}px`;
    return watchFloating(root, panel, 'bottom-start');
  });

  const ordered = $derived.by(() => {
    const selected = options.find((option) => option.value === value);
    const fallback = options.find((option) => option.value === defaultValue);
    const pinned = [];
    if (selected) pinned.push({ ...selected, group: selectedLabel || selected.group });
    if (fallback && fallback.value !== selected?.value) {
      pinned.push({ ...fallback, group: defaultLabel || fallback.group });
    }
    const pinnedValues = new Set(pinned.map((option) => option.value));
    const rest = orderOptions(
      options.filter((option) => !pinnedValues.has(option.value)),
      preserveOrder,
    );
    return [...pinned, ...rest];
  });

  const twoLine = $derived(options.some((option) => option.meta));

  const filtered = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase();
    if (!needle) return ordered;
    if (matchesSearch) return ordered.filter((option) => matchesSearch(option, query));
    return ordered.filter((option) =>
      `${option.group} ${option.label} ${option.meta ?? ''}`.toLocaleLowerCase().includes(needle),
    );
  });

  const rows = $derived.by(() => {
    const result = [];
    let group = null;
    for (const option of filtered) {
      if (option.group !== group) {
        group = option.group;
        if (group) result.push({ type: 'group', key: `group:${group}`, label: group });
      }
      result.push({ type: 'option', key: `option:${option.value}`, option });
    }
    return result;
  });

  // The typed name, offered for creation when no option is called exactly that.
  const createName = $derived.by(() => {
    const name = query.trim();
    const needle = name.toLocaleLowerCase();
    if (!oncreate || !name) return '';
    return options.some((option) => option.label?.toLocaleLowerCase() === needle) ? '' : name;
  });

  const selected = $derived(options.find((option) => option.value === value));
  const optionRows = $derived(rows.filter((row) => row.type === 'option'));
  const start = $derived(Math.max(0, Math.floor(scrollTop / rowHeight) - 6));
  const visibleCount = $derived(Math.ceil(viewportHeight / rowHeight) + 12);
  const visibleRows = $derived(rows.slice(start, start + visibleCount));

  function position(node, geometry) {
    node.style.transform = `translateY(${geometry.index * geometry.size}px)`;
    return {
      update(nextGeometry) {
        node.style.transform = `translateY(${nextGeometry.index * nextGeometry.size}px)`;
      },
    };
  }

  function totalHeight(node, geometry) {
    node.style.height = `${geometry.count * geometry.size}px`;
    return {
      update(nextGeometry) {
        node.style.height = `${nextGeometry.count * nextGeometry.size}px`;
      },
    };
  }

  function openList() {
    open = true;
    query = '';
    scrollTop = 0;
    activeIndex = Math.max(0, optionRows.findIndex((row) => row.option.value === value));
    tick().then(() => {
      input?.focus();
      revealSelected();
    });
  }

  function revealSelected() {
    const rowIndex = rows.findIndex((row) => row.type === 'option' && row.option.value === value);
    if (rowIndex < 0) return;
    scrollTop = Math.max(0, rowIndex * rowHeight - (viewportHeight - rowHeight) / 2);
    viewport?.scrollTo({ top: scrollTop });
    tick().then(() =>
      viewport?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }),
    );
  }

  function closeList() {
    open = false;
    query = '';
  }

  function choose(option) {
    onchange?.(option.value);
    closeList();
  }

  function create() {
    oncreate(createName);
    closeList();
  }

  function moveActive(delta) {
    if (!open) {
      openList();
      return;
    }
    if (!optionRows.length) return;
    activeIndex = Math.min(optionRows.length - 1, Math.max(0, activeIndex + delta));
    const target = optionRows[activeIndex]?.option;
    const rowIndex = rows.findIndex((row) => row.type === 'option' && row.option.value === target?.value);
    // Arrow-key navigation: the list follows at once, never animated.
    if (rowIndex >= 0) viewport?.scrollTo({ top: rowIndex * rowHeight });
  }

  function onKeydown(event) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      moveActive(event.key === 'ArrowDown' ? 1 : -1);
    } else if (event.key === 'Enter' && open) {
      event.preventDefault();
      const target = optionRows[activeIndex]?.option;
      if (target) choose(target);
      else if (createName) create();
    } else if (event.key === 'Escape' && open) {
      event.preventDefault();
      closeList();
    }
  }

  function onDocumentPointerDown(event) {
    if (open && !root?.contains(event.target) && !panel?.contains(event.target)) closeList();
  }

  function measure(node) {
    const resize = new ResizeObserver(() => {
      viewportHeight = node.clientHeight;
      const option = node.querySelector('[role="option"]');
      if (option) rowHeight = option.getBoundingClientRect().height || rowHeight;
    });
    resize.observe(node);
    return { destroy: () => resize.disconnect() };
  }

  function onDocumentDragEnter() {
    if (open) closeList();
  }

  onMount(() => {
    document.addEventListener('pointerdown', onDocumentPointerDown);
    window.addEventListener('dragenter', onDocumentDragEnter);
  });
  onDestroy(() => {
    document.removeEventListener('pointerdown', onDocumentPointerDown);
    window.removeEventListener('dragenter', onDocumentDragEnter);
  });
</script>

<svelte:window onkeydown={(event) => {
  if (root?.contains(event.target) || panel?.contains(event.target)) onKeydown(event);
}} />

<div
  class="combo"
  bind:this={root}
  style:--combo-row-h={twoLine ? 'calc(var(--space-xl) * 1.35)' : null}
>
  <button
    type="button"
    class="combo-trigger"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={id}
    onclick={() => (open ? closeList() : openList())}
  >
    <span class="combo-value" class:stacked>
      {#if showGroupInValue ? selected?.group : selected?.meta}<small class="combo-value-path"
          >{showGroupInValue ? selected.group : selected.meta}{stacked ? '' : ' /'}</small
        >{/if}
      <span class="combo-value-text">{selected?.label ?? placeholder}</span>
    </span>
    <svg viewBox="0 0 10 6" width="10" height="6" aria-hidden="true">
      <path d="M1 1l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" />
    </svg>
  </button>
  {#if open}
    <div
      class="combo-popover"
      bind:this={panel}
      use:portal
      style:--combo-row-h={twoLine ? 'calc(var(--space-xl) * 1.35)' : null}
    >
      <div class="combo-search-row">
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <circle cx="7" cy="7" r="4.4" fill="none" stroke="currentColor" stroke-width="1.5" />
          <path d="M10.4 10.4L14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
        </svg>
      <input
        bind:this={input}
        class="combo-search"
        type="search"
        bind:value={query}
        placeholder={searchPlaceholder}
        aria-label={searchPlaceholder}
        autocomplete="off"
        spellcheck={false}
        oninput={() => {
          activeIndex = 0;
          viewport?.scrollTo({ top: 0 });
        }}
      />
      </div>
      <div
        bind:this={viewport}
        use:measure
        class="combo-viewport"
        style:height={`calc(${Math.min(Math.max(rows.length, 1), 11) * rowHeight}px + var(--space-3xs) * 2)`}
        id={id}
        role="listbox"
        tabindex="-1"
        onscroll={(event) => (scrollTop = event.currentTarget.scrollTop)}
      >
        {#if rows.length}
          <div class="combo-space" use:totalHeight={{ count: rows.length, size: rowHeight }}>
            {#each visibleRows as row, index (row.key)}
              <div class="combo-row" use:position={{ index: start + index, size: rowHeight }}>
                {#if row.type === 'group'}
                  <div class="combo-group">{row.label}</div>
                {:else}
                  <button
                    type="button"
                    role="option"
                    aria-selected={row.option.value === value}
                    class:active={row.option.value === optionRows[activeIndex]?.option.value}
                    class:selected={row.option.value === value}
                    onpointermove={() =>
                      (activeIndex = optionRows.findIndex(
                        (candidate) => candidate.option.value === row.option.value,
                      ))}
                    onclick={() => choose(row.option)}
                  >
                    <span class="combo-text">
                      <span class="combo-label">{row.option.label}</span>
                      {#if row.option.meta}<small class="combo-meta">{row.option.meta}</small>{/if}
                    </span>
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        {:else}
          <div class="combo-empty">{emptyLabel}</div>
        {/if}
      </div>
      {#if createName}
        <button type="button" class="combo-footer" onclick={create}>{createLabel(createName)}</button>
      {/if}
      {#if footerLabel}
        <button type="button" class="combo-footer" onclick={() => onfooter?.()}>
          {footerLabel}
          {#if footerCount !== null}<small class="combo-footer-count">({footerCount.toLocaleString()})</small>{/if}
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .combo {
    position: relative;
    min-width: 0;
  }

  .combo-trigger {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    width: 100%;
    min-width: 0;
    min-height: var(--space-xl);
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text);
    font-size: var(--fs-xs);
    /* Values are names, not commands: no inherited button capitals. */
    text-transform: none;
    letter-spacing: var(--track-tight);
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }

  .combo-trigger:hover,
  .combo-trigger[aria-expanded='true'] {
    border-color: var(--border-light);
  }

  .combo-trigger:focus-visible,
  .combo-search-row:focus-within {
    outline: 1px solid var(--primary);
    outline-offset: 1px;
  }

  .combo-search:focus-visible {
    outline: none;
  }

  .combo-value {
    display: flex;
    align-items: baseline;
    gap: var(--space-3xs);
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }

  .combo-value-path {
    flex: 0 1 auto;
    max-width: 42%;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    text-align: left;
    text-overflow: ellipsis;
    text-transform: uppercase;
  }

  .combo-value-text {
    flex: 0 1 auto;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .combo-value.stacked {
    flex: 1 1 auto;
    flex-direction: column-reverse;
    align-items: flex-start;
    white-space: normal;
    text-align: left;
  }
  .stacked .combo-value-path {
    max-width: 100%;
    white-space: nowrap;
    direction: ltr;
    text-transform: none;
  }
  .stacked .combo-value-text {
    overflow-wrap: anywhere;
  }

  .combo-popover {
    position: fixed;
    /* The panel is portalled to <body>, so it competes with whatever scrim is
       on screen. At --z-float it hid behind every modal overlay (those sit at
       --z-float + 1 or --z-modal) and the list read as "the select won't
       open". One rung over --z-modal, still below toasts. */
    z-index: calc(var(--z-modal) + 1);
    inset: auto;
    display: grid;
    gap: var(--space-2xs);
    max-width: min(calc(var(--space-xl) * 16), calc(100vw - var(--space-md)));
    max-height: calc(100vh - var(--space-md));
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: max-content;
    padding: var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  .combo-search-row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-xs);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-muted);
  }

  .combo-search-row svg {
    flex: none;
  }

  .combo-search {
    width: 100%;
    min-width: 0;
    padding: var(--space-2xs) 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .combo-viewport {
    position: relative;
    /* The height is set on the element: as tall as its rows, eleven at most,
       so a short list leaves no empty panel. */
    min-height: 0;
    max-height: 100%;
    overflow-y: auto;
  }

  .combo-space {
    position: relative;
  }

  .combo-row {
    position: absolute;
    inset: 0 0 auto;
    height: var(--combo-row-h, var(--space-xl));
    padding: var(--space-3xs) 0;
  }

  .combo-row button,
  .combo-group {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    width: 100%;
    height: 100%;
    padding: 0 var(--space-xs);
  }

  .combo-row button {
    justify-content: space-between;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: 500 var(--fs-xs) / 1.3 var(--mono);
    letter-spacing: var(--track-tight);
    text-align: left;
    text-transform: none;
    cursor: pointer;
  }

  .combo-row button:hover,
  .combo-row button.active {
    background: var(--bg-subtle);
  }

  /* The current value is marked by its text alone: no fill, no edge. */
  .combo-row button.selected {
    color: var(--primary);
    font-weight: 700;
  }

  .combo-row span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .combo-text {
    display: grid;
    align-content: center;
    min-width: 0;
    gap: 0;
  }

  .combo-meta {
    direction: rtl;
    text-align: left;
    unicode-bidi: plaintext;
  }

  .combo-row small,
  .combo-group {
    overflow: hidden;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1.6 var(--mono);
    letter-spacing: var(--track-wide);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .combo-row small {
    flex: none;
  }

  .combo-group {
    align-items: flex-end;
    padding-bottom: var(--space-3xs);
  }

  .combo-empty {
    padding: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-align: center;
  }

  .combo-footer {
    width: 100%;
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--primary);
    font-size: var(--fs-xs);
    text-align: left;
    text-transform: none;
    cursor: pointer;
  }

  .combo-footer:has(.combo-footer-count) {
    display: flex;
    align-items: baseline;
    justify-content: flex-end;
    gap: var(--space-3xs);
  }

  .combo-footer-count {
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    font-variant-numeric: tabular-nums;
  }

  .combo-footer:hover,
  .combo-footer:focus-visible {
    background: var(--bg-subtle);
    outline: none;
  }
</style>
