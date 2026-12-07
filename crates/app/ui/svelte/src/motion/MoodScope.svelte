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
  import { onMount, untrack } from 'svelte';
  import { createScopeRenderer, orbitView } from './scope-gl.js';
  import { FINE_SCALE, arrowStep, decodeImage, frameLoop, mountSurface, observeMotion, observeTheme, themePalette } from './surface-kit.js';
  import { t } from '../lib/i18n.js';

  // A 3D scope of the open photo for the Mood panel (scope-gl.js): `mode` 'cloud' (every pixel
  // at its Oklab colour, tone up) or 'relief' (the luma as a height field). `image` is the
  // viewer's preview frame (a blob: URL) or a decoded image, canvas or ImageBitmap; the scope
  // reads it at SCOPE_PX. A drag turns the view, Shift for precision, the arrows too; a double
  // click goes back to the first view. Under the pointer it turns slowly on its own when motion
  // is allowed; otherwise it redraws only for a new image or a turn, at most maxFps.
  let { image = null, mode = 'cloud', maxFps = 30, maxDpr = 2 } = $props();

  // Long side of the photo the scope reads: about 11 000 dots in the cloud, a 43 line grid in
  // the relief.
  const SCOPE_PX = 128;
  const VIEWS = { cloud: { yaw: 0.6, pitch: 0.45, distance: 4.4 }, relief: { yaw: 0.5, pitch: 0.75, distance: 3.4 } };
  // Radians per CSS px of drag, per arrow step, and of the slow turn per second under the pointer.
  const TURN_PER_PX = 0.01;
  const TURN_PER_STEP = Math.PI / 180;
  const IDLE_TURN = 0.25;
  const PITCH = [-0.2, 1.4];

  let box = $state(null);
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let ready = $state(false);
  let hovering = $state(false);
  let drag = $state(null);
  let motionAllowed = $state(true);
  let view = $state({ ...VIEWS.cloud });
  let renderer = null;
  let palette = null;
  let photo = null;
  let photoRevision = $state(0);
  // A new frame of a drag blends in over the time since the previous one, so
  // the scope moves at the display's rate instead of the preview's.
  const BLEND_MS = [16, 160];
  let blend = 1;
  let blendStart = 0;
  let blendMs = BLEND_MS[0];
  let blendFrame = null;
  let uploadedTo = null;
  let uploadedRevision = 0;
  let uploadedAt = 0;

  const label = $derived(t(mode === 'relief' ? 'mood.scopes.relief' : 'mood.scopes.cloud'));
  const spinning = $derived(hovering && !drag && motionAllowed);

  function paint() {
    if (!renderer || !width || !height) return;
    palette ??= themePalette(box);
    const dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
    renderer.draw(mode, orbitView(width / height, view.yaw, view.pitch, view.distance), palette.ink, Math.round(width * dpr), Math.round(height * dpr), dpr, blend);
  }

  function blendStep(now) {
    blend = Math.max(0, Math.min(1, (now - blendStart) / blendMs));
    paint();
    blendFrame = blend < 1 ? requestAnimationFrame(blendStep) : null;
  }

  const loop = frameLoop(
    () => maxFps,
    (ms) => {
      if (!spinning) return false;
      view = { ...view, yaw: view.yaw + (IDLE_TURN * ms) / 1000 };
      return true;
    },
  );

  $effect(() => {
    void [view, width, height, ready, mode];
    untrack(paint);
  });

  $effect(() => {
    if (spinning) loop.start();
    else loop.stop();
  });

  $effect(() => {
    const next = mode;
    untrack(() => (view = { ...(VIEWS[next] ?? VIEWS.cloud) }));
  });

  // Decodes the image off the main thread; a newer one supersedes a load in flight.
  $effect(() => {
    const source = image;
    let stale = false;
    if (!source) return;
    decodeImage(source, SCOPE_PX).then(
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
        if (!stale) console.error(`[motion] scope photo: ${error.message}`);
      },
    );
    return () => {
      stale = true;
    };
  });

  // Uploads the photo, again after a lost context comes back, then draws it.
  $effect(() => {
    void [ready, photoRevision];
    untrack(() => {
      const follows = renderer !== null && renderer === uploadedTo && photoRevision !== uploadedRevision;
      renderer?.setImage(photo, follows);
      const now = performance.now();
      blendMs = Math.min(BLEND_MS[1], Math.max(BLEND_MS[0], now - uploadedAt));
      uploadedTo = renderer;
      uploadedRevision = photoRevision;
      uploadedAt = now;
      if (blendFrame) cancelAnimationFrame(blendFrame);
      blendFrame = null;
      if (!follows) {
        blend = 1;
        paint();
        return;
      }
      blend = 0;
      blendStart = now;
      blendFrame = requestAnimationFrame(blendStep);
    });
  });

  const clampPitch = (p) => Math.max(PITCH[0], Math.min(PITCH[1], p));

  function begin(event) {
    if (drag || (event.button !== 0 && event.button !== undefined)) return;
    drag = { pointerId: event.pointerId, x: event.clientX, y: event.clientY };
    box.setPointerCapture?.(event.pointerId);
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const k = TURN_PER_PX * (event.shiftKey ? FINE_SCALE : 1);
    view = { ...view, yaw: view.yaw + (event.clientX - drag.x) * k, pitch: clampPitch(view.pitch + (event.clientY - drag.y) * k) };
    drag = { ...drag, x: event.clientX, y: event.clientY };
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && box?.hasPointerCapture?.(pointerId)) box.releasePointerCapture(pointerId);
  }

  const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

  function keydown(event) {
    const dir = ARROWS[event.key];
    if (!dir) return;
    event.preventDefault();
    const k = TURN_PER_STEP * arrowStep(event);
    view = { ...view, yaw: view.yaw + dir[0] * k, pitch: clampPitch(view.pitch + dir[1] * k) };
  }

  onMount(() => {
    const unmount = mountSurface(canvas, createScopeRenderer, {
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
      paint();
    });
    return () => {
      untheme();
      unmotion();
      loop.stop();
      if (blendFrame) cancelAnimationFrame(blendFrame);
      unmount();
      renderer = null;
      photo?.close();
    };
  });
</script>

<svelte:window onblur={end} />

<button
  type="button"
  class="mood-scope"
  class:is-dragging={Boolean(drag)}
  bind:this={box}
  aria-label={label}
  onpointerdown={begin}
  onpointermove={move}
  onpointerup={end}
  onpointercancel={end}
  onlostpointercapture={end}
  onpointerenter={() => (hovering = true)}
  onpointerleave={() => (hovering = false)}
  ondblclick={() => (view = { ...(VIEWS[mode] ?? VIEWS.cloud) })}
  onkeydown={keydown}
>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
</button>

<style>
  .mood-scope {
    position: relative;
    display: block;
    width: 100%;
    aspect-ratio: 4 / 3;
    padding: 0;
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .mood-scope.is-dragging {
    cursor: grabbing;
  }
  .mood-scope:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
</style>
