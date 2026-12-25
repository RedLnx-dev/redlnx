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
  import { tick } from 'svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import { DATE_PATTERNS, TIME_PATTERNS, captureClock, templateParts } from '../lib/export-filename.js';
  import { watchFloating } from '../lib/floating-layer.js';
  import { beginPointerDrag } from '../lib/pointer-drag.js';
  import { portal } from '../lib/portal.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';

  // A file name written as chips and free text: a chip stands for a token of
  // the template and moves, opens and goes away as one thing. The template
  // string stays the only state; every edit is an edit of it.
  let { tr, template = $bindable(''), tokens = [], sample = null, label = '', compact = false, exporting = false } = $props();

  const OPTIONS = { date: DATE_PATTERNS, time: TIME_PATTERNS };
  const SAMPLE_CLOCK = '2026-12-31T18:45:30';

  let field = $state(null);
  // Where the next chip goes, as a position in the template.
  let caret = $state(null);
  let opened = $state(-1);
  let layer = $state(null);
  let dragged = $state(-1);
  let drop = $state(null);

  // Text cells and chips take turns, so there is always a place to type.
  const cells = $derived.by(() => {
    const list = [{ text: '' }];
    for (const part of templateParts(template, exporting)) {
      if (part.token) list.push(part, { text: '' });
      else list[list.length - 1] = part;
    }
    let at = 0;
    return list.map((cell) => {
      const placed = { ...cell, at };
      at += cell.text.length;
      return placed;
    });
  });
  const open = $derived(cells[opened]?.token ? cells[opened] : null);

  $effect(() => {
    const anchor = field?.querySelector(`[data-cell="${opened}"]`);
    if (!open || !anchor || !layer) return;
    return watchFloating(anchor, layer, 'bottom-start');
  });

  // Escape closes the options, not the dialog the field is in.
  $effect(() => {
    if (!open) return;
    return registerShortcutHandler('global.dismiss', { when: () => opened >= 0, run: () => (opened = -1) });
  });

  const cellNode = (index) => field?.querySelector(`[data-cell="${index}"] :is(input, .chip-main)`);

  async function focusAt(position) {
    caret = position;
    await tick();
    const index = cells.findIndex((cell) => !cell.token && position <= cell.at + cell.text.length);
    const input = cellNode(index < 0 ? cells.length - 1 : index);
    input?.focus();
    input?.setSelectionRange?.(position - cells[index]?.at, position - cells[index]?.at);
  }

  function splice(from, to, text, at = from + text.length) {
    template = template.slice(0, from) + text + template.slice(to);
    opened = -1;
    void focusAt(at);
  }

  function insert(token) {
    const at = cells.some((cell) => !cell.token && caret !== null && cell.at <= caret && caret <= cell.at + cell.text.length)
      ? caret : template.length;
    splice(at, at, `{${token}}`);
  }

  const removeChip = (index) => splice(cells[index].at, cells[index].at + cells[index].text.length, '');

  function type(cell, event) {
    const { value, selectionStart } = event.currentTarget;
    splice(cell.at, cell.at + cell.text.length, value, cell.at + (selectionStart ?? value.length));
  }

  function setOption(cell, option) {
    const text = option ? `{${cell.token}:${option}}` : `{${cell.token}}`;
    template = template.slice(0, cell.at) + text + template.slice(cell.at + cell.text.length);
    caret = cell.at + text.length;
  }

  // The chip goes before the cell `to`; the text it leaves joins up.
  function moveChip(index, to) {
    const chip = cells[index];
    if (to === index || to === index + 1) return;
    const target = cells[to]?.at ?? template.length;
    const rest = template.slice(0, chip.at) + template.slice(chip.at + chip.text.length);
    const at = target > chip.at ? target - chip.text.length : target;
    template = rest.slice(0, at) + chip.text + rest.slice(at);
    opened = -1;
    void focusAt(at + chip.text.length);
  }

  // One step over the text or the chip next to it.
  function stepChip(index, forward) {
    const beside = index + (forward ? 1 : -1);
    const over = cells[beside]?.text ? beside : beside + (forward ? 1 : -1);
    if (!cells[over]) return;
    moveChip(index, forward ? over + 1 : over);
  }

  function textKey(index, event) {
    const { selectionStart, selectionEnd, value } = event.currentTarget;
    const atStart = selectionStart === 0 && selectionEnd === 0;
    const atEnd = selectionStart === value.length && selectionEnd === value.length;
    const back = event.key === 'Backspace' || event.key === 'ArrowLeft';
    if (!(back ? atStart : atEnd) || event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return;
    const beside = back ? index - 1 : index + 1;
    if (!cells[beside]) return;
    if (event.key === 'Backspace' || event.key === 'Delete') removeChip(beside);
    else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') cellNode(beside)?.focus();
    else return;
    event.preventDefault();
  }

  function chipKey(index, event) {
    const cell = cells[index];
    const forward = event.key === 'ArrowRight';
    if (event.key === 'Backspace' || event.key === 'Delete') removeChip(index);
    else if ((forward || event.key === 'ArrowLeft') && event.shiftKey) stepChip(index, forward);
    else if (forward || event.key === 'ArrowLeft') void focusAt(forward ? cell.at + cell.text.length : cell.at);
    else if (event.key === 'Escape' && opened === index) opened = -1;
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  // The cell the pointer would drop the chip before: the nearest edge on the
  // nearest line.
  function dropBefore({ clientX, clientY }) {
    let best = null;
    for (const node of field.querySelectorAll('[data-cell]')) {
      const box = node.getBoundingClientRect();
      const index = Number(node.dataset.cell);
      const line = Math.max(0, box.top - clientY, clientY - box.bottom) * 8;
      for (const [edge, to] of [[box.left, index], [box.right, index + 1]]) {
        const distance = line + Math.abs(clientX - edge);
        if (!best || distance < best.distance) best = { distance, to };
      }
    }
    return best?.to ?? null;
  }

  function dragChip(index, event) {
    if (event.target.closest('.chip-remove')) return;
    beginPointerDrag(event, {
      onstart: () => {
        dragged = index;
        opened = -1;
      },
      onmove: (motion) => (drop = dropBefore(motion)),
      onfinish: (end, { dragging, cancelled }) => {
        const to = drop;
        dragged = -1;
        drop = null;
        if (dragging && !cancelled && to !== null) moveChip(index, to);
        else if (!dragging && !cancelled && configurable(cells[index]?.token)) {
          opened = opened === index ? -1 : index;
        }
      },
    });
  }

  const configurable = (token) => token === 'n' || (!exporting && OPTIONS[token]);
  const counterOf = (option) => {
    const [digits, start] = String(option ?? '3').split(':').map(Number);
    return { digits, start: start || start === 0 ? start : 1 };
  };
  function setCounter(cell, change) {
    const { digits, start } = { ...counterOf(cell.option), ...change };
    const option = start === 1 ? (digits === 3 ? '' : String(digits)) : `${digits}:${start}`;
    setOption(cell, option);
  }
  const whole = (event, min, max) => Math.min(max, Math.max(min, Math.trunc(Number(event.currentTarget.value)) || min));

  function shown(cell) {
    if (cell.token === 'n') {
      const { digits, start } = counterOf(cell.option);
      return String(start).padStart(Math.min(9, digits), '0');
    }
    const patterns = OPTIONS[cell.token];
    return patterns ? captureClock(sample || SAMPLE_CLOCK, cell.option ?? patterns[0]) : '';
  }

  function closeOutside(event) {
    if (opened >= 0 && !layer?.contains(event.target) && !field?.contains(event.target)) opened = -1;
  }
</script>

<svelte:document onpointerdowncapture={closeOutside} />

<!-- A file name reads left to right in every language. -->
<div class="name-field" class:compact dir="ltr">
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
  <div
    class="name-cells"
    bind:this={field}
    role="group"
    aria-label={label || undefined}
    onclick={(event) => event.target === event.currentTarget && focusAt(template.length)}
  >
    {#each cells as cell, index (index)}
      {#if cell.token}
        <span class="chip" class:dragged={dragged === index} class:drop={drop === index} data-cell={index}>
          <button
            type="button"
            class="chip-main"
            aria-expanded={configurable(cell.token) ? opened === index : undefined}
            onpointerdown={(event) => dragChip(index, event)}
            onclick={(event) => {
              // A pointer opens the chip as it is released; this is the keyboard.
              if (event.detail === 0 && configurable(cell.token)) opened = opened === index ? -1 : index;
            }}
            onkeydown={(event) => chipKey(index, event)}
          >
            {tr(`nameTokens.${cell.token}`)}
            {#if shown(cell)}<small>{shown(cell)}</small>{/if}
          </button>
          <span class="chip-remove">
            <CloseButton label={tr('nameTokens.remove', { name: tr(`nameTokens.${cell.token}`) })} onclick={() => removeChip(index)} />
          </span>
        </span>
      {:else}
        <span class="cell-text" class:last={index === cells.length - 1} class:drop={drop === index} data-cell={index}>
          <span aria-hidden="true">{cell.text}</span>
          <input
            value={cell.text}
            aria-label={tr('nameTokens.text')}
            spellcheck="false"
            autocomplete="off"
            autocapitalize="off"
            oninput={(event) => { if (!event.isComposing) type(cell, event); }}
            oncompositionend={(event) => type(cell, event)}
            onkeydown={(event) => textKey(index, event)}
            onfocus={(event) => { opened = -1; caret = cell.at + event.currentTarget.selectionStart; }}
            onselect={(event) => (caret = cell.at + event.currentTarget.selectionStart)}
            onkeyup={(event) => (caret = cells[index].at + event.currentTarget.selectionStart)}
            onpointerup={(event) => (caret = cell.at + event.currentTarget.selectionStart)}
          />
        </span>
      {/if}
    {/each}
    {#if drop === cells.length}<span class="drop-end"></span>{/if}
  </div>
  <div class="name-tokens" role="group" aria-label={tr('nameTokens.add')}>
    {#each tokens as token (token)}
      <!-- The text keeps its caret: that is where the chip goes. -->
      <button type="button" onpointerdown={(event) => event.preventDefault()} onclick={() => insert(token)}>
        <MenuIcon name="add" size={11} />{tr(`nameTokens.${token}`)}
      </button>
    {/each}
    <button type="button" onclick={() => focusAt(caret ?? template.length)}>
      <MenuIcon name="add" size={11} />{tr('nameTokens.text')}
    </button>
  </div>
</div>

{#if open}
  <div class="chip-options" bind:this={layer} use:portal>
    {#if open.token === 'n'}
      <label>
        {tr('nameTokens.digits')}
        <input class="form-input" type="number" min="1" max="9" value={counterOf(open.option).digits}
          onchange={(event) => setCounter(open, { digits: whole(event, 1, 9) })} />
      </label>
      {#if !exporting}
        <label>
          {tr('nameTokens.start')}
          <input class="form-input" type="number" min="0" max="999999999" value={counterOf(open.option).start}
            onchange={(event) => setCounter(open, { start: whole(event, 0, 999999999) })} />
        </label>
      {/if}
    {:else}
      {#each OPTIONS[open.token] as pattern, index (pattern)}
        {@const chosen = (open.option ?? OPTIONS[open.token][0]) === pattern}
        <button type="button" class:chosen aria-pressed={chosen} onclick={() => setOption(open, index ? pattern : '')}>
          <span>{captureClock(sample || SAMPLE_CLOCK, pattern)}</span>
          <small>{pattern}</small>
        </button>
      {/each}
    {/if}
  </div>
{/if}

<style>
  .name-field {
    display: grid;
    flex: 1 1 100%;
    gap: var(--space-xs);
    min-width: 0;
    font-family: var(--mono);
  }
  .name-cells {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    row-gap: var(--space-2xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
    cursor: text;
  }
  .name-cells:focus-within {
    border-color: var(--primary);
  }
  .chip {
    position: relative;
    display: inline-flex;
    align-items: center;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text-bright);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .chip:hover,
  .chip:focus-within {
    border-color: var(--primary-border);
    background: var(--primary-bg);
  }
  .chip.dragged {
    opacity: 0.45;
  }
  .chip-main {
    display: inline-flex;
    align-items: baseline;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-3xs) var(--space-2xs) var(--space-xs);
    border: 0;
    background: transparent;
    color: inherit;
    font: 700 var(--fs-xs) / 1.2 var(--mono);
    letter-spacing: normal;
    text-transform: none;
    white-space: nowrap;
    cursor: grab;
    touch-action: none;
  }
  .chip-main:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .chip-main small {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .chip-remove {
    display: inline-flex;
    padding-inline-end: var(--space-3xs);
  }
  .chip-remove :global(.close-button) {
    width: var(--space-md);
    height: var(--space-md);
  }
  .chip-remove :global(.close-button svg) {
    width: var(--space-sm);
    height: var(--space-sm);
  }
  /* The input is as wide as what it holds: the text under it sets the width. */
  .cell-text {
    position: relative;
    display: inline-grid;
    align-items: center;
    min-width: var(--space-xs);
    min-height: var(--space-lg);
    max-width: 100%;
    grid-template-columns: minmax(0, 1fr);
    font: 600 var(--fs-sm) / 1.6 var(--mono);
  }
  .cell-text.last {
    flex: 1;
    min-width: var(--space-xl);
  }
  .cell-text > * {
    grid-area: 1 / 1;
    padding: 0 var(--space-3xs);
    white-space: pre;
  }
  .cell-text > span {
    visibility: hidden;
    overflow: hidden;
  }
  .cell-text input {
    position: absolute;
    width: 100%;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--text-bright);
    font: inherit;
    outline: none;
  }
  .drop, .drop-end {
    outline: 1px solid var(--primary);
    background: var(--primary-bg);
  }
  .drop-end {
    width: var(--space-xs);
    align-self: stretch;
  }
  .name-tokens {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3xs);
  }
  .name-tokens button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: normal;
    text-transform: none;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .name-tokens button:hover,
  .name-tokens button:focus-visible {
    border-color: var(--border-light);
    color: var(--text-bright);
    outline: none;
  }
  .compact .chip-main,
  .compact .cell-text {
    font-size: var(--fs-2xs);
  }
  .chip-options {
    position: fixed;
    z-index: calc(var(--z-modal) + 1);
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--tooltip-shadow);
    font-family: var(--mono);
  }
  .chip-options button {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-lg);
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: normal;
    text-transform: none;
    cursor: pointer;
  }
  .chip-options button:hover,
  .chip-options button:focus-visible {
    background: var(--surface-hover);
    color: var(--text-bright);
    outline: none;
  }
  .chip-options button.chosen {
    background: var(--primary-bg);
    color: var(--text-bright);
  }
  .chip-options small {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
  }
  .chip-options label {
    display: grid;
    grid-template-columns: 1fr calc(var(--space-xl) * 3);
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .chip-options .form-input {
    padding: var(--space-2xs) var(--space-xs);
  }
</style>
