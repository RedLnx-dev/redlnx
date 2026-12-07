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
  // Hue window, chroma and lightness bands as the operator reads them: full
  // between the inner points, zero at the outer ones. Rust paints the tracks
  // and owns the Range scale; this maps the four points to stored offsets.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy } from 'svelte';
  import { t } from '../lib/i18n.js';

  // `axes` keeps only those of hue, chroma and lightness (a luminance range
  // shows the lightness bar alone); `bare` drops the axis label.
  let { chart, bars, disabled = false, oncommit, ongesture, axes = null, bare = false } = $props();

  const FINE_SCALE = 0.3;
  const MIN_GAP = 0.004;
  const POINTS = ['lowerNone', 'lowerFull', 'upperFull', 'upperNone'];

  const shaped = $derived(!!bars);
  const stored = $derived(bars ?? chart?.defaultBars ?? null);
  const scale = $derived(chart?.rangeScale || 1);
  const span = $derived(chart?.hueSpan || 120);
  const [lightness, chroma] = $derived(chart?.lch ?? [0, 0, 0]);

  // Each axis: where the source sits, the axis domain, and the track colours.
  const AXES = $derived([
    { key: 'hue', labelKey: 'manualEdit.masks.pointColor.hueRange', origin: 0, min: -span, max: span, track: chart?.hueTrack },
    { key: 'chroma', labelKey: 'manualEdit.masks.pointColor.satRange', origin: chroma, min: 0, max: chart?.chromaMax || 1, track: chart?.chromaTrack },
    { key: 'lightness', labelKey: 'manualEdit.masks.pointColor.lumRange', origin: lightness, min: 0, max: chart?.lightnessMax || 1, track: chart?.lightnessTrack },
  ].filter((axis) => !axes || axes.includes(axis.key)));

  let drag = $state(null);

  function fractions(axis) {
    const offsets = stored?.[axis.key] ?? [0, 0, 0, 0];
    return offsets.map((offset) => clamp((axis.origin + offset * scale - axis.min) / (axis.max - axis.min), 0, 1));
  }

  function gradient(track) {
    if (!Array.isArray(track) || track.length < 2) return 'none';
    const last = track.length - 1;
    const stops = track.map(([r, g, b], index) => `rgb(${r} ${g} ${b}) ${((index / last) * 100).toFixed(2)}%`);
    return `linear-gradient(90deg, ${stops.join(', ')})`;
  }

  // The operator's smoothstep falloff, sampled so the mask reads like the band.
  function membershipMask([n0, f0, f1, n1]) {
    const stops = [];
    const side = (from, to, rising) => {
      for (const t of [0, 0.25, 0.5, 0.75, 1]) {
        const s = t * t * (3 - 2 * t);
        const alpha = rising ? s : 1 - s;
        stops.push(`rgb(0 0 0 / ${alpha.toFixed(3)}) ${((from + (to - from) * t) * 100).toFixed(2)}%`);
      }
    };
    side(n0, f0, true);
    side(f1, n1, false);
    return `linear-gradient(90deg, ${stops.join(', ')})`;
  }

  function toOffsets(axis, positions) {
    return positions.map((fraction) => (axis.min + fraction * (axis.max - axis.min) - axis.origin) / scale);
  }

  function commit(axis, positions) {
    const next = { ...(stored ?? {}), [axis.key]: toOffsets(axis, positions) };
    oncommit?.(next);
  }

  // Moving one point keeps the four in order with a sliver of plateau.
  function movePoint(positions, index, value) {
    const next = [...positions];
    const lowest = index === 0 ? 0 : next[index - 1] + (index === 2 ? MIN_GAP : 0);
    const highest = index === 3 ? 1 : next[index + 1] - (index === 1 ? MIN_GAP : 0);
    next[index] = clamp(value, lowest, highest);
    return next;
  }

  function nearest(positions, value) {
    const inside = value > positions[1] && value < positions[2];
    if (inside) return 'body';
    let best = 0;
    for (let index = 1; index < 4; index += 1) {
      if (Math.abs(positions[index] - value) < Math.abs(positions[best] - value)) best = index;
    }
    return best;
  }

  function begin(event, axis, box, grab) {
    if (disabled || drag || (event.button !== 0 && event.button !== undefined)) return;
    const rect = box.getBoundingClientRect();
    const value = clamp((event.clientX - rect.left) / rect.width, 0, 1);
    const positions = fractions(axis);
    const target = grab ?? nearest(positions, value);
    drag = { axis, box, target, pointerId: event.pointerId, x: event.clientX, start: positions };
    box.setPointerCapture?.(event.pointerId);
    ongesture?.(true, event.pointerId);
    if (target !== 'body' && grab == null) commit(axis, movePoint(positions, target, value));
    event.preventDefault();
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const rect = drag.box.getBoundingClientRect();
    const delta = ((event.clientX - drag.x) / rect.width) * (event.shiftKey ? FINE_SCALE : 1);
    const { axis, start, target } = drag;
    if (target === 'body') {
      const shift = clamp(delta, -start[0], 1 - start[3]);
      commit(axis, start.map((position) => position + shift));
    } else {
      commit(axis, movePoint(start, target, start[target] + delta));
    }
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { box, pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && box.hasPointerCapture?.(event.pointerId)) {
      box.releasePointerCapture(event.pointerId);
    }
    ongesture?.(false, pointerId);
  }
  onDestroy(end);

  function key(event, axis, index) {
    const step = event.shiftKey ? 0.1 : 0.01;
    const direction = event.key === 'ArrowLeft' || event.key === 'ArrowDown' ? -1 : event.key === 'ArrowRight' || event.key === 'ArrowUp' ? 1 : 0;
    if (!direction) return;
    event.preventDefault();
    const positions = fractions(axis);
    commit(axis, movePoint(positions, index, positions[index] + direction * step));
  }

  function reset(axis) {
    if (!chart?.defaultBars) return;
    oncommit?.({ ...(stored ?? {}), [axis.key]: chart.defaultBars[axis.key] });
  }
