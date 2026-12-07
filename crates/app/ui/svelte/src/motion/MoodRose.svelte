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
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy, onMount, untrack } from 'svelte';
  import { cleanSettings, createRenderer, effectTime } from './motion-gl.js';
  import { FINE_SCALE, arrowStep, decodeImage, frameLoop, mountSurface, observeMotion, observeTheme, themePalette } from './surface-kit.js';
  import { moodRose } from './surfaces.js';
  import { t } from '../lib/i18n.js';

  // Mood rose pad (surfaces.js). x: Dreamy (-100) to Crispy (100), y: Airy (-100) to Moody
  // (100), the engine's rose_x / rose_y. `image`: blob URL, decoded image, canvas or ImageBitmap.
  // `graded`: the image is the engine's preview at this point, shown as is; else a stand-in
  // grade. `character`: hint opacity. Shift = precision. oninput({ x, y }) while dragging or
  // holding a key, oncommit on release; double click recentres. Redraws only in a gesture or
  // under the pointer, at most maxFps; with motion off a still frame.
  let { x = 0, y = 0, image = null, graded = false, character = 0.3, disabled = false, maxFps = 30, maxDpr = 2, oninput, oncommit } = $props();

  const RANGE = 100;
  // The point travels inside this margin of the inner stage, so at ±100 the
  // cursor ring stays whole inside the frame.
  const INSET = 0.06;
  // How fast the field comes alive and comes to rest, and how fast the point glides to a value
  // set from outside, 1/s. Under the pointer the field lives at HOVER_ENERGY, in a gesture at 1.
  const ENERGY_RATE = 5;
  const GLIDE_RATE = 12;
  const HOVER_ENERGY = 0.3;
  const KEY_IDLE_MS = 800;
  const SPEED = 40;
  const BASE = cleanSettings({ speed: SPEED, opacity: 100 });
  // Long side of the photo as uploaded: the filmstrip's 360 px thumbnail as it is, a larger
  // preview shrunk, so each photo change uploads little.
  const PHOTO_PX = 512;

  let pad = $state(null);
  let stage = $state(null);
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let ready = $state(false);
  let drag = $state(null);
  let live = $state(null);
  let hovering = $state(false);
  let keying = $state(false);
  let motionAllowed = $state(true);
  let renderer = null;
  let clock = 0;
  let energy = 0;
  let shown = null;
  let palette = null;
  let keyTimer = null;
  // The decoded image; photoRevision tells the upload effect a new one arrived.
  let photo = null;
  let photoRevision = $state(0);

  const clampValue = (v) => Math.max(-RANGE, Math.min(RANGE, Number.isFinite(Number(v)) ? Number(v) : 0));
  const value = $derived(live ?? { x: clampValue(x), y: clampValue(y) });
  const active = $derived(Boolean(drag) || hovering || keying);
  const label = $derived(
    t('mood.rose.value', {
      label: t('mood.rose.label'),
      horizontal: t(value.x < 0 ? 'mood.rose.dreamy' : 'mood.rose.crispy'),
      h: Math.abs(Math.round(value.x)),
      vertical: t(value.y < 0 ? 'mood.rose.airy' : 'mood.rose.moody'),
      v: Math.abs(Math.round(value.y)),
    }),
  );
  // How far the point is toward each edge, 0..1: the edge's name brightens with it.
  const toward = $derived({
    dreamy: Math.max(-value.x, 0) / RANGE,
    crispy: Math.max(value.x, 0) / RANGE,
    moody: Math.max(value.y, 0) / RANGE,
    airy: Math.max(-value.y, 0) / RANGE,
  });
  // An edge's name, with how far the point is toward it once it is.
  const edge = (key) => {
    const amount = Math.round(toward[key] * RANGE);
    return amount > 0 ? `${t(`mood.rose.${key}`)} ${amount}` : t(`mood.rose.${key}`);
  };

  function paint() {
    if (!renderer || !width || !height || !shown) return;
    palette ??= themePalette(pad);
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    const values = [(shown.x / RANGE + 1) / 2, (1 - shown.y / RANGE) / 2, energy, INSET, ...palette.dark, ...palette.light, graded ? 1 : 0, character];
    renderer.draw(moodRose, { ...BASE, color: palette.accent, values }, clock, Math.round(width * dpr), Math.round(height * dpr), dpr);
  }

  const settledAt = (target) => Math.abs(shown.x - target.x) < 0.05 && Math.abs(shown.y - target.y) < 0.05;

  const loop = frameLoop(
    () => maxFps,
    (ms) => {
      const goal = drag || keying ? 1 : hovering ? HOVER_ENERGY : 0;
      energy += (goal - energy) * (1 - Math.exp((-ENERGY_RATE * ms) / 1000));
      clock += effectTime(ms, SPEED) * energy;
      const target = value;
      if (drag || keying) {
        shown = { ...target };
      } else {
        const k = 1 - Math.exp((-GLIDE_RATE * ms) / 1000);
        shown = { x: shown.x + (target.x - shown.x) * k, y: shown.y + (target.y - shown.y) * k };
      }
      const rest = !active && energy < 0.005 && settledAt(target);
      if (rest) {
        energy = 0;
        shown = { ...target };
      }
      paint();
      return !rest;
    },
  );

  $effect(() => {
    const target = value;
    void [width, height, ready, active, motionAllowed, graded, character];
    if (!shown || !motionAllowed) {
      // First paint, or motion off: the point sits on its value and the scene holds still.
      shown = { ...target };
      energy = 0;
      loop.stop();
      paint();
    } else if (!loop.running() && (active || energy > 0 || !settledAt(target))) {
      loop.start();
    } else if (!loop.running()) {
      paint();
    }
  });

  // Decode off the main thread, shrunk to PHOTO_PX; newest image wins. A failed load keeps the
  // last image (a viewer frame may be released before it is read).
  $effect(() => {
    const source = image;
    let stale = false;
    if (!source) {
      if (photo) {
        photo.close();
        photo = null;
        untrack(() => (photoRevision += 1));
      }
      return;
    }
    decodeImage(source, PHOTO_PX).then(
      (next) => {
        if (stale) {
          next.close();
          return;
        }
        const previous = photo;
        photo = next;
        photoRevision += 1;
        previous?.close();
      },
      (error) => {
        if (!stale) console.error(`[motion] rose photo: ${error.message}`);
      },
    );
    return () => {
      stale = true;
    };
  });

  // Uploads the photo, again after a lost context comes back.
  $effect(() => {
    void [ready, photoRevision];
    renderer?.setImage(photo);
    if (!loop.running()) untrack(paint);
  });

  // Fraction of the point's travel 0..1 (y down) to a value, and a pointer to that fraction.
  const toValue = (fx, fy) => ({ x: Math.round((fx * 2 - 1) * RANGE), y: Math.round((1 - fy * 2) * RANGE) });
  const travel = (client, start, size) => clamp((client - start) / size - INSET, 0, 1 - 2 * INSET) / (1 - 2 * INSET);

  function set(next) {
    if (live && next.x === live.x && next.y === live.y) return;
    live = next;
    oninput?.({ ...next });
  }

  function commit() {
    if (!live) return;
    const final = { ...live };
    live = null;
    oncommit?.(final);
  }

  function begin(event) {
    if (disabled || drag || (event.button !== 0 && event.button !== undefined)) return;
    const rect = (stage || pad).getBoundingClientRect();
    const start = { x: travel(event.clientX, rect.left, rect.width), y: travel(event.clientY, rect.top, rect.height) };
    drag = { pointerId: event.pointerId, x: event.clientX, y: event.clientY, start };
    pad.setPointerCapture?.(event.pointerId);
    set(toValue(start.x, start.y));
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const rect = (stage || pad).getBoundingClientRect();
    const scale = (event.shiftKey ? FINE_SCALE : 1) / (1 - 2 * INSET);
    const fx = clamp(drag.start.x + ((event.clientX - drag.x) / rect.width) * scale, 0, 1);
    const fy = clamp(drag.start.y + ((event.clientY - drag.y) / rect.height) * scale, 0, 1);
    set(toValue(fx, fy));
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && pad?.hasPointerCapture?.(pointerId)) pad.releasePointerCapture(pointerId);
    commit();
  }
  onDestroy(end);

  function reset() {
    if (disabled) return;
    set({ x: 0, y: 0 });
    commit();
  }

  const KEYS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };

  function keydown(event) {
    const dir = KEYS[event.key];
    if (disabled || !dir) return;
    event.preventDefault();
    const step = arrowStep(event);
    const from = live ?? value;
    keying = true;
    clearTimeout(keyTimer);
    set({ x: clampValue(from.x + dir[0] * step), y: clampValue(from.y + dir[1] * step) });
  }

  function keyup(event) {
    if (!KEYS[event.key]) return;
    commit();
    clearTimeout(keyTimer);
    keyTimer = setTimeout(() => (keying = false), KEY_IDLE_MS);
  }

  function blur() {
    commit();
    keying = false;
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
      untheme();
      unmotion();
      clearTimeout(keyTimer);
      loop.stop();
      unmount();
      renderer = null;
      photo?.close();
    };
  });
