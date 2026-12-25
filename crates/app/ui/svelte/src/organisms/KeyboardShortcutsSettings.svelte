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
  import { onMount } from 'svelte';
  import { on } from 'svelte/events';
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import KeyboardMap from '../molecules/KeyboardMap.svelte';
  import {
    activeShortcutPreset,
    applyShortcutPreset,
    captureShortcut,
    formatShortcut,
    fuzzyScore,
    listActions,
    listShortcutPresets,
    resetAllShortcutOverrides,
    resetShortcutOverride,
    setShortcutOverride,
    shortcutConflicts,
    shortcutOverlaps,
    subscribeShortcuts,
  } from '../lib/shortcut-bridge.js';

  const CONTEXTS = ['global', 'cull', 'develop', 'train'];
  const PRESETS = listShortcutPresets();

  let { label } = $props();
  let revision = $state(0);
  let capturing = $state(null);
  let conflict = $state(null);
  let overlap = $state(null);
  let scope = $state('global');
  let liveLayer = $state(null);
  let pending = $state(null);
  let loneShift = false;
  let query = $state('');

  onMount(() => subscribeShortcuts((next) => { revision = next; }));

  const needle = $derived(query.trim());

  const groups = $derived.by(() => {
    void revision;
    const all = listActions();
    const actions = needle
      ? all
          .map((action) => ({
            ...action,
            score: fuzzyScore(needle, `${label(action.labelKey)} ${formatShortcut(action.shortcut)} ${action.context}`),
          }))
          .filter((action) => Number.isFinite(action.score))
          .sort((left, right) => left.score - right.score)
      : all;
    return CONTEXTS.map((context) => ({
      context,
      actions: actions.filter((action) => action.context === context),
    })).filter((group) => group.actions.length || !needle);
  });
  // The section tabs drive the list as well as the map: one section at a
  // time, every section only while searching.
  const shownGroups = $derived(needle ? groups : groups.filter((group) => group.context === scope));
  const contextCounts = $derived.by(() => {
    void revision;
    const all = listActions();
    return Object.fromEntries(CONTEXTS.map((context) => [context, all.filter((action) => action.context === context).length]));
  });

  const conflictIds = $derived(new Set(conflict ? [conflict.id, ...conflict.ids] : []));
  const currentPreset = $derived.by(() => {
    void revision;
    return activeShortcutPreset();
  });

  function choosePreset(id) {
    if (id === 'custom') return;
    applyShortcutPreset(id);
    endCapture();
    conflict = null;
    overlap = null;
  }

  function begin(id, context = null) {
    capturing = id;
    conflict = null;
    overlap = null;
    liveLayer = { ctrl: false, alt: false, shift: false };
    pending = null;
    if (context) scope = context;
  }

  function beginFromMap(id) {
    begin(id);
    requestAnimationFrame(() => document.querySelector(`[data-shortcut-id="${id}"]`)?.focus());
  }

  function endCapture() {
    capturing = null;
    liveLayer = null;
    pending = null;
  }

  function trackModifiers(event) {
    liveLayer = { ctrl: event.ctrlKey || event.metaKey, alt: event.altKey, shift: event.shiftKey };
  }

  function layerOf(shortcut) {
    const parts = String(shortcut || '').split('+');
    return { ctrl: parts.includes('Ctrl'), alt: parts.includes('Alt'), shift: parts.includes('Shift') };
  }

  function capture(event, action) {
    event.preventDefault();
    event.stopPropagation();
    trackModifiers(event);
    if (event.key === 'Escape') {
      endCapture();
      conflict = null;
      return;
    }
    const shortcut = captureShortcut(event);
    // A lone Shift is taken on its release: pressed, it may still start Shift + a key.
    loneShift = shortcut === 'Shift' && event.type === 'keydown';
    if (!shortcut || loneShift) return;
    pending = shortcut;
    const ids = shortcutConflicts(action.id, shortcut);
    if (ids.length) {
      conflict = { id: action.id, ids, shortcut };
      return;
    }
    if (setShortcutOverride(action.id, shortcut)) {
      const shared = shortcutOverlaps(action.id, shortcut);
      overlap = shared.length ? { ids: shared, shortcut } : null;
      endCapture();
      conflict = null;
    }
  }

  function captureWheel(node, action) {
    return { destroy: on(node, 'wheel', (event) => {
      if (capturing === action.id) capture(event, action);
    }, { passive: false }) };
  }

  function reset(action) {
    const ids = shortcutConflicts(action.id, action.defaultShortcut);
    if (ids.length) {
      begin(action.id, action.context);
      conflict = { id: action.id, ids, shortcut: action.defaultShortcut };
      liveLayer = layerOf(action.defaultShortcut);
      pending = action.defaultShortcut;
      return;
    }
    resetShortcutOverride(action.id);
    conflict = null;
  }

  function resetAll() {
    resetAllShortcutOverrides();
    endCapture();
    conflict = null;
  }
