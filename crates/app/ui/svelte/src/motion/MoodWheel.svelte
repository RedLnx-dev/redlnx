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
  import { onDestroy, onMount } from 'svelte';
  import { cleanSettings, createRenderer } from './motion-gl.js';
  import { FINE_SCALE, arrowStep, frameLoop, mountSurface, observeMotion, observeTheme, themePalette } from './surface-kit.js';
  import { moodWheel } from './surfaces.js';
  import { t } from '../lib/i18n.js';

  // Mood colour wheel (surfaces.js) for the engine's MoodPositions. `value` is { shadows,
  // midtones, highlights, global }, each [x, y] in -100..100: radius = saturation (up to 100),
  // angle = hue counter-clockwise from the right. A drag moves the active point or picks up
  // another zone's; tabs choose too. Shift = precision. oninput({ zone, point }) while dragging
  // or holding a key, oncommit on release; double click recentres. Redraws only when live, at
  // most maxFps. `decimals`: point precision (finer keeps a faint tint's hue from stepping).
  // onzone(key) reports the active zone.
  let { value = {}, zone = 'midtones', disabled = false, decimals = 0, maxFps = 30, maxDpr = 2, oninput, oncommit, onzone } = $props();

  const ZONES = [
    { key: 'shadows', labelKey: 'manualEdit.colorGrading.shadows', shortKey: 'mood.wheel.shadowsShort' },
    { key: 'midtones', labelKey: 'manualEdit.colorGrading.midtones', shortKey: 'mood.wheel.midtonesShort' },
    { key: 'highlights', labelKey: 'manualEdit.colorGrading.highlights', shortKey: 'mood.wheel.highlightsShort' },
    { key: 'global', labelKey: 'manualEdit.colorGrading.global', shortKey: 'mood.wheel.globalShort' },
  ];
  // Wheel radius as a fraction of the box's side (surfaces.js draws it at 0.46).
  const RADIUS = 0.46;
  // Pointer distance in CSS px within which a drag picks up another zone's point.
  const PICK_PX = 10;
  // A point under the pointer this long shows its zone's name beside it.
  const NAME_DELAY_MS = 600;
  const ACTIVITY_RATE = 8;
  const GLIDE_RATE = 14;
  const HOVER_ACTIVITY = 0.5;
  const BASE = cleanSettings({ opacity: 100 });

  let box = $state(null);
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let ready = $state(false);
  let active = $state(ZONES.findIndex((z) => z.key === zone));
  let drag = $state(null);
  let live = $state(null);
  let hovering = $state(false);
  let named = $state(-1);
  let pointed = -1;
  let nameTimer = null;
  let keying = $state(false);
  let motionAllowed = $state(true);
  let renderer = null;
  let palette = null;
  let shown = null;
  let activity = 0;

  const clampPoint = (point) => {
    const [x, y] = Array.isArray(point) ? point.map((v) => (Number.isFinite(Number(v)) ? Number(v) : 0)) : [0, 0];
    const r = Math.hypot(x, y);
    const k = r > 100 ? 100 / r : 1;
    const q = 10 ** decimals;
    return [Math.round(x * k * q) / q, Math.round(y * k * q) / q];
  };
  const points = $derived(ZONES.map((z, i) => (live?.index === i ? live.point : clampPoint(value?.[z.key]))));
  const turning = $derived(Boolean(drag) || keying);
  const goal = () => (turning ? 1 : hovering ? HOVER_ACTIVITY : 0);
  const tabs = $derived(ZONES.map((z) => ({ key: z.key, label: t(z.labelKey) })));
  const label = $derived.by(() => {
    const [x, y] = points[active];
    return t('mood.wheel.value', {
      zone: t(ZONES[active].labelKey),
      hue: Math.round(((Math.atan2(y, x) * 180) / Math.PI + 360) % 360),
      saturation: Math.round(Math.hypot(x, y)),
    });
  });

  function paint() {
    if (!renderer || !width || !height || !shown) return;
    palette ??= themePalette(box);
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    const values = [...shown.flatMap(([x, y]) => [x / 100, y / 100]), active, activity, ...palette.base, ...palette.ink];
    renderer.draw(moodWheel, { ...BASE, color: palette.accent, values }, 0, Math.round(width * dpr), Math.round(height * dpr), dpr);
  }

  const settled = () => Math.abs(activity - goal()) < 0.005 && shown.every(([x, y], i) => Math.abs(x - points[i][0]) < 0.05 && Math.abs(y - points[i][1]) < 0.05);

  const loop = frameLoop(
    () => maxFps,
    (ms) => {
      activity += (goal() - activity) * (1 - Math.exp((-ACTIVITY_RATE * ms) / 1000));
      const ease = 1 - Math.exp((-GLIDE_RATE * ms) / 1000);
      shown = shown.map(([x, y], i) => (turning && i === active ? [...points[i]] : [x + (points[i][0] - x) * ease, y + (points[i][1] - y) * ease]));
      const rest = settled();
      if (rest) {
        activity = goal();
        shown = points.map((point) => [...point]);
      }
      paint();
      return !rest;
    },
  );

  $effect(() => {
    const target = points;
    void [width, height, ready, active, hovering, turning, motionAllowed];
    if (!shown || !motionAllowed) {
      // First paint, or motion off: the points sit on their values and nothing eases.
      shown = target.map((point) => [...point]);
      activity = goal();
      loop.stop();
      paint();
    } else if (!loop.running() && !settled()) {
      loop.start();
    } else if (!loop.running()) {
      paint();
    }
  });

  // Pointer offset from the wheel's centre, in wheel units (100 at the rim), y up.
  function toWheel(event) {
    const rect = box.getBoundingClientRect();
    const radius = Math.min(rect.width, rect.height) * RADIUS;
    return {
      x: ((event.clientX - rect.left - rect.width / 2) / radius) * 100,
      y: (-(event.clientY - rect.top - rect.height / 2) / radius) * 100,
      perPx: 100 / radius,
    };
  }

  function set(index, point) {
    const next = clampPoint(point);
    if (live?.index === index && live.point[0] === next[0] && live.point[1] === next[1]) return;
    live = { index, point: next };
    oninput?.({ zone: ZONES[index].key, point: next });
  }

  function commit() {
    if (!live) return;
    const { index, point } = live;
    live = null;
    oncommit?.({ zone: ZONES[index].key, point });
  }

  // The zone whose point is under the pointer, named after NAME_DELAY_MS; -1 clears it.
  function point(index) {
    if (index === pointed) return;
    pointed = index;
    named = -1;
    clearTimeout(nameTimer);
    if (index >= 0) nameTimer = setTimeout(() => (named = index), NAME_DELAY_MS);
  }

  // Where a zone's name sits: beside its point, on the side toward the centre past mid-rim.
  const nameAt = (index) => {
    const [x, y] = points[index];
    const radius = Math.min(width, height) * RADIUS;
    return { left: width / 2 + (x / 100) * radius, top: height / 2 - (y / 100) * radius, flip: x > 40 };
  };

  function begin(event) {
    if (disabled || drag || (event.button !== 0 && event.button !== undefined)) return;
    point(-1);
    const at = toWheel(event);
    // Starting on another zone's point picks that zone up; anywhere else moves the active one.
    const near = points.findIndex(([x, y], i) => i !== active && Math.hypot(x - at.x, y - at.y) / at.perPx <= PICK_PX);
    if (near >= 0) {
      active = near;
      onzone?.(ZONES[near].key);
    }
    drag = { pointerId: event.pointerId, x: event.clientX, y: event.clientY, start: near >= 0 ? [...points[near]] : [at.x, at.y] };
    box.setPointerCapture?.(event.pointerId);
    set(active, drag.start);
  }

  function move(event) {
    if (!drag) {
      const at = toWheel(event);
      point(disabled ? -1 : points.findIndex(([x, y]) => Math.hypot(x - at.x, y - at.y) / at.perPx <= PICK_PX));
      return;
    }
    if (event.pointerId !== drag.pointerId) return;
    const { perPx } = toWheel(event);
    const scale = (event.shiftKey ? FINE_SCALE : 1) * perPx;
    set(active, [drag.start[0] + (event.clientX - drag.x) * scale, drag.start[1] - (event.clientY - drag.y) * scale]);
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && box?.hasPointerCapture?.(pointerId)) box.releasePointerCapture(pointerId);
    commit();
  }
  onDestroy(end);

  function reset() {
    if (disabled) return;
    set(active, [0, 0]);
    commit();
  }

  const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };

  function keydown(event) {
    const dir = ARROWS[event.key];
    if (disabled || !dir) return;
    event.preventDefault();
    const [x, y] = live?.index === active ? live.point : points[active];
    keying = true;
    set(active, [x + dir[0] * arrowStep(event), y + dir[1] * arrowStep(event)]);
  }

  function keyup(event) {
    if (!ARROWS[event.key]) return;
    commit();
    keying = false;
  }

  function blur() {
    commit();
    keying = false;
  }

  function select(key) {
    commit();
    active = ZONES.findIndex((z) => z.key === key);
    onzone?.(key);
  }

  onMount(() => {
    const unmount = mountSurface(canvas, createRenderer, {
      changed: (next) => {
        renderer = next;
        ready = Boolean(next);
      },
      resized: (w, h) => {
        width = w;
        height = h;
      },
    });
    const unmotion = observeMotion((allowed) => (motionAllowed = allowed));
    const untheme = observeTheme(() => {
      palette = null;
      if (!loop.running()) paint();
    });
    return () => {
      clearTimeout(nameTimer);
      untheme();
      unmotion();
      loop.stop();
      unmount();
      renderer = null;
    };
  });