</script>

<svelte:window onblur={end} />

<div class="mood-rose" class:is-disabled={disabled} class:is-dragging={Boolean(drag)}>
  <button
    type="button"
    class="mood-rose-pad"
    bind:this={pad}
    {disabled}
    aria-label={label}
    onpointerdown={begin}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    onpointerenter={() => (hovering = true)}
    onpointerleave={() => (hovering = false)}
    ondblclick={reset}
    onkeydown={keydown}
    onkeyup={keyup}
    onblur={blur}
  >
    <span class="mood-rose-edge is-top" class:is-lit={toward.moody > 0} style:--toward={toward.moody} aria-hidden="true">
      <svg class="mood-rose-icon" viewBox="0 0 16 16">
        <path d="M10.8 3.2a5.2 5.2 0 1 0 1.8 9.2 4.1 4.1 0 1 1-1.8-9.2Z" />
      </svg>
      <span>{edge('moody')}</span>
    </span>
    <span class="mood-rose-edge is-left" class:is-lit={toward.dreamy > 0} style:--toward={toward.dreamy} aria-hidden="true">
      <svg class="mood-rose-icon" viewBox="0 0 16 16">
        <circle cx="6.2" cy="8" r="3.6" />
        <circle cx="9.8" cy="8" r="3.6" stroke-dasharray="1.6 1.5" />
      </svg>
      <span>{edge('dreamy')}</span>
    </span>
    <div class="mood-rose-stage" bind:this={stage}>
      <canvas bind:this={canvas} aria-hidden="true"></canvas>
    </div>
    <span class="mood-rose-edge is-right" class:is-lit={toward.crispy > 0} style:--toward={toward.crispy} aria-hidden="true">
      <svg class="mood-rose-icon" viewBox="0 0 16 16">
        <path d="M8 2.2 13.6 8 8 13.8 2.4 8Z" />
        <path d="M8 5.2 10.6 8 8 10.8 5.4 8Z" fill="currentColor" stroke="none" />
      </svg>
      <span>{edge('crispy')}</span>
    </span>
    <span class="mood-rose-edge is-bottom" class:is-lit={toward.airy > 0} style:--toward={toward.airy} aria-hidden="true">
      <svg class="mood-rose-icon" viewBox="0 0 16 16">
        <path d="M2.2 11.5h11.6M4.4 11.5a3.6 3.6 0 0 1 7.2 0M8 3.6v2.2M3.8 6l1.3 1.3M12.2 6l-1.3 1.3" />
      </svg>
      <span>{edge('airy')}</span>
    </span>
  </button>