</script>

<svelte:window onblur={end} />

<div class="pcb" class:bare class:is-disabled={disabled} class:is-pending={!shaped}>
  {#each AXES as axis (axis.key)}
    {@const positions = fractions(axis)}
    {@const origin = clamp((axis.origin - axis.min) / (axis.max - axis.min), 0, 1)}
    <div class="pcb-row" class:is-dragging={drag?.axis.key === axis.key}>
      {#if !bare}<span class="pcb-label">{t(axis.labelKey)}</span>{/if}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="pcb-track"
        style:--track={gradient(axis.track)}
        style:--band={membershipMask(positions)}
        onpointerdown={(event) => begin(event, axis, event.currentTarget)}
        onpointermove={move}
        onpointerup={end}
        onpointercancel={end}
        onlostpointercapture={end}
        ondblclick={() => reset(axis)}
      >
        <span class="pcb-dim" aria-hidden="true"></span>
        <span class="pcb-live" aria-hidden="true"></span>
        <span class="pcb-origin" style:left="{origin * 100}%" aria-hidden="true"></span>
        <span
          class="pcb-plateau"
          style:left="{positions[1] * 100}%"
          style:width="{(positions[2] - positions[1]) * 100}%"
          aria-hidden="true"
          onpointerdown={(event) => {
            event.stopPropagation();
            begin(event, axis, event.currentTarget.parentElement, 'body');
          }}
        ></span>
        {#each POINTS as point, index (point)}
          <span
            class="pcb-point"
            class:pcb-point-full={index === 1 || index === 2}
            style:left="{positions[index] * 100}%"
            role="slider"
            tabindex={disabled ? -1 : 0}
            aria-label={`${t(axis.labelKey)}: ${t(`manualEdit.masks.pointColor.barPoint.${point}`)}`}
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={Math.round(positions[index] * 100)}
            onpointerdown={(event) => {
              event.stopPropagation();
              begin(event, axis, event.currentTarget.parentElement, index);
            }}
            onkeydown={(event) => key(event, axis, index)}
          ></span>
        {/each}
        <!-- The lightness a point stands at, while it is dragged. -->
        {#if axis.key === 'lightness' && drag?.axis.key === axis.key && typeof drag.target === 'number'}
          <span class="pcb-value" style:left="{positions[drag.target] * 100}%" aria-hidden="true">{Math.round(positions[drag.target] * 100)}</span>
        {/if}
      </div>
    </div>
  {/each}
</div>

<style>
  .pcb {
    --pcb-label-w: 11ch;
    display: grid;
    gap: var(--space-2xs);
    padding-block: var(--space-3xs);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .pcb.is-disabled {
    opacity: 0.4;
  }
  .pcb-row {
    display: grid;
    grid-template-columns: var(--pcb-label-w) 1fr;
    align-items: center;
    column-gap: var(--space-2xs);
    padding-bottom: var(--space-xs);
  }
  .pcb-label {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: none;
  }
  .pcb-track {
    position: relative;
    height: var(--space-md);
    border-radius: var(--radius);
    cursor: ew-resize;
    touch-action: none;
    user-select: none;
  }
  .pcb-dim,
  .pcb-live {
    position: absolute;
    inset: 3px 0;
    background: var(--track);
    border-radius: var(--radius-sm);
  }
  .pcb-dim {
    filter: grayscale(0.85) brightness(0.45);
  }
  .pcb-live {
    -webkit-mask-image: var(--band);
    mask-image: var(--band);
  }
  .is-pending .pcb-live {
    opacity: 0.55;
  }
  .pcb-origin {
    position: absolute;
    top: 1px;
    bottom: 1px;
    width: 1px;
    background: var(--overlay-chip-text-muted);
    opacity: 0.55;
    transform: translateX(-50%);
    pointer-events: none;
  }
  /* The band is the bright part of the track; it drags as a whole. Its four
     points are knobs under the track: full ones solid, fading ones smaller. */
  .pcb-plateau {
    position: absolute;
    top: 0;
    bottom: 0;
    min-width: var(--space-3xs);
    cursor: grab;
  }
  .is-dragging .pcb-plateau {
    cursor: grabbing;
  }
  .pcb.bare .pcb-row {
    grid-template-columns: 1fr;
  }
  .pcb-point {
    position: absolute;
    top: 100%;
    width: var(--space-sm);
    height: var(--space-sm);
    transform: translateX(-50%);
    cursor: ew-resize;
  }
  /* At rest only the band's two knobs, small and quiet; the row under the
     pointer, in focus or dragged shows all four in full. */
  .pcb-point::after {
    position: absolute;
    inset: var(--space-3xs);
    background: var(--text-muted);
    border-radius: 50%;
    opacity: 0;
    content: '';
    transition: inset var(--dur-press) var(--ease-out), opacity var(--dur-fast) var(--ease-out), background-color var(--dur-fast) var(--ease-hover);
  }
  .pcb-point-full::after {
    opacity: 1;
  }
  .pcb-row:hover .pcb-point::after,
  .pcb-row:focus-within .pcb-point::after,
  .is-dragging .pcb-point::after {
    opacity: 1;
  }
  .pcb-row:hover .pcb-point-full::after,
  .pcb-row:focus-within .pcb-point-full::after,
  .is-dragging .pcb-point-full::after {
    inset: 0;
    background: var(--text-bright);
  }
  .pcb-point:focus-visible {
    outline: none;
  }
  .pcb-row .pcb-point:focus-visible::after,
  .pcb-row.is-dragging .pcb-point-full::after {
    background: var(--primary);
  }
  .pcb-value {
    position: absolute;
    bottom: 100%;
    margin-bottom: var(--space-3xs);
    color: var(--text-bright);
    font: var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    transform: translateX(-50%);
    pointer-events: none;
  }
</style>
