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
  import { onMount, untrack } from 'svelte';
  import { on } from 'svelte/events';
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import KeyboardMap from '../molecules/KeyboardMap.svelte';
  import ShortcutSheet from '../molecules/ShortcutSheet.svelte';
  import { SHORTCUT_SCOPES, findShortcuts, scopeOf, shortcutAreas } from '../lib/shortcut-areas.js';
  import {
    activeShortcutPreset,
    applyShortcutPreset,
    captureShortcut,
    formatShortcut,
    listActions,
    listShortcutPresets,
    resetAllShortcutOverrides,
    resetShortcutOverride,
    setShortcutOverride,
    shortcutConflicts,
    shortcutOverlaps,
    subscribeShortcuts,
  } from '../lib/shortcut-bridge.js';

  const PRESETS = listShortcutPresets();

  // `embedded`: the panel inside the shortcuts window, which has its own title and
  // height; it opens on the section in use (`initialScope`).
  let { label, embedded = false, initialScope = 'global' } = $props();
  let root = $state(null);
  let revision = $state(0);
  let capturing = $state(null);
  let conflict = $state(null);
  let overlap = $state(null);
  let scope = $state(untrack(() => scopeOf(initialScope)));
  // The panel reads as a sheet of keys; `editing` turns it into the keyboard and
  // the list that rebinds them.
  let editing = $state(false);
  let liveLayer = $state(null);
  let pending = $state(null);
  let loneShift = false;
  let query = $state('');

  onMount(() => subscribeShortcuts((next) => { revision = next; }));

  const needle = $derived(query.trim());

  // The tabs drive the areas shown; a search looks in all of them.
  const areas = $derived.by(() => {
    void revision;
    const actions = listActions();
    const scopes = needle ? SHORTCUT_SCOPES.map(({ id }) => id) : [scope];
    return scopes
      .flatMap((id) => findShortcuts(shortcutAreas(id, actions), needle, label).map((area) => ({ ...area, scope: id, key: `${id}.${area.id}` })));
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
    if (context) scope = scopeOf(context);
  }

  function beginFromMap(action) {
    query = '';
    begin(action.id, action.context);
    requestAnimationFrame(() => root?.querySelector(`[data-shortcut-id="${action.id}"]`)?.focus());
  }

  function toggleEditing() {
    endCapture();
    conflict = null;
    overlap = null;
    editing = !editing;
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

{#snippet presets()}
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
    {#if currentPreset !== PRESETS[0].id}
      <Button variant="secondary" size="sm" onclick={resetAll}>{label('settings.shortcutsResetAll')}</Button>
    {/if}
  </div>
{/snippet}

<article
  bind:this={root}
  id={embedded ? undefined : 'keyboard-shortcuts-settings'}
  class={embedded ? 'shortcut-settings embedded' : 'surface-panel top-accent panel-wide shortcut-settings'}
  tabindex="-1"
>
  {#if !embedded}
    <header class="shortcut-settings-head">
      <div>
        <p class="panel-title">{label('settings.keyboardShortcuts')}</p>
        {#if editing}<p>{label('settings.keyboardShortcutsDesc')}</p>{/if}
      </div>
    </header>
  {/if}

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

  <div class="shortcut-scope">
    <div class="scope-tabs" role="tablist" aria-label={label('shortcuts.mapScope')}>
      {#each SHORTCUT_SCOPES as { id } (id)}
        <button
          type="button"
          role="tab"
          class="scope-tab"
          class:on={scope === id && !needle}
          aria-selected={scope === id && !needle}
          onclick={() => { scope = id; query = ''; }}
        >{label(`shortcuts.contexts.${id}`)}</button>
      {/each}
    </div>
    <input
      class="shortcut-search"
      type="search"
      autocomplete="off"
      spellcheck="false"
      placeholder={label('shortcuts.mapSearch')}
      aria-label={label('shortcuts.mapSearch')}
      bind:value={query}
    />
    {#if editing}{@render presets()}{/if}
    <Button variant={editing ? 'primary' : 'secondary'} size="sm" onclick={toggleEditing}>
      {label(editing ? 'common.done' : 'shortcuts.edit')}
    </Button>
  </div>

  {#if editing}
    <KeyboardMap context={scope} {liveLayer} capturedShortcut={pending} onrebind={beginFromMap} />
  {/if}

  <div class="shortcut-areas">
    {#if !editing}
      <ShortcutSheet {areas} {label} />
    {:else}
      <div class="shortcut-list">
        {#each areas as area (area.key)}
          <section>
            <h3>{label(`shortcuts.areas.${area.id}`)}</h3>
            {#each area.rows.flatMap((row) => row.actions) as action (action.id)}
              <div class="shortcut-row" class:conflict={conflictIds.has(action.id)}>
                <span>
                  <b>{label(action.labelKey)}</b>
                </span>
                <button
                  type="button"
                  class="shortcut-chip"
                  class:capturing={capturing === action.id}
                  class:unassigned={!action.shortcut && capturing !== action.id}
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
                {#if action.rebound}
                  <button
                    type="button"
                    class="shortcut-reset"
                    aria-label={label('settings.shortcutsResetAction', { action: label(action.labelKey) })}
                    onclick={() => reset(action)}
                  >
                    {label('settings.shortcutsReset')}
                  </button>
                {/if}
              </div>
            {/each}
          </section>
        {/each}
      </div>
    {/if}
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
  .shortcut-scope {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs) var(--space-sm);
  }
  .scope-tabs {
    display: flex;
    flex: 1 1 auto;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .scope-tab {
    display: flex;
    flex: 1 1 auto;
    align-items: baseline;
    justify-content: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-sm);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-xs) var(--mono);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .scope-tab:hover:not(.on) {
    color: var(--text-bright);
  }
  .scope-tab.on {
    color: var(--text-bright);
    background: var(--bg-elevated);
  }
  .shortcut-search {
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
  /* The areas scroll inside themselves, in as many columns as fit. */
  .shortcut-areas {
    padding-top: var(--space-xs);
  }
  .embedded .shortcut-areas {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .shortcut-list {
    columns: calc(var(--space-xl) * 8);
    column-gap: var(--space-lg);
  }
  .shortcut-list section {
    break-inside: avoid;
    padding-bottom: var(--space-md);
  }
  h3 {
    margin: 0;
    padding: var(--space-3xs) 0;
    color: var(--text-bright);
    font: 600 var(--fs-sm) var(--sans);
  }
  .shortcut-settings.embedded {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 0;
    background: none;
    border: 0;
    outline: none;
  }
  .shortcut-settings.embedded::before {
    content: none;
  }
  .shortcut-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) 0;
    border-bottom: 1px solid var(--border);
  }
  .shortcut-row.conflict {
    background: var(--warning-bg);
  }
  .shortcut-row > span {
    min-width: 0;
  }
  .shortcut-row b {
    display: block;
    overflow: hidden;
    color: var(--text);
    font-weight: 400;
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
    color: var(--text-bright);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
  }
  .shortcut-chip:hover {
    border-color: var(--text-muted);
  }
  .shortcut-chip.unassigned {
    color: var(--text-muted);
    background: none;
    border-color: var(--border);
    font-weight: 400;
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
  .shortcut-reset:hover {
    color: var(--text-bright);
    border-color: var(--border);
  }
</style>