</script>

<svelte:window onblur={end} />

<div class="mood-wheel" class:is-disabled={disabled} role="group" aria-label={t('mood.wheel.label')}>
  <!-- Four explicit, always-clickable zone tabs (Shadows / Midtones / Highlights / Global)
       with active indicator and dot on any graded zone. -->
  <div class="mood-wheel-zones" role="tablist" aria-label={t('mood.wheel.label')}>
    {#each ZONES as z, i (z.key)}
      {@const graded = points[i][0] !== 0 || points[i][1] !== 0}
      <button
        type="button"
        role="tab"
        class="mood-wheel-zone"
        class:is-active={active === i}
        class:is-graded={graded}
        aria-selected={active === i}
        title={t(z.labelKey)}
        {disabled}
        onclick={() => select(z.key)}
      >
        <span class="mood-wheel-zone-full">{t(z.labelKey)}</span>
        <span class="mood-wheel-zone-short">{t(z.shortKey)}</span>
        {#if graded}<span class="mood-wheel-zone-dot" aria-hidden="true"></span>{/if}
      </button>
    {/each}
  </div>
  <button
    type="button"
    class="mood-wheel-box"
    class:is-dragging={Boolean(drag)}
    bind:this={box}
    {disabled}
    aria-label={label}
    onpointerdown={begin}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    onpointerenter={() => (hovering = true)}
    onpointerleave={() => {
      hovering = false;
      point(-1);
    }}
    ondblclick={reset}
    onkeydown={keydown}
    onkeyup={keyup}
    onblur={blur}
  >
    <canvas bind:this={canvas} aria-hidden="true"></canvas>
    {#if named >= 0 && !drag}
      {@const at = nameAt(named)}
      <span
        class="mood-wheel-name"
        class:is-flipped={at.flip}
        style:--name-x={`${at.left}px`}
        style:--name-y={`${at.top}px`}
        aria-hidden="true">{tabs[named].label}</span
      >
    {/if}
  </button>
</div>

<style>
  /* As tall as its row: the zones on top, the wheel in what is left, drawn at its short side. */
  .mood-wheel {
    container-type: inline-size;
    container-name: mood-wheel;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    gap: var(--space-2xs);
    min-width: 0;
    min-height: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .mood-wheel.is-disabled {
    opacity: 0.4;
  }
  .mood-wheel-zones {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    width: 100%;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
    overflow: hidden;
  }
  .mood-wheel-zone {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: 0;
    height: var(--space-md);
    padding: 0 var(--space-3xs);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-weight: 600;
    line-height: 1;
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .mood-wheel-zone:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text);
  }
  .mood-wheel-zone.is-active {
    background: var(--bg-subtle);
    color: var(--text-bright);
    box-shadow: inset 0 -2px 0 0 var(--primary);
  }
  .mood-wheel-zone:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-wheel-zone:disabled {
    cursor: default;
  }
  .mood-wheel-zone-full,
  .mood-wheel-zone-short {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mood-wheel-zone-full {
    display: none;
  }
  .mood-wheel-zone-short {
    display: block;
  }
  @container mood-wheel (min-width: 380px) {
    .mood-wheel-zone-full {
      display: block;
    }
    .mood-wheel-zone-short {
      display: none;
    }
  }
  .mood-wheel-zone-dot {
    width: var(--space-3xs);
    height: var(--space-3xs);
    flex: none;
    border-radius: 50%;
    background: var(--primary);
  }
  .mood-wheel-box {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    min-height: 0;
    padding: 0;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--radius);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
  }
  .mood-wheel-box:disabled {
    cursor: default;
  }
  .mood-wheel-box:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-wheel-box.is-dragging {
    cursor: none;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .mood-wheel-name {
    position: absolute;
    left: var(--name-x);
    top: var(--name-y);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--bg-input) 90%, transparent);
    color: var(--text);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    line-height: 1;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    white-space: nowrap;
    pointer-events: none;
    transform: translate(var(--space-sm), -50%);
  }
  .mood-wheel-name.is-flipped {
    transform: translate(calc(-100% - var(--space-sm)), -50%);
  }
</style>
