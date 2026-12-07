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
  // Two ends of one hue band on the colour line of the hues the control spans.
  // The track token paints the operator's arc; outside the band it dims. Both
  // ends commit in one store change.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy } from 'svelte';
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import { beginDevelopDrag, endDevelopDrag } from '../lib/develop-drag.js';
  import { t } from '../lib/i18n.js';

  // spec: { lowPath, highPath, labelKey, lowLabelKey, highLabelKey,
  //         defaults: [low, high], minSpan, trackClass }
  let { spec } = $props();

  const FINE_SCALE = 0.2;

  const read = (state, path) =>
    path.split('.').reduce((value, key) => (value == null ? value : value[key]), state?.adjustments);
  const ends = selectReadable(
    (state) => [read(state, spec.lowPath), read(state, spec.highPath)],
    (a, b) => a[0] === b[0] && a[1] === b[1],
  );
  const low = $derived(Number($ends[0] ?? spec.defaults[0]));
  const high = $derived(Number($ends[1] ?? spec.defaults[1]));
  const modified = $derived(low !== spec.defaults[0] || high !== spec.defaults[1]);

  let drag = $state(null);

  function commit(nextLow, nextHigh) {
    const lo = Math.round(nextLow);
    const hi = Math.round(nextHigh);
    if (lo === low && hi === high) return;
    manualEdit.setAdjustmentsPaths(
      [
        [spec.lowPath, lo],
        [spec.highPath, hi],
      ],
      spec.lowPath,
    );
  }

  // Moving one end keeps the band at least `minSpan` wide.
  function moveEnd(which, value, from = [low, high]) {
    if (which === 0) commit(clamp(value, 0, from[1] - spec.minSpan), from[1]);
    else commit(from[0], clamp(value, from[0] + spec.minSpan, 100));
  }

  function valueAt(event, box) {
    const rect = box.getBoundingClientRect();
    return clamp(((event.clientX - rect.left) / rect.width) * 100, 0, 100);
  }

  function begin(event, which = null) {
    if (drag || event.button !== 0) return;
    const box = event.currentTarget.closest('.hue-range-track');
    const value = valueAt(event, box);
    const end = which ?? (Math.abs(value - low) <= Math.abs(value - high) ? 0 : 1);
    drag = { box, end, pointerId: event.pointerId, x: event.clientX, start: [low, high] };
    box.setPointerCapture?.(event.pointerId);
    beginDevelopDrag(event.pointerId, spec.lowPath);
    if (which === null) moveEnd(end, value);
    event.preventDefault();
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const rect = drag.box.getBoundingClientRect();
    const delta = ((event.clientX - drag.x) / rect.width) * 100 * (event.shiftKey ? FINE_SCALE : 1);
    moveEnd(drag.end, drag.start[drag.end] + delta, drag.start);
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { box, pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && box.hasPointerCapture?.(event.pointerId)) {
      box.releasePointerCapture(event.pointerId);
    }
    endDevelopDrag(pointerId);
  }
  onDestroy(end);

  function key(event, which) {
    const direction = event.key === 'ArrowLeft' || event.key === 'ArrowDown' ? -1 : event.key === 'ArrowRight' || event.key === 'ArrowUp' ? 1 : 0;
    if (!direction) return;
    event.preventDefault();
    moveEnd(which, (which === 0 ? low : high) + direction * (event.shiftKey ? 10 : 1));
  }
</script>

<svelte:window onblur={end} />

<div class="hue-range" class:is-dragging={drag !== null}>
  <span class="hue-range-label">{t(spec.labelKey)}</span>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="hue-range-track {spec.trackClass}"
    style:--low="{low}%"
    style:--high="{high}%"
    onpointerdown={(event) => begin(event)}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    ondblclick={() => commit(spec.defaults[0], spec.defaults[1])}
  >
    <span class="hue-range-line" aria-hidden="true"></span>
    {#each [low, high] as value, index (index)}
      <span
        class="hue-range-thumb"
        style:left="{value}%"
        role="slider"
        tabindex="0"
        aria-label={t(index === 0 ? spec.lowLabelKey : spec.highLabelKey)}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={value}
        onpointerdown={(event) => {
          event.stopPropagation();
          begin(event, index);
        }}
        onkeydown={(event) => key(event, index)}
      ></span>
    {/each}
  </div>
  <span class="hue-range-value" class:is-modified={modified}>{low}–{high}</span>
</div>

<style>
  .hue-range {
    display: grid;
    grid-template-columns: 11ch 1fr 42px;
    align-items: center;
    column-gap: var(--space-2xs);
    /* The pitch of the slider rows it sits between. */
    padding-block: var(--space-3xs);
  }
  .hue-range-label {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: none;
  }
  .hue-range-track {
    position: relative;
    height: var(--slider-hit-size);
    cursor: pointer;
    touch-action: none;
  }
  .hue-range-line {
    position: absolute;
    inset-inline: 0;
    top: 50%;
    height: var(--space-3xs);
    transform: translateY(-50%);
    background: var(--hue-range-line);
    mask-image: linear-gradient(
      90deg,
      rgb(0 0 0 / 0.25) 0 var(--low),
      rgb(0 0 0) var(--low) var(--high),
      rgb(0 0 0 / 0.25) var(--high) 100%
    );
  }
  .hue-range-track.me-defringe-purple-hue {
    --hue-range-line: var(--defringe-purple-hue-line);
  }
  .hue-range-track.me-defringe-green-hue {
    --hue-range-line: var(--defringe-green-hue-line);
  }
  .hue-range-thumb {
    position: absolute;
    top: 50%;
    width: var(--slider-thumb-width);
    height: var(--slider-thumb-height);
    background: var(--bg-elevated);
    border: 1px solid color-mix(in srgb, var(--text-muted) 72%, transparent);
    border-radius: var(--radius-sm);
    box-shadow: inset 0 0 0 1px var(--surface-glint);
    transform: translate(-50%, -50%);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  /* A 24 px hit area (WCAG 2.5.8) around the thumb, drawn by nothing. Two
     thumbs closer than that share the gap; the one on top takes the press. */
  .hue-range-thumb::before {
    content: "";
    position: absolute;
    inset: calc((var(--slider-thumb-height) - 24px) / 2) calc((var(--slider-thumb-width) - 24px) / 2);
  }
  .hue-range:hover .hue-range-thumb,
  .hue-range.is-dragging .hue-range-thumb,
  .hue-range-thumb:focus-visible {
    border-color: var(--primary);
    outline: none;
  }
  .hue-range-value {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
    user-select: none;
  }
  .hue-range-value.is-modified {
    font-weight: 600;
  }
  .hue-range:hover .hue-range-value,
  .hue-range.is-dragging .hue-range-value {
    color: var(--primary);
  }
</style>
