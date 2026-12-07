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
  import Checkbox from '../atoms/Checkbox.svelte';
  import FieldGroup from '../atoms/FieldGroup.svelte';
  import Slider from '../Slider.svelte';
  import WatermarkAssetPicker from './WatermarkAssetPicker.svelte';
  import { DEFAULT_PLACEMENT, EMBEDDED_FONT, WATERMARK_ANCHORS, snapOffset } from '../lib/watermark.js';

  let {
    tr,
    layer,
    assets = [],
    fonts = [],
    thumbs = {},
    thumbKeyOf,
    onchange,
    onimport,
  } = $props();

  const set = (patch) => onchange?.({ ...layer, ...patch });
  const place = (patch) => onchange?.({ ...layer, placement: { ...layer.placement, ...patch } });

  function snap(anchor) {
    place({ anchor, ...snapOffset(anchor) });
  }

  // The Edit panel's sliders; a double click on the label resets to the
  // anchor's own gap, or the default size and opacity.
  const lever = (labelKey, key, min, max, defaultValue) => ({
    labelKey,
    min,
    max,
    step: 1,
    suffix: '%',
    defaultValue,
    value: layer.placement[key],
    commit: (value) => place({ [key]: Math.round(value) }),
  });
  const levers = $derived([
    lever('post.exportWatermarkScale', 'scale', 1, 100, DEFAULT_PLACEMENT.scale),
    lever('post.watermarkOffsetX', 'offsetX', -50, 50, snapOffset(layer.placement.anchor).offsetX),
    lever('post.watermarkOffsetY', 'offsetY', -50, 50, snapOffset(layer.placement.anchor).offsetY),
    lever('post.exportWatermarkOpacity', 'opacity', 0, 100, DEFAULT_PLACEMENT.opacity),
  ]);

  function inkHex() {
    if (!layer.ink) return '#ffffff';
    const channel = (value) =>
      Math.max(0, Math.min(255, Math.round(Number(value) * 255)))
        .toString(16)
        .padStart(2, '0');
    return `#${channel(layer.ink[0])}${channel(layer.ink[1])}${channel(layer.ink[2])}`;
  }

  function setInk(hex) {
    const match = /^#?([\da-f]{2})([\da-f]{2})([\da-f]{2})$/i.exec(hex);
    if (!match) return;
    set({ ink: [1, 2, 3].map((index) => parseInt(match[index], 16) / 255) });
  }
</script>

<div class="layer-fields">
  <FieldGroup title={tr('post.watermarkSectionContent')}>

    {#if layer.kind === 'text'}
      <label class="field">
        <span>{tr('post.exportWatermarkTemplate')}</span>
        <input
          class="form-input"
          type="text"
          spellcheck="false"
          value={layer.template}
          oninput={(event) => set({ template: event.currentTarget.value })}
        />
        <small class="hint">{tr('post.exportWatermarkTokens')}</small>
      </label>

      <label class="field">
        <span>{tr('post.watermarkFont')}</span>
        <select
          class="kit-select setting-select"
          value={layer.font}
          onchange={(event) => set({ font: event.currentTarget.value })}
        >
          {#each fonts.length ? fonts : [EMBEDDED_FONT] as family (family)}
            <option value={family}>{family}</option>
          {/each}
        </select>
      </label>
    {:else}
      <div class="field">
        <span>{tr('post.exportWatermarkReference')}</span>
        <WatermarkAssetPicker
          {tr}
          {assets}
          {thumbs}
          {thumbKeyOf}
          reference={layer.reference}
          onpick={(reference) => set({ reference })}
          {onimport}
        />
        <small class="hint">{tr('post.exportWatermarkLibrary')}</small>
      </div>
    {/if}
  </FieldGroup>

  {#if layer.kind === 'text'}
    <FieldGroup title={tr('post.watermarkSectionInk')}>
      <Checkbox
        label={tr('post.watermarkInkAuto')}
        checked={!layer.ink}
        onchange={(event) => set({ ink: event.currentTarget.checked ? null : [1, 1, 1] })}
      />
      {#if layer.ink}
        <label class="static-row">
          <span class="row-label">{tr('post.watermarkInk')}</span>
          <input
            class="ink"
            type="color"
            value={inkHex()}
            oninput={(event) => setInk(event.currentTarget.value)}
          />
        </label>
      {/if}
      <Checkbox
        label={tr('post.watermarkOutline')}
        checked={layer.outline}
        onchange={(event) => set({ outline: event.currentTarget.checked })}
      />
    </FieldGroup>
  {/if}

  <FieldGroup
    title={tr('post.watermarkSectionPlacement')}
    hint={tr('post.watermarkPlacementHint')}
  >
    <div class="anchor-row">
      <span class="row-label">{tr('post.exportWatermarkAnchor')}</span>
      <div class="anchor-grid" role="radiogroup" aria-label={tr('post.exportWatermarkAnchor')}>
        {#each WATERMARK_ANCHORS as anchor (anchor)}
          <button
            type="button"
            role="radio"
            aria-checked={layer.placement.anchor === anchor}
            aria-label={anchor}
            class:selected={layer.placement.anchor === anchor}
            onclick={() => snap(anchor)}
          >
            <span class="dot"></span>
          </button>
        {/each}
      </div>
    </div>

    <div class="levers">
      {#each levers as spec (spec.labelKey)}
        <Slider {spec} variant="develop" />
      {/each}
    </div>
  </FieldGroup>
</div>

<style>
  .layer-fields {
    display: grid;
    gap: var(--space-md);
    min-width: 0;
  }

  .field {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .field > span,
  .row-label {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .hint {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .static-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .levers {
    display: grid;
    gap: var(--space-2xs);
  }

  .ink {
    width: var(--space-lg);
    height: var(--space-md);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: none;
  }

  .anchor-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .anchor-grid {
    display: grid;
    flex: none;
    grid-template-columns: repeat(3, calc(var(--space-md) * 1.4));
    gap: var(--space-3xs);
  }

  .anchor-grid button {
    display: grid;
    place-items: center;
    height: calc(var(--space-md) * 1.4);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    cursor: pointer;
  }

  .anchor-grid button:hover {
    border-color: var(--border-light);
  }

  .dot {
    width: var(--space-3xs);
    height: var(--space-3xs);
    border-radius: var(--radius-sm);
    background: var(--text-muted);
  }

  .anchor-grid button:hover .dot {
    background: var(--text-bright);
  }

  .anchor-grid button.selected {
    border-color: var(--primary);
    background: var(--surface-hover);
  }

  .anchor-grid button.selected .dot {
    width: var(--space-2xs);
    height: var(--space-2xs);
    background: var(--primary);
  }
</style>