</div>

<style>
  /* The pad fills the box its host gives the rose: a 3x3 darkroom matte frames
     the photo cleanly so the four cardinal coordinates never bleed or overhang. */
  .mood-rose {
    display: grid;
    min-width: 0;
    min-height: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .mood-rose.is-disabled {
    opacity: 0.4;
  }
  .mood-rose-pad {
    --rose-rail: calc(var(--fs-3xs) + var(--space-xs) * 2);
    position: relative;
    display: grid;
    grid-template-columns: var(--rose-rail) minmax(0, 1fr) var(--rose-rail);
    grid-template-rows: var(--rose-rail) minmax(0, 1fr) var(--rose-rail);
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    padding: 0;
    overflow: hidden;
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
  }
  .mood-rose-pad:disabled {
    cursor: default;
  }
  .mood-rose-pad:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .is-dragging .mood-rose-pad {
    cursor: none;
  }
  .mood-rose-stage {
    grid-area: 2 / 2;
    position: relative;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--bg);
  }
  canvas {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
  }
  .mood-rose-edge {
    place-self: center;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-weight: 600;
    line-height: 1;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    color: var(--text);
    opacity: calc(0.48 + 0.52 * var(--toward));
    pointer-events: none;
    transition:
      opacity var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .mood-rose-edge.is-lit {
    color: var(--text-bright);
  }
  .mood-rose-icon {
    flex: none;
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .mood-rose-edge.is-lit .mood-rose-icon {
    color: var(--primary);
  }
  .is-top {
    grid-area: 1 / 2;
  }
  .is-bottom {
    grid-area: 3 / 2;
  }
  .is-left {
    grid-area: 2 / 1;
    writing-mode: vertical-rl;
    transform: rotate(180deg);
  }
  .is-right {
    grid-area: 2 / 3;
    writing-mode: vertical-rl;
  }
</style>
