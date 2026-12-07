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
  import { onMount } from 'svelte';
  import { cleanSettings, createRenderer, effectById, effectTime } from './motion-gl.js';

  // Decorative WebGL overlay filling the nearest positioned ancestor, no pointer input. The prop
  // is renamed: a binding named `effect` turns `$effect` into a store read. maxFps caps
  // compositing cost (measured on a large xferscene: 68% of a core at 60 fps, 34% at 30). maxDpr
  // defaults to 1 for the soft gradients, 2 otherwise. `until` (seconds) plays once and rests;
  // `loop` [from, to] plays to `to` then repeats from `from`; motion off shows the last frame. A
  // new `restart` value replays from 0.
  let { effect: effectId = 'ember', settings = {}, paused = false, maxFps = 30, maxDpr, until, loop, restart } = $props();

  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let intersecting = $state(false);
  let pageVisible = $state(false);
  let motionAllowed = $state(true);
  let ready = $state(false);
  let morphing = $state(false);
  let settled = $state(false);
  let renderer = null;
  let frame = null;
  let last = 0;
  // When the next redraw is due under maxFps.
  let due = 0;
  let clock = 0;
  // Drawn values and velocities, following settings.values even when paused, so a new profile
  // morphs instead of jumping. New data rises from 0 in turn (`delay`).
  let shown = [];
  let velocity = [];
  let delay = [];
  let arriving = false;

  const clean = $derived(cleanSettings(settings));
  const dprCap = $derived(maxDpr ?? (effectById(effectId).section === 'gradient' ? 1 : 2));
  const running = $derived(ready && !paused && intersecting && pageVisible && motionAllowed && clean.speed > 0 && !settled);
  const animating = $derived(running || (morphing && ready && intersecting && pageVisible));

  // Spring rate of the morph, 1/s: about 0.5 s to settle.
  const MORPH_RATE = 10;
  const SETTLED = 1e-4;
  // Seconds between two values of the arrival.
  const ARRIVAL_STAGGER = 0.08;

  $effect(() => {
    const target = clean.values ?? [];
    if (!motionAllowed || !target.length) {
      shown = [...target];
      velocity = target.map(() => 0);
      delay = target.map(() => 0);
      arriving = false;
      morphing = false;
    } else if (target.length !== shown.length) {
      // New data (first paint, another effect, another axis count): grow from 0, and hold the
      // effect clock at 0 until it has arrived, so the effect's own loop starts afterwards.
      shown = target.map(() => 0);
      velocity = target.map(() => 0);
      delay = target.map((_, i) => i * ARRIVAL_STAGGER);
      arriving = true;
      clock = 0;
      morphing = true;
    } else {
      morphing = arriving || target.some((v, i) => Math.abs(v - shown[i]) > SETTLED);
    }
  });

  // Exact step of a critically damped spring: no overshoot, stable for any dt.
  function morph(dt) {
    const target = clean.values ?? [];
    const e = Math.exp(-MORPH_RATE * dt);
    let moving = false;
    for (let i = 0; i < shown.length; i++) {
      if (delay[i] > 0) {
        delay[i] -= dt;
        moving = true;
        continue;
      }
      const x = shown[i] - target[i];
      const k = (velocity[i] + MORPH_RATE * x) * dt;
      velocity[i] = (velocity[i] - MORPH_RATE * k) * e;
      shown[i] = target[i] + (x + k) * e;
      if (Math.abs(shown[i] - target[i]) > SETTLED || Math.abs(velocity[i]) > SETTLED) {
        moving = true;
      } else {
        velocity[i] = 0;
        shown[i] = target[i];
      }
    }
    if (!moving) {
      morphing = false;
      arriving = false;
    }
  }

  function paint() {
    if (!renderer || !width || !height) return;
    const dpr = Math.min(window.devicePixelRatio || 1, dprCap);
    renderer.draw(effectId, shown.length ? { ...clean, values: shown } : clean, clock, Math.round(width * dpr), Math.round(height * dpr), dpr);
  }

  function tick(now) {
    frame = requestAnimationFrame(tick);
    // Display frames between two due redraws are skipped; 1 ms of slack for early timestamps.
    if (now < due - 1) return;
    const interval = 1000 / maxFps;
    due = now - due > interval ? now + interval : due + interval;
    // Clamp the step so a stalled tab does not jump the animation.
    const step = Math.min(now - last, 100);
    if (running && !arriving) {
      clock += effectTime(step, clean.speed);
      if (loop && clock >= loop[1]) {
        clock = loop[0] + ((clock - loop[0]) % (loop[1] - loop[0]));
      } else if (until != null && clock >= until) {
        clock = until;
        settled = true;
      }
    }
    if (morphing) morph(step / 1000);
    last = now;
    paint();
  }

  $effect(() => {
    void restart;
    clock = 0;
    settled = false;
  });

  // The context is made the first time the overlay is on screen: a page mounted hidden at
  // startup would otherwise hold one of the browser's few WebGL contexts for nothing.
  $effect(() => {
    if (!intersecting || renderer || !canvas) return;
    // The logo textures arrive asynchronously: repaint so a paused frame shows them.
    renderer = createRenderer(canvas, { onReady: paint });
    ready = Boolean(renderer);
  });

  $effect(() => {
    void [effectId, clean, width, height, ready, dprCap];
    if (animating) {
      last = performance.now();
      due = last;
      frame = requestAnimationFrame(tick);
    } else {
      paint();
    }
    return () => {
      if (frame) cancelAnimationFrame(frame);
      frame = null;
    };
  });

  onMount(() => {
    const lost = (event) => {
      event.preventDefault();
      renderer = null;
      ready = false;
    };
    const restored = () => {
      renderer = createRenderer(canvas, { onReady: paint });
      ready = Boolean(renderer);
    };
    canvas.addEventListener('webglcontextlost', lost);
    canvas.addEventListener('webglcontextrestored', restored);

    const resize = new ResizeObserver(([entry]) => {
      width = entry.contentRect.width;
      height = entry.contentRect.height;
    });
    resize.observe(canvas);
    const intersection = new IntersectionObserver(([entry]) => {
      intersecting = entry.isIntersecting;
    });
    intersection.observe(canvas);

    // Honours the OS setting, RedLnx's own motion switch (html[data-motion="off"]) and heavy GPU
    // work in flight (html[data-gpu-busy]).
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    const syncMotion = () => {
      const root = document.documentElement;
      motionAllowed = !reduced.matches && root.dataset.motion !== 'off' && !root.hasAttribute('data-gpu-busy');
      const rest = until ?? loop?.[1];
      if (!motionAllowed && rest != null) {
        clock = rest;
        settled = until != null;
        paint();
      }
    };
    const syncVisibility = () => {
      pageVisible = document.visibilityState === 'visible';
    };
    syncMotion();
    syncVisibility();
    reduced.addEventListener('change', syncMotion);
    window.addEventListener('redlnx:motion-changed', syncMotion);
    document.addEventListener('visibilitychange', syncVisibility);

    return () => {
      resize.disconnect();
      intersection.disconnect();
      reduced.removeEventListener('change', syncMotion);
      window.removeEventListener('redlnx:motion-changed', syncMotion);
      document.removeEventListener('visibilitychange', syncVisibility);
      canvas.removeEventListener('webglcontextlost', lost);
      canvas.removeEventListener('webglcontextrestored', restored);
      renderer?.dispose();
      renderer = null;
    };
  });
</script>

<canvas bind:this={canvas} class="motion-overlay" style:--motion-blend={clean.blend} aria-hidden="true"></canvas>

<style>
  .motion-overlay {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    pointer-events: none;
    mix-blend-mode: var(--motion-blend);
  }
</style>
