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
  // The drawn keyboard. It owns no truth: every key asks the registry through
  // actionsForShortcut what sits on it in the chosen context and modifier
  // layer, which is what makes a conflict visible before anything is pressed.
  import { onMount } from 'svelte';
  import KeyCap from '../atoms/KeyCap.svelte';
  import { KEYBOARD_BLOCKS, KEY_BY_CODE } from '../lib/keyboard-layout.js';
  import { actionsForShortcut, formatShortcut, listActions, subscribeShortcuts } from '../lib/shortcut-bridge.js';
  import { t } from '../lib/i18n.js';

  const LAYERS = [
    { name: 'ctrl', label: formatShortcut('Ctrl') },
    { name: 'alt', label: 'Alt' },
    { name: 'shift', label: 'Shift' },
  ];

  let { context = 'global', liveLayer = null, capturedShortcut = null, onrebind = null } = $props();

  let revision = $state(0);
  let ownLayer = $state({ ctrl: false, alt: false, shift: false });
  let selectedCode = $state(null);

  onMount(() => subscribeShortcuts((next) => { revision = next; }));

  const layer = $derived(liveLayer ?? ownLayer);

  const byId = $derived.by(() => {
    void revision;
    return new Map(listActions({ includeHidden: true }).map((action) => [action.id, action]));
  });

  function shortcutOf(code) {
    const parts = [];
    if (layer.ctrl) parts.push('Ctrl');
    if (layer.alt) parts.push('Alt');
    if (layer.shift) parts.push('Shift');
    parts.push(code);
    return parts.join('+');
  }

  const occupancy = $derived.by(() => {
    void revision;
    const found = new Map();
    for (const block of KEYBOARD_BLOCKS) {
      for (const row of block.rows) {
        for (const key of row) {
          if (!key.code || key.modifier) continue;
          const ids = actionsForShortcut(shortcutOf(key.code), context);
          if (ids.length) found.set(key.code, ids);
        }
      }
    }
    return found;
  });

  // The legend, never formatShortcut: the map claims physical positions, so a
  // selected Slash under Shift reads "Shift + /" and not the layout's "?".
  const selectedLegend = $derived.by(() => {
    if (!selectedCode) return '';
    const parts = LAYERS.filter((entry) => layer[entry.name]).map((entry) => entry.label);
    parts.push(KEY_BY_CODE.get(selectedCode)?.label ?? selectedCode);
    return parts.join(' + ');
  });

  const selectedActions = $derived(
    selectedCode ? (occupancy.get(selectedCode) ?? []).map((id) => byId.get(id)).filter(Boolean) : [],
  );

  function stateOf(key) {
    if (capturedShortcut && capturedShortcut === shortcutOf(key.code)) return 'capturing';
    const ids = occupancy.get(key.code);
    if (!ids) return 'free';
    return ids.length > 1 ? 'conflict' : 'busy';
  }

  function isHold(key) {
    return (occupancy.get(key.code) ?? []).some((id) => byId.get(id)?.kind === 'hold');
  }

  function layerName(modifier) {
    return modifier === 'meta' ? 'ctrl' : modifier;
  }

  function toggleLayer(modifier) {
    const name = layerName(modifier);
    ownLayer = { ...ownLayer, [name]: !ownLayer[name] };
  }

  function press(key) {
    if (key.modifier) toggleLayer(key.modifier);
    else selectedCode = selectedCode === key.code ? null : key.code;
  }
</script>

<section class="keyboard-map" aria-label={t('shortcuts.mapKicker')}>
  <header>
    <div class="map-layers">
      {#each LAYERS as entry (entry.name)}
        <button
          type="button"
          class="map-layer"
          class:on={layer[entry.name]}
          aria-pressed={layer[entry.name]}
          disabled={Boolean(liveLayer)}
          onclick={() => toggleLayer(entry.name)}
        >{entry.label}</button>
      {/each}
    </div>
    <span class="map-note">{t('shortcuts.mapPhysical')}</span>
  </header>

  <div class="map-blocks">
    {#each KEYBOARD_BLOCKS as block (block.id)}
      <div class="map-block" style:--block-units={block.units}>
        {#each block.rows as row, index (index)}
          <div class="map-row">
            {#each row as key, position (position)}
              {#if !key.code}
                <span class="map-gap" style:--keycap-width={key.width}></span>
              {:else}
                <KeyCap
                  variant="key"
                  label={key.label}
                  width={key.width}
                  state={key.modifier ? 'free' : stateOf(key)}
                  hold={!key.modifier && isHold(key)}
                  selected={key.modifier ? Boolean(layer[layerName(key.modifier)]) : selectedCode === key.code}
                  onclick={() => press(key)}
                />
              {/if}
            {/each}
          </div>
        {/each}
      </div>
    {/each}
  </div>

  <div class="map-active">
    <h4>{t('shortcuts.mapActiveKey')}</h4>
    {#if !selectedCode}
      <p>{t('shortcuts.mapSelectKey')}</p>
    {:else}
      <p class="map-active-key">{selectedLegend}</p>
      {#if !selectedActions.length}
        <p>{t('shortcuts.mapKeyFree')}</p>
      {:else}
        <ul>
          {#each selectedActions as action (action.id)}
            <li>
              <span>{t(action.labelKey)}</span>
              <small>{t(`shortcuts.contexts.${action.context}`)}</small>
              {#if action.kind === 'hold'}<small class="map-hold">{t('shortcuts.mapHold')}</small>{/if}
              {#if onrebind}
                <button type="button" class="map-rebind" onclick={() => onrebind(action.id)}>
                  {t('shortcuts.mapRebind')}
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
</section>

<style>
  .keyboard-map {
    display: grid;
    gap: var(--space-sm);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  .map-layers {
    display: flex;
    gap: var(--space-3xs);
  }
  .map-layer {
    padding: var(--space-3xs) var(--space-xs);
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
  }
  .map-layer.on {
    color: var(--primary);
    background: var(--primary-bg);
    border-color: var(--primary-border);
  }
  .map-layer:disabled {
    cursor: default;
  }
  .map-note {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-align: right;
  }
  .map-blocks {
    display: flex;
    align-items: flex-end;
    gap: var(--space-sm);
  }
  .map-block {
    display: grid;
    flex: var(--block-units) 1 0;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .map-row {
    display: flex;
    gap: var(--space-3xs);
  }
  .map-gap {
    flex: var(--keycap-width) 1 0;
  }
  .map-active {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-sm);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  h4 {
    margin: 0;
    color: var(--primary);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .map-active p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .map-active-key {
    color: var(--text-bright);
    font: 700 var(--fs-sm) var(--mono);
  }
  ul {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--text);
    font-size: var(--fs-xs);
  }
  li span {
    color: var(--text-bright);
  }
  li small {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .map-hold {
    padding: 0 var(--space-3xs);
    color: var(--accent-teal);
    border: 1px solid var(--accent-teal);
    border-radius: var(--radius-sm);
  }
  .map-rebind {
    margin-left: auto;
    padding: 0 var(--space-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) var(--mono);
    cursor: pointer;
  }
  .map-rebind:hover {
    color: var(--text-bright);
    border-color: var(--border-strong);
  }
</style>
