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
  // The luminance of one grading wheel, as a half ring to the left of the
  // wheel it is laid over: bottom is -100, top +100. The square it fills must
  // be centred on the wheel, with the wheel's rim at COLOR_RADIUS of VIEW.
  import { onDestroy } from 'svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { clampGradingValue, luminanceAngle, pointerLuminance } from './lib/color-grading.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';

  let { region } = $props();

  const VIEW = 256;
  const CENTER = VIEW / 2;
  const LUMA_RADIUS = 119;
  const ARC = `M${CENTER} ${CENTER + LUMA_RADIUS}A${LUMA_RADIUS} ${LUMA_RADIUS} 0 0 1 ${CENTER} ${CENTER - LUMA_RADIUS}`;

  let svg;
  let drag = $state(null);

  const luminance = $derived(Number($manualEditStore?.adjustments?.[region]?.luminance ?? 0));
  const handle = $derived.by(() => {
    const angle = (luminanceAngle(luminance) * Math.PI) / 180;
    return { x: CENTER + LUMA_RADIUS * Math.cos(angle), y: CENTER + LUMA_RADIUS * Math.sin(angle) };
  });

  function commit(value) {
    const node = manualEdit.getState()?.adjustments?.[region];
    const next = clampGradingValue('luminance', value);
    if (!node || node.luminance === next) return;
    manualEdit.setAdjustmentsPath(region, { ...node, luminance: next });
  }

  function pointerValue(event) {
    const rect = svg.getBoundingClientRect();
    return pointerLuminance(
      event.clientX - (rect.left + rect.width / 2),
      event.clientY - (rect.top + rect.height / 2),
    );
  }

  function onPointerDown(event) {
    if (drag || (event.button !== 0 && event.button !== undefined)) return;
    drag = { pointerId: event.pointerId, region };
    event.currentTarget.setPointerCapture?.(event.pointerId);
    manualEdit.beginAdjustmentHistoryGesture(region);
    beginDevelopDrag(event.pointerId, region);
    commit(pointerValue(event));
  }

  function onPointerMove(event) {
    if (event.pointerId !== drag?.pointerId) return;
    commit(pointerValue(event));
  }

  function endDrag(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const held = drag;
    drag = null;
    manualEdit.endAdjustmentHistoryGesture(held.region);
    endDevelopDrag(held.pointerId);
  }
  onDestroy(endDrag);
</script>

<svelte:window onblur={endDrag} />

<svg class="luma-arc" viewBox="0 0 {VIEW} {VIEW}" bind:this={svg} aria-hidden="true">
  <!-- The track is a dark-to-light ramp (it explains itself), 0 has a tick,
       and the stretch from 0 to the value lights up. -->
  <defs>
    <linearGradient
      id={`luma-arc-ramp-${region}`}
      gradientUnits="userSpaceOnUse"
      x1="0"
      y1={CENTER + LUMA_RADIUS}
      x2="0"
      y2={CENTER - LUMA_RADIUS}
    >
      <stop offset="0%" stop-color="var(--border-light)" />
      <stop offset="100%" stop-color="var(--text-muted)" />
    </linearGradient>
  </defs>
  <!-- Ends fade out like the sliders' tracks; the handle stays outside. -->
  <g class="luma-arc-fade">
    <path class="luma-arc-track" d={ARC} stroke={`url(#luma-arc-ramp-${region})`} />
    {#if luminance !== 0}
      <path
        class="luma-arc-fill"
        d={`M${CENTER - LUMA_RADIUS} ${CENTER}A${LUMA_RADIUS} ${LUMA_RADIUS} 0 0 ${luminance > 0 ? 1 : 0} ${handle.x.toFixed(2)} ${handle.y.toFixed(2)}`}
      />
    {/if}
  </g>
  <path class="luma-arc-zero" d={`M${CENTER - LUMA_RADIUS - 6} ${CENTER}h12`} />
  <circle
    class="luma-arc-handle"
    class:is-modified={luminance !== 0}
    cx={handle.x.toFixed(2)}
    cy={handle.y.toFixed(2)}
    r="6"
  />
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <path
    class="luma-arc-hit"
    d={ARC}
    onpointerdown={onPointerDown}
    onpointermove={onPointerMove}
    onpointerup={endDrag}
    onpointercancel={endDrag}
    onlostpointercapture={endDrag}
    ondblclick={() => commit(0)}
  />
</svg>

<style>
  .luma-arc {
    width: 100%;
    height: 100%;
    overflow: visible;
    pointer-events: none;
  }
  .luma-arc-fade {
    mask-image: linear-gradient(to bottom, transparent, var(--text) 14%, var(--text) 86%, transparent);
  }
  .luma-arc-track {
    fill: none;
    stroke-width: 4;
    stroke-linecap: round;
  }
  .luma-arc-zero {
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1.2;
  }
  /* White, not brand red: it marks the value without shouting next to the
     colours the wheel is about. */
  .luma-arc-fill {
    fill: none;
    stroke: var(--text-bright);
    stroke-width: 4;
    stroke-linecap: round;
  }
  .luma-arc-handle {
    fill: var(--bg-input);
    stroke: var(--text);
    stroke-width: 2;
    transition: stroke var(--dur-fast) var(--ease-hover);
  }
  .luma-arc-handle.is-modified {
    stroke: var(--text-bright);
  }
  /* The band a press may start a luminance drag from; it stays clear of the
     wheel's rim. */
  .luma-arc-hit {
    fill: none;
    stroke: transparent;
    stroke-width: 20;
    pointer-events: stroke;
    cursor: pointer;
    touch-action: none;
  }
</style>
