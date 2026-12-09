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
  import { FINE_SCALE, PAGE_STEP, arrowStep, frameLoop, mountSurface, observeMotion, observeTheme, themePalette, wheelNotches } from './surface-kit.js';
  import { moodKnobs } from './surfaces.js';
  import { t } from '../lib/i18n.js';

  // Mood knobs in one canvas (surfaces.js): Recovery in 0..200 first, then Brightness, Contrast,
  // Color and Presence in -200..200 (engine MoodPositions). Turning Color to its lower stop
  // (-200) switches into monochrome (B&W). Drag up or wheel to turn, Shift = precision; catches
  // at ±100 for SNAP units. oninput({ id, value }) while live, oncommit on release; double click
  // resets to 0.
  let { values = {}, disabled = false, maxFps = 30, maxDpr = 2, monochrome = false, oninput, oncommit } = $props();

  const KNOBS = [
    { id: 'recovery', min: 0, max: 200 },
    { id: 'brightness', min: -200, max: 200 },
    { id: 'contrast', min: -200, max: 200 },
    { id: 'color', min: -200, max: 200 },
    { id: 'presence', min: -200, max: 200 },
  ];
  // Value units per CSS px of vertical drag.
  const UNITS_PER_PX = 1;
  // Drag units a signed knob holds at ±100 before it goes on.
  const SNAP = 12;
  const WHEEL_IDLE_MS = 350;
  // How fast a knob lifts under the pointer and settles, and how fast it eases to a value set
  // from outside, 1/s.
  const ACTIVITY_RATE = 8;
  const GLIDE_RATE = 14;
  const HOVER_ACTIVITY = 0.5;
  const BASE = cleanSettings({ opacity: 100 });

  let root = $state(null);
  let dials = $state(null);
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let ready = $state(false);
  let drag = $state(null);
  let live = $state(null);
  let hovered = $state(-1);
  let keyed = $state(-1);
  let wheeled = $state(-1);
  let motionAllowed = $state(true);
  let renderer = null;
  let palette = null;
  let shown = null;
  // The knob the wheel is turning: its drag position and the idle timer that commits it.
  let wheel = null;
  const activity = KNOBS.map(() => 0);

  const clampTo = (knob, v) => Math.max(knob.min, Math.min(knob.max, Math.round(Number.isFinite(Number(v)) ? Number(v) : 0)));
  const current = $derived(
    KNOBS.map((knob, i) => {
      if (live?.index === i) return live.value;
      if (knob.id === 'color' && monochrome) return knob.min;
      return clampTo(knob, values?.[knob.id]);
    }),
  );
  const signed = (knob) => knob.min < 0;
  const isMono = (knob, v) => knob.id === 'color' && v <= knob.min;
  const format = (knob, v) => (isMono(knob, v) ? t('manualEdit.basic.bwShort') : signed(knob) && v > 0 ? `+${v}` : `${v}`);

  // A signed knob's drag position: ±100 spans SNAP units of drag, centred on its entry.
  function toRaw(knob, v) {
    if (!signed(knob) || Math.abs(v) < 100) return v;
    return Math.sign(v) * (Math.abs(v) === 100 ? 100 + SNAP / 2 : Math.abs(v) + SNAP);
  }

  function fromRaw(knob, raw) {
    if (!signed(knob)) return clampTo(knob, raw);
    const a = Math.abs(raw);
    return clampTo(knob, Math.sign(raw) * (a <= 100 ? a : a <= 100 + SNAP ? 100 : a - SNAP));
  }

  function paint() {
    if (!renderer || !width || !height || !shown) return;
    palette ??= themePalette(root);
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    const fractions = KNOBS.map((knob, i) => shown[i] / knob.max);
    renderer.draw(moodKnobs, { ...BASE, color: palette.accent, values: [...fractions, ...activity, ...palette.base, ...palette.ink] }, 0, Math.round(width * dpr), Math.round(height * dpr), dpr);
  }

  const turning = (i) => drag?.index === i || keyed === i || wheeled === i;
  const goal = (i) => (turning(i) ? 1 : hovered === i ? HOVER_ACTIVITY : 0);
  const settled = () => KNOBS.every((_, i) => Math.abs(shown[i] - current[i]) < 0.05 && Math.abs(activity[i] - goal(i)) < 0.005);

  const loop = frameLoop(
    () => maxFps,
    (ms) => {
      const lift = 1 - Math.exp((-ACTIVITY_RATE * ms) / 1000);
      const ease = 1 - Math.exp((-GLIDE_RATE * ms) / 1000);
      KNOBS.forEach((_, i) => {
        activity[i] += (goal(i) - activity[i]) * lift;
        shown[i] = turning(i) ? current[i] : shown[i] + (current[i] - shown[i]) * ease;
      });
      const rest = settled();
      if (rest) KNOBS.forEach((_, i) => {
        activity[i] = goal(i);
        shown[i] = current[i];
      });
      paint();
      return !rest;
    },
  );

  $effect(() => {
    const target = current;
    void [width, height, ready, hovered, keyed, wheeled, drag, motionAllowed];
    if (!shown || !motionAllowed) {
      // First paint, or motion off: every knob sits on its value and nothing eases.
      shown = [...target];
      KNOBS.forEach((_, i) => (activity[i] = goal(i)));
      loop.stop();
      paint();
    } else if (!loop.running() && !settled()) {
      loop.start();
    } else if (!loop.running()) {
      paint();
    }
  });

  function set(index, value) {
    if (live?.index === index && live.value === value) return;
    live = { index, value };
    oninput?.({ id: KNOBS[index].id, value });
  }

  function commit() {
    if (!live) return;
    const { index, value } = live;
    live = null;
    oncommit?.({ id: KNOBS[index].id, value });
  }

  function begin(index, event) {
    if (disabled || drag || (event.button !== 0 && event.button !== undefined)) return;
    drag = { index, pointerId: event.pointerId, y: event.clientY, raw: toRaw(KNOBS[index], current[index]), target: event.currentTarget };
    event.currentTarget.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const knob = KNOBS[drag.index];
    const reach = signed(knob) ? knob.max + SNAP : knob.max;
    const step = (drag.y - event.clientY) * UNITS_PER_PX * (event.shiftKey ? FINE_SCALE : 1);
    drag.y = event.clientY;
    drag.raw = Math.max(signed(knob) ? -reach : knob.min, Math.min(reach, drag.raw + step));
    set(drag.index, fromRaw(knob, drag.raw));
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId, target } = drag;
    drag = null;
    if (event?.pointerId != null && target?.hasPointerCapture?.(pointerId)) target.releasePointerCapture(pointerId);
    commit();
  }
  onDestroy(end);

  function reset(index) {
    if (disabled) return;
    set(index, 0);
    commit();
  }

  const ARROWS = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 };

  function keydown(index, event) {
    if (disabled) return;
    const knob = KNOBS[index];
    const from = live?.index === index ? live.value : current[index];
    let next;
    if (event.key in ARROWS) next = from + ARROWS[event.key] * arrowStep(event);
    else if (event.key === 'PageUp' || event.key === 'PageDown') next = from + (event.key === 'PageUp' ? PAGE_STEP : -PAGE_STEP);
    else if (event.key === 'Home') next = knob.min;
    else if (event.key === 'End') next = knob.max;
    else return;
    event.preventDefault();
    keyed = index;
    set(index, clampTo(knob, next));
  }

  // The wheel turns the knob under the pointer by STEP a notch, FINE_STEP with Shift, through
  // the catch at ±100 like a drag; the turn commits once the wheel rests.
  function turn(event) {
    const index = Number(event.target.closest?.('[data-knob]')?.dataset.knob);
    if (disabled || drag || !Number.isInteger(index)) return;
    event.preventDefault();
    const knob = KNOBS[index];
    if (wheel?.index !== index) {
      if (wheel) {
        clearTimeout(wheel.timer);
        commit();
      }
      wheel = { index, raw: toRaw(knob, current[index]), timer: null };
    }
    const reach = signed(knob) ? knob.max + SNAP : knob.max;
    wheel.raw = Math.max(signed(knob) ? -reach : knob.min, Math.min(reach, wheel.raw + wheelNotches(event) * arrowStep(event)));
    wheeled = index;
    set(index, fromRaw(knob, wheel.raw));
    clearTimeout(wheel.timer);
    wheel.timer = setTimeout(() => {
      wheel = null;
      wheeled = -1;
      commit();
    }, WHEEL_IDLE_MS);
  }

  function keyup() {
    commit();
    keyed = -1;
  }

  function blur() {
    commit();
    keyed = -1;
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
    // Not passive: a wheel over a knob turns it instead of scrolling the panel.
    dials.addEventListener('wheel', turn, { passive: false });
    return () => {
      dials.removeEventListener('wheel', turn);
      if (wheel) clearTimeout(wheel.timer);
      untheme();
      unmotion();
      loop.stop();
      unmount();
      renderer = null;
    };
  });