</script>

<article
  id="keyboard-shortcuts-settings"
  class="surface-panel top-accent panel-wide shortcut-settings"
  tabindex="-1"
>
  <header class="shortcut-settings-head">
    <div>
      <p class="panel-title">{label('settings.keyboardShortcuts')}</p>
      <p>{label('settings.keyboardShortcutsDesc')}</p>
    </div>
    <div class="shortcut-head-actions">
      <label class="shortcut-preset-field">
        <span>{label('settings.shortcutsPreset')}</span>
        <select
          class="kit-select shortcut-preset"
          value={currentPreset}
          onchange={(event) => choosePreset(event.currentTarget.value)}
        >
          {#each PRESETS as preset (preset.id)}
            <option value={preset.id}>{label(preset.labelKey)}</option>
          {/each}
          {#if currentPreset === 'custom'}
            <option value="custom">{label('settings.shortcutsPresetCustom')}</option>
          {/if}
        </select>
      </label>
      <Button variant="secondary" size="sm" onclick={resetAll}>{label('settings.shortcutsResetAll')}</Button>
    </div>
  </header>

  {#if conflict}
    <p class="shortcut-conflict" role="alert">
      <AlertMark size={13} />
      <span>{label('settings.shortcutsConflict', { shortcut: formatShortcut(conflict.shortcut) })}</span>
    </p>
  {/if}

  {#if overlap}
    <p class="shortcut-shared" role="status">
      {label('settings.shortcutsShared', {
        shortcut: formatShortcut(overlap.shortcut),
        count: overlap.ids.length,
      })}
    </p>
  {/if}

  <div class="scope-tabs" role="tablist" aria-label={label('shortcuts.mapScope')}>
    {#each CONTEXTS as context (context)}
      <button
        type="button"
        role="tab"
        class="scope-tab"
        class:on={scope === context}
        aria-selected={scope === context}
        onclick={() => scope = context}
      >
        <span>{label(`shortcuts.contexts.${context}`)}</span>
        <small>{contextCounts[context]}</small>
      </button>
    {/each}
  </div>

  <div class="shortcut-scope">
    <input
      class="shortcut-search"
      type="search"
      autocomplete="off"
      spellcheck="false"
      placeholder={label('shortcuts.mapSearch')}
      aria-label={label('shortcuts.mapSearch')}
      bind:value={query}
    />
  </div>

  <KeyboardMap context={scope} {liveLayer} capturedShortcut={pending} onrebind={beginFromMap} />

  <div class="shortcut-contexts" class:searching={Boolean(needle)}>
    {#each shownGroups as group (group.context)}
      <section>
        <h3>{label(`shortcuts.contexts.${group.context}`)}</h3>
        <div class="shortcut-list">
          {#each group.actions as action (action.id)}
            <div class="shortcut-row" class:conflict={conflictIds.has(action.id)}>
              <span>
                <b>{label(action.labelKey)}</b>
              </span>
              <button
                type="button"
                class="shortcut-chip"
                class:capturing={capturing === action.id}
                data-shortcut-capture
                data-shortcut-id={action.id}
                use:captureWheel={action}
                aria-label={label('settings.shortcutsRebind', { action: label(action.labelKey) })}
                onclick={(event) => {
                  // A click does not focus a button in every webview, and the keys come to the focus.
                  event.currentTarget.focus();
                  begin(action.id, action.context);
                }}
                onkeydown={(event) => capturing === action.id && capture(event, action)}
                onpointerdown={(event) => capturing === action.id && event.button === 2 && capture(event, action)}
                oncontextmenu={(event) => capturing === action.id && event.preventDefault()}
                onkeyup={(event) => capturing === action.id && (loneShift && event.key === 'Shift' ? capture(event, action) : trackModifiers(event))}
                onblur={() => capturing === action.id && endCapture()}
              >
                {capturing === action.id
                  ? label('settings.shortcutsPressKey')
                  : formatShortcut(action.shortcut) || label('settings.shortcutsUnassigned')}
              </button>
              <button
                type="button"
                class="shortcut-reset"
                disabled={!action.rebound}
                aria-label={label('settings.shortcutsResetAction', { action: label(action.labelKey) })}
                onclick={() => reset(action)}
              >
                {label('settings.shortcutsReset')}
              </button>
            </div>
          {/each}
        </div>
      </section>
    {/each}
  </div>
</article>

<style>
  .shortcut-settings {
    position: relative;
    display: grid;
    grid-column: 1 / -1;
    gap: var(--space-sm);
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .shortcut-settings::before {
    content: "";
    position: absolute;
    top: -1px;
    right: -1px;
    left: -1px;
    height: var(--space-3xs);
    border-radius: var(--radius) var(--radius) 0 0;
    background: linear-gradient(90deg, var(--primary), transparent);
  }
  .shortcut-settings-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
  }
  .shortcut-head-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
  }
  .shortcut-preset-field {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .shortcut-preset {
    min-width: calc(var(--space-xl) * 4.5);
  }
  .shortcut-settings-head p {
    margin: 0;
  }
  .shortcut-settings-head > div > p:last-child {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .shortcut-conflict :global(svg) {
    color: var(--warning);
  }
  .shortcut-conflict {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--accent-neutral);
    font-weight: 900;
    background: var(--warning-bg);
    border: 1px var(--warning-border-style) var(--warning-border);
    font-size: var(--fs-xs);
  }
  .shortcut-shared {
    margin: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text-muted);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    font-size: var(--fs-xs);
  }
  /* The section is the first choice on the panel: shortcuts are set per section. */
  .scope-tabs {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .scope-tab {
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: var(--space-xs);
    min-height: calc(var(--space-xl) * 1.3);
    padding: var(--space-xs) var(--space-sm);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-sm) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .scope-tab small {
    color: var(--text-muted);
    font: 400 var(--fs-2xs) var(--mono);
  }
  .scope-tab:hover:not(.on) {
    color: var(--text-bright);
  }
  .scope-tab.on {
    color: var(--primary);
    background: var(--primary-bg);
  }
  .shortcut-scope {
    display: flex;
    justify-content: flex-end;
  }
  .shortcut-search {
    margin-left: auto;
    min-width: calc(var(--space-xl) * 6);
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: var(--fs-xs) / 1.6 var(--mono);
  }
  .shortcut-search:focus {
    outline: none;
    border-color: var(--primary);
  }
  /* The list scrolls inside itself, so the keyboard above stays in view. One
     section in two columns; while searching, every matching section side by side. */
  .shortcut-contexts {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-sm);
    max-height: 45vh;
    overflow-y: auto;
  }
  .shortcut-contexts.searching {
    grid-template-columns: repeat(auto-fit, minmax(calc(var(--space-xl) * 11), 1fr));
    align-items: start;
  }
  .shortcut-contexts:not(.searching) .shortcut-list {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    column-gap: var(--space-md);
  }
  .shortcut-contexts section {
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  h3 {
    margin: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--primary);
    background: var(--bg-input);
    border-bottom: 1px solid var(--border);
    font: 700 var(--fs-xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .shortcut-list {
    display: grid;
  }
  .shortcut-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    border-bottom: 1px solid var(--border);
  }
  .shortcut-row:last-child {
    border-bottom: 0;
  }
  .shortcut-row.conflict {
    background: var(--warning-bg);
    box-shadow: inset var(--space-3xs) 0 0 var(--warning);
  }
  .shortcut-row > span {
    min-width: 0;
  }
  .shortcut-row b {
    display: block;
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .shortcut-chip,
  .shortcut-reset {
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) var(--mono);
    cursor: pointer;
  }
  .shortcut-chip {
    min-width: calc(var(--space-xl) * 2.5);
    color: var(--primary);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
  }
  .shortcut-chip.capturing {
    color: var(--text-bright);
    border-color: var(--primary);
    outline: 1px solid var(--primary);
  }
  .shortcut-reset {
    color: var(--text-muted);
    background: transparent;
    border: 1px solid transparent;
  }
  .shortcut-reset:hover:not(:disabled) {
    color: var(--text-bright);
    border-color: var(--border);
  }
  .shortcut-reset:disabled {
    opacity: 0.35;
    cursor: default;
  }
  @media (max-width: 900px) {
    .shortcut-contexts {
      grid-template-columns: 1fr;
    }
  }
</style>
