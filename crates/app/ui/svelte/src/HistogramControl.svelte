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
  import { onDestroy } from 'svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import {
    HISTOGRAM_REGIONS,
    histogramDragValue,
    histogramKeyValue,
    histogramRegion,
  } from './lib/histogram-control.js';
  import { t } from './lib/i18n.js';

  let { children } = $props();
  let active = $state(null);
  let hover = $state(null);

  function regionFromEvent(event) {
    const rect = event.currentTarget.getBoundingClientRect();
    return histogramRegion((event.clientX - rect.left) / rect.width);
  }

  function pointerDown(event) {
    const region = regionFromEvent(event);
    const rect = event.currentTarget.getBoundingClientRect();
    active = {
      region,
      pointerId: event.pointerId,
      x: event.clientX,
      width: rect.width,
      initial: Number($manualEditStore.adjustments?.[region.field] ?? 0),
    };
    manualEdit.beginAdjustmentHistoryGesture(region.field);
    beginDevelopDrag(event.pointerId, region.field);
    event.currentTarget.setPointerCapture?.(event.pointerId);
  }

  function pointerMove(event) {
    if (!active || active.pointerId !== event.pointerId) {
      hover = regionFromEvent(event);
      return;
    }
    const value = histogramDragValue(
      active.region,
      active.initial,
      event.clientX - active.x,
      active.width,
      event.shiftKey,
    );
    manualEdit.setAdjustmentField(active.region.field, value);
  }

  function pointerEnd(event) {
    if (!active || active.pointerId !== event.pointerId) return;
    manualEdit.endAdjustmentHistoryGesture(active.region.field);
    endDevelopDrag(event.pointerId);
    active = null;
  }

  function reset(event) {
    const region = regionFromEvent(event);
    manualEdit.setAdjustmentField(region.field, 0, { glide: true });
  }

  function keydown(event, region) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      manualEdit.setAdjustmentField(region.field, 0, { glide: true });
      return;
    }
    const current = Number($manualEditStore.adjustments?.[region.field] ?? 0);
    const value = histogramKeyValue(region, current, event.key, event.shiftKey);
    if (value === current) return;
    event.preventDefault();
    manualEdit.setAdjustmentField(region.field, value);
  }

  onDestroy(() => {
    if (!active) return;
    manualEdit.endAdjustmentHistoryGesture(active.region.field);
    endDevelopDrag(active.pointerId);
  });
</script>

<div class="histogram-control">
  {@render children()}
  <div
    class="histogram-hit-area"
    role="presentation"
    onpointerdown={pointerDown}
    onpointermove={pointerMove}
    onpointerup={pointerEnd}
    onpointercancel={pointerEnd}
    onlostpointercapture={pointerEnd}
    ondblclick={reset}
    onpointerleave={() => (hover = null)}
  >
    {#each HISTOGRAM_REGIONS as region}
      <button
        type="button"
        class="tone-region"
        class:active={active?.region.field === region.field || hover?.field === region.field}
        aria-label={t(`manualEdit.scopes.regions.${region.field}`)}
        onfocus={() => (hover = region)}
        onblur={() => (hover = null)}
        onkeydown={(event) => keydown(event, region)}
      >
      </button>
    {/each}
  </div>
  {#if hover}
    <div class="region-readout">
      {t(`manualEdit.scopes.regions.${hover.field}`)}
      {Number($manualEditStore.adjustments?.[hover.field] ?? 0).toFixed(hover.field === 'exposure' ? 2 : 0)}
    </div>
  {/if}
</div>

<style>
  /* The hover readout floats over the plot's foot instead of reserving a strip. */
  .histogram-control {
    position: relative;
  }
  .histogram-hit-area {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    cursor: ew-resize;
  }
  .tone-region {
    display: flex;
    align-items: flex-end;
    justify-content: center;
    min-width: 0;
    padding: 0 0 var(--space-2xs);
    border: 0;
    border-inline-start: var(--slider-track-size) solid var(--surface-glint-strong);
    background: transparent;
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-3xs);
    cursor: ew-resize;
    transition: background-color var(--dur-fast) var(--ease-hover), color var(--dur-fast) var(--ease-hover);
  }
  .tone-region:first-child {
    border-inline-start: 0;
  }
  .tone-region.active {
    background: color-mix(in srgb, var(--text) 5%, transparent);
    color: var(--text);
  }
  .tone-region:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .region-readout {
    position: absolute;
    inset-inline-start: 50%;
    inset-block-end: var(--space-3xs);
    translate: -50% 0;
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--bg-input) 80%, transparent);
    color: var(--text);
    white-space: nowrap;
    font-size: var(--fs-2xs);
    pointer-events: none;
  }
</style>