</script>

<svelte:window onblur={end} />

<div class="mood-knobs" class:is-disabled={disabled} role="group" aria-label={t('mood.knobs.label')} bind:this={root}>
  <div class="mood-knobs-dials" bind:this={dials}>
    <canvas bind:this={canvas} aria-hidden="true"></canvas>
    {#each KNOBS as knob, i (knob.id)}
      <div
        class="mood-knob-dial"
        data-knob={i}
        class:is-dragging={drag?.index === i}
        role="slider"
        tabindex={disabled ? -1 : 0}
        aria-label={t(`mood.knobs.${knob.id}`)}
        aria-valuemin={knob.min}
        aria-valuemax={knob.max}
        aria-valuenow={current[i]}
        aria-disabled={disabled}
        onpointerdown={(event) => begin(i, event)}
        onpointermove={move}
        onpointerup={end}
        onpointercancel={end}
        onlostpointercapture={end}
        onpointerenter={() => (hovered = i)}
        onpointerleave={() => (hovered = hovered === i ? -1 : hovered)}
        ondblclick={() => reset(i)}
        onkeydown={(event) => keydown(i, event)}
        onkeyup={keyup}
        onblur={blur}
      ></div>
    {/each}
  </div>
  <div class="mood-knobs-labels">
    {#each KNOBS as knob, i (knob.id)}
      <span
        class="mood-knob-label"
        class:is-set={current[i] !== 0}
        class:is-mono={isMono(knob, current[i])}
        title={t(`mood.knobs.${knob.id}`)}
      >
        <span class="mood-knob-name" aria-hidden="true">{t(`mood.knobs.${knob.id}`)}</span>
        <span class="mood-knob-value" aria-hidden="true">{format(knob, current[i])}</span>
      </span>
    {/each}
  </div>
</div>

<style>
  .mood-knobs {
    display: grid;
    gap: var(--space-3xs);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .mood-knobs.is-disabled {
    opacity: 0.4;
  }
  .mood-knobs-dials {
    position: relative;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    /* Full width always; on a wide panel the row stops growing taller and each knob is drawn
       at its cell's short side. */
    width: 100%;
    aspect-ratio: 5 / 1;
    max-height: calc(var(--space-xl) * 3);
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .mood-knob-dial {
    position: relative;
    border-radius: var(--radius-pill);
    cursor: ns-resize;
    touch-action: none;
    user-select: none;
  }
  .mood-knob-dial:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .is-disabled .mood-knob-dial {
    cursor: default;
  }
  .mood-knob-dial.is-dragging {
    cursor: none;
  }
  .mood-knobs-labels {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    column-gap: var(--space-3xs);
  }
  .mood-knob-label {
    display: grid;
    justify-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mood-knob-name {
    max-width: 100%;
    overflow: hidden;
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-caps);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
    color: var(--text-muted);
  }
  .mood-knob-value {
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
    color: var(--text-muted);
  }
  .is-set .mood-knob-name,
  .is-set .mood-knob-value {
    color: var(--text);
  }
  .is-mono .mood-knob-value {
    color: var(--primary);
    font-weight: 700;
  }
</style>
