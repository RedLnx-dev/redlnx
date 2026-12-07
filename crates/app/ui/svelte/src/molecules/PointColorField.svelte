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
  // The sample's colour neighbourhood as the native operator sees it: hue
  // around the sample left to right, chroma bottom to top at its lightness,
  // and a lightness strip at its hue. Rust draws both planes and their
  // selection weight; this component only paints them and maps the target
  // marker to Hue, Saturation and Luminance.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy } from 'svelte';
  import { Tween } from 'svelte/motion';
  import { wantsGlide } from '../lib/notify-intent.js';
  import { glideOptions } from '../motion-preference.js';
  import { t } from '../lib/i18n.js';

  let { chart, planes, hue, saturation, brightness, disabled = false, oncommit, ongesture } = $props();

  const FINE_SCALE = 0.3;

  let fieldCanvas = $state(null);
  let stripCanvas = $state(null);
  let fieldBox = $state(null);
  let stripBox = $state(null);
  let drag = $state(null);

  const chroma = $derived(chart?.lch?.[1] ?? 0);
  const lightness = $derived(chart?.lch?.[0] ?? 0);
  const chromaMax = $derived(chart?.chromaMax || 1);
  const lightnessMax = $derived(chart?.lightnessMax || 1);
  // A neutral sample has no hue to turn and no chroma to scale.
  const chromatic = $derived(chroma > 1e-3);
  const source = $derived({ x: 0.5, y: 1 - chroma / chromaMax });
  const target = $derived({
    x: 0.5 + clamp(num(hue, 0), -180, 180) / 360,
    y: 1 - clamp((chroma * clamp(num(saturation, 1), 0, 2)) / chromaMax, 0, 1),
  });
  const stripSource = $derived(1 - lightness / lightnessMax);
  const stripTarget = $derived(
    1 - clamp((lightness * Math.cbrt(clamp(num(brightness, 1), 0, 2))) / lightnessMax, 0, 1),
  );
  const swatch = $derived(rgb(chart?.swatch));
  const edited = $derived(rgb(chart?.edited));

  const marker = new Tween({ x: 0.5, y: 0.5, l: 0.5 });
  let primed = false;
  $effect(() => {
    const next = { x: target.x, y: target.y, l: stripTarget };
    if (drag) return;
    const instant = !primed || !wantsGlide();
    primed = true;
    marker.set(next, glideOptions(instant));
  });

  $effect(() => paint(fieldCanvas, planes?.field));
  $effect(() => paint(stripCanvas, planes?.strip));

  // Selected cells keep their colour; the rest fall to a dim grey of their
  // own brightness, like the range view on the photo.
  function paint(canvas, plane) {
    if (!canvas || !plane?.width || !plane?.height) return;
    canvas.width = plane.width;
    canvas.height = plane.height;
    const context = canvas.getContext('2d');
    const image = context.createImageData(plane.width, plane.height);
    for (let index = 0; index < plane.weight.length; index += 1) {
      const weight = plane.weight[index] / 255;
      const r = plane.rgb[index * 3];
      const g = plane.rgb[index * 3 + 1];
      const b = plane.rgb[index * 3 + 2];
      const grey = (0.3 * r + 0.59 * g + 0.11 * b) * 0.5;
      image.data[index * 4] = grey + (r - grey) * weight;
      image.data[index * 4 + 1] = grey + (g - grey) * weight;
      image.data[index * 4 + 2] = grey + (b - grey) * weight;
      image.data[index * 4 + 3] = 255;
    }
    context.putImageData(image, 0, 0);
  }

  function rgb(bytes) {
    return Array.isArray(bytes) ? `rgb(${bytes[0]} ${bytes[1]} ${bytes[2]})` : 'transparent';
  }

  function num(value, fallback) {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : fallback;
  }

  function round(value, step) {
    return Math.round(value / step) * step;
  }

  function fraction(event, box) {
    const rect = box.getBoundingClientRect();
    return {
      x: clamp((event.clientX - rect.left) / rect.width, 0, 1),
      y: clamp((event.clientY - rect.top) / rect.height, 0, 1),
    };
  }

  function commitField(x, y) {
    const patch = { hue: round(clamp((x - 0.5) * 360, -180, 180), 1) };
    if (chromatic) patch.saturation = round(clamp(((1 - y) * chromaMax) / chroma, 0, 2), 0.01);
    marker.set({ x: 0.5 + patch.hue / 360, y: chromatic ? y : target.y, l: marker.current.l }, { duration: 0 });
    oncommit?.(patch);
  }

  function commitStrip(y) {
    if (lightness <= 1e-4) return;
    const value = round(clamp((((1 - y) * lightnessMax) / lightness) ** 3, 0, 2), 0.01);
    marker.set({ ...marker.current, l: y }, { duration: 0 });
    oncommit?.({ brightness: value });
  }

  function begin(event, mode, box) {
    if (disabled || drag || (event.button !== 0 && event.button !== undefined)) return;
    const point = fraction(event, box);
    drag = { mode, box, pointerId: event.pointerId, x: event.clientX, y: event.clientY, start: point };
    box.setPointerCapture?.(event.pointerId);
    ongesture?.(true, event.pointerId);
    if (mode === 'field') commitField(point.x, point.y);
    else commitStrip(point.y);
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const rect = drag.box.getBoundingClientRect();
    const scale = event.shiftKey ? FINE_SCALE : 1;
    const x = clamp(drag.start.x + ((event.clientX - drag.x) / rect.width) * scale, 0, 1);
    const y = clamp(drag.start.y + ((event.clientY - drag.y) / rect.height) * scale, 0, 1);
    if (drag.mode === 'field') commitField(x, y);
    else commitStrip(y);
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

  function fieldKey(event) {
    const step = event.shiftKey ? 10 : 1;
    const current = { hue: num(hue, 0), saturation: num(saturation, 1) };
    if (event.key === 'ArrowLeft') oncommit?.({ hue: clamp(current.hue - step, -180, 180) });
    else if (event.key === 'ArrowRight') oncommit?.({ hue: clamp(current.hue + step, -180, 180) });
    else if (event.key === 'ArrowUp' && chromatic) oncommit?.({ saturation: round(clamp(current.saturation + step / 100, 0, 2), 0.01) });
    else if (event.key === 'ArrowDown' && chromatic) oncommit?.({ saturation: round(clamp(current.saturation - step / 100, 0, 2), 0.01) });
    else return;
    event.preventDefault();
  }

  function stripKey(event) {
    const step = event.shiftKey ? 0.1 : 0.01;
    const current = num(brightness, 1);
    if (event.key === 'ArrowUp') oncommit?.({ brightness: round(clamp(current + step, 0, 2), 0.01) });
    else if (event.key === 'ArrowDown') oncommit?.({ brightness: round(clamp(current - step, 0, 2), 0.01) });
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onblur={end} />

<div class="pc-field" class:is-disabled={disabled} class:is-dragging={Boolean(drag)}>
  <div class="pc-planes">
    <button
      type="button"
      class="pc-plane pc-plane-field"
      bind:this={fieldBox}
      {disabled}
      aria-label={t('manualEdit.masks.pointColor.field')}
      onpointerdown={(event) => begin(event, 'field', fieldBox)}
      onpointermove={move}
      onpointerup={end}
      onpointercancel={end}
      onlostpointercapture={end}
      ondblclick={() => oncommit?.({ hue: 0, saturation: 1 })}
      onkeydown={fieldKey}
    >
      <canvas bind:this={fieldCanvas} aria-hidden="true"></canvas>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        <line class="pc-axis" x1="50" y1="0" x2="50" y2="100" />
        {#if chromatic}
          <line
            class="pc-shift"
            x1={source.x * 100}
            y1={source.y * 100}
            x2={marker.current.x * 100}
            y2={marker.current.y * 100}
          />
        {/if}
      </svg>
      <span class="pc-mark pc-mark-source" style:left="{source.x * 100}%" style:top="{source.y * 100}%"></span>
      <span
        class="pc-mark pc-mark-target"
        style:left="{marker.current.x * 100}%"
        style:top="{marker.current.y * 100}%"
        style:background={edited}
      ></span>
    </button>
    <button
      type="button"
      class="pc-plane pc-plane-strip"
      bind:this={stripBox}
      {disabled}
      aria-label={t('manualEdit.masks.pointColor.brightness')}
      onpointerdown={(event) => begin(event, 'strip', stripBox)}
      onpointermove={move}
      onpointerup={end}
      onpointercancel={end}
      onlostpointercapture={end}
      ondblclick={() => oncommit?.({ brightness: 1 })}
      onkeydown={stripKey}
    >
      <canvas bind:this={stripCanvas} aria-hidden="true"></canvas>
      <span class="pc-tick" style:top="{stripSource * 100}%"></span>
      <span class="pc-mark pc-mark-strip" style:top="{marker.current.l * 100}%"></span>
    </button>
  </div>
  <div class="pc-compare" aria-hidden="true">
    <span style:background={swatch}></span>
    <span style:background={edited}></span>
  </div>
</div>

<style>
  .pc-field {
    display: grid;
    gap: var(--space-2xs);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .pc-field.is-disabled {
    opacity: 0.4;
  }
  .pc-planes {
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--space-md);
    gap: var(--space-2xs);
    aspect-ratio: 2.15 / 1;
  }
  .pc-plane {
    position: relative;
    min-width: 0;
    padding: 0;
    overflow: hidden;
    background: var(--bg-input);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
  }
  .pc-plane:disabled {
    cursor: default;
  }
  .pc-plane:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .pc-plane-strip {
    cursor: ns-resize;
  }
  .pc-plane canvas,
  .pc-plane svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .pc-plane svg {
    overflow: visible;
    pointer-events: none;
  }
  .pc-axis {
    stroke: var(--overlay-chip-text);
    stroke-opacity: 0.18;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .pc-shift {
    stroke: var(--overlay-chip-text);
    stroke-opacity: 0.7;
    stroke-width: 1;
    stroke-dasharray: 2 3;
    vector-effect: non-scaling-stroke;
  }
  .pc-mark {
    position: absolute;
    box-sizing: border-box;
    border-radius: 50%;
    transform: translate(-50%, -50%);
    pointer-events: none;
  }
  .pc-mark-source {
    width: 9px;
    height: 9px;
    border: 1.5px solid var(--overlay-chip-text-muted);
    box-shadow: 0 0 0 1px var(--overlay-track-border);
  }
  .pc-mark-target {
    width: 14px;
    height: 14px;
    border: 2px solid var(--overlay-chip-text);
    box-shadow: 0 0 0 1px var(--overlay-track-border), 0 0 var(--space-2xs) var(--overlay-track-border);
  }
  .pc-mark-strip {
    left: 50%;
    width: calc(100% + 4px);
    height: 6px;
    border: 1.5px solid var(--overlay-chip-text);
    border-radius: var(--radius);
    box-shadow: 0 0 0 1px var(--overlay-track-border);
  }
  .pc-tick {
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    background: var(--overlay-chip-text-muted);
    opacity: 0.6;
    pointer-events: none;
  }
  .is-dragging .pc-mark-target {
    width: 16px;
    height: 16px;
  }
  .pc-compare {
    display: grid;
    grid-template-columns: 1fr 1fr;
    height: var(--space-sm);
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
  }
</style>
