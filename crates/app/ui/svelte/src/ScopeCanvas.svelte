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
  import { motionEasing, motionMs } from './motion-preference.js';
  import {
    cssRgb as numericColour,
    cssToken as token,
    drawHistogram,
    drawVectorscope,
    drawWaveform,
    vectorscopeColours,
  } from '../../features/manual-edit/scopes.js';

  let {
    type,
    scopes = null,
    histogramMode = 'rgb',
    gain = 1,
    visible = true,
    skinToneGuide = false,
  } = $props();
  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  let intersecting = $state(false);
  let pageVisible = $state(false);
  let frame = null;
  let activeScopes = null;
  let previousCanvas = null;
  let currentCanvas = null;
  let scratchCanvas = null;
  const buffers = new WeakMap();
  // A drag's read-outs glide into each other over the time between them, so
  // the scope moves at the display's rate instead of the preview's.
  const GLIDE_MS = [16, 160];
  let shown = null;
  let glideFrom = {};
  let glideOut = {};
  let lastArrival = 0;

  const aspect = $derived(type === 'vectorscope' ? 'square' : 'wide');
  const canDraw = $derived(visible && intersecting && pageVisible);

  function dimensions(target) {
    const cssWidth = Math.max(1, width || target.parentElement?.clientWidth || 240);
    const ratio = type === 'vectorscope' ? 1 : type === 'histogram' ? 2.8 : 1.92;
    // The box height wins once known: a resized histogram is no longer 2.8:1.
    const cssHeight = Math.max(1, Math.round(height || cssWidth / ratio));
    const dpr = window.devicePixelRatio || 1;
    return [Math.round(cssWidth * dpr), Math.round(cssHeight * dpr)];
  }

  function sizeCanvases() {
    if (!canvas || !previousCanvas || !currentCanvas) return false;
    const [nextWidth, nextHeight] = dimensions(canvas);
    for (const target of [canvas, previousCanvas, currentCanvas]) {
      if (target.width !== nextWidth || target.height !== nextHeight) {
        target.width = nextWidth;
        target.height = nextHeight;
      }
    }
    return true;
  }

  function renderTo(target, data) {
    const context = target.getContext('2d');
    const dimensions = { width: target.width, height: target.height };
    const cache = buffers.get(target) ?? {};
    if (type === 'histogram') {
      const channels = histogramMode === 'luma' ? ['luma'] : ['r', 'g', 'b'];
      drawHistogram(context, data?.histogram, {
        ...dimensions,
        channels,
        layout: histogramMode === 'channels' ? 'channels' : 'overlay',
        alpha: histogramMode === 'luma' ? 0.65 : 0.55,
        colours: histogramMode === 'luma'
          ? [numericColour(token('--text-muted', ''), [132, 139, 150])]
          : [
              numericColour(token('--slider-swatch-red', ''), [239, 83, 80]),
              numericColour(token('--slider-swatch-green', ''), [102, 187, 106]),
              numericColour(token('--slider-swatch-blue', ''), [66, 165, 245]),
            ],
        gain,
      });
    } else if (type === 'waveform' || type === 'parade') {
      if (scratchCanvas.width !== data?.waveform?.columns) {
        scratchCanvas.width = data?.waveform?.columns || 256;
        scratchCanvas.height = data?.waveform?.bins || 256;
      }
      cache.waveform = drawWaveform(context, data?.waveform, {
        ...dimensions,
        parade: type === 'parade',
        gain,
        cache: cache.waveform,
        pixelsCovered: data?.pixelsCovered,
        scratch: { canvas: scratchCanvas, context: scratchCanvas.getContext('2d') },
        colours: {
          r: numericColour(token('--slider-swatch-red', ''), [239, 83, 80]),
          g: numericColour(token('--slider-swatch-green', ''), [102, 187, 106]),
          b: numericColour(token('--slider-swatch-blue', ''), [66, 165, 245]),
        },
      });
    } else {
      if (scratchCanvas.width !== data?.vectorscope?.size) {
        scratchCanvas.width = data?.vectorscope?.size || 128;
        scratchCanvas.height = data?.vectorscope?.size || 128;
      }
      cache.imageData = drawVectorscope(context, data?.vectorscope, {
        ...dimensions,
        gain,
        imageData: cache.imageData,
        ...vectorscopeColours(),
        showSkinToneGuide: skinToneGuide,
        scratch: { canvas: scratchCanvas, context: scratchCanvas.getContext('2d') },
      });
    }
    buffers.set(target, cache);
  }

  function paintBlend(progress) {
    const context = canvas.getContext('2d');
    context.clearRect(0, 0, canvas.width, canvas.height);
    // Add the weighted transparent layers so their overlap does not dim.
    context.globalCompositeOperation = 'lighter';
    if (progress < 1) {
      context.globalAlpha = 1 - progress;
      context.drawImage(previousCanvas, 0, 0);
    }
    context.globalAlpha = Math.min(1, progress);
    context.drawImage(currentCanvas, 0, 0);
    context.globalAlpha = 1;
    context.globalCompositeOperation = 'source-over';
  }

  function drawExact(data) {
    if (!canDraw || !sizeCanvases()) return;
    renderTo(currentCanvas, data);
    paintBlend(1);
    shown = data;
  }

  // `from` and `to` mixed at `k` into `target`'s buckets, which are reused;
  // null when their buckets differ in shape.
  function mixBuckets(target, from, to, k) {
    const out = {};
    for (const [key, value] of Object.entries(to)) {
      if (ArrayBuffer.isView(value)) {
        const start = from?.[key];
        if (!ArrayBuffer.isView(start) || start.length !== value.length) return null;
        let bucket = target[key];
        if (bucket?.length !== value.length) bucket = target[key] = new Uint32Array(value.length);
        for (let i = 0; i < value.length; i += 1) bucket[i] = start[i] + (value[i] - start[i]) * k;
        out[key] = bucket;
      } else if (value && typeof value === 'object' && !Array.isArray(value)) {
        target[key] ??= {};
        const nested = mixBuckets(target[key], from?.[key], value, k);
        if (!nested) return null;
        out[key] = nested;
      } else {
        out[key] = value;
      }
    }
    return out;
  }

  function glide(next) {
    const now = performance.now();
    const duration = Math.min(GLIDE_MS[1], Math.max(GLIDE_MS[0], now - lastArrival));
    lastArrival = now;
    // What is on screen becomes the start; it may sit in the reused buckets.
    const start = shown && mixBuckets(glideFrom, shown, shown, 1);
    if (!start || !mixBuckets(glideOut, start, next, 0)) {
      drawExact(next);
      return;
    }
    const tick = (time) => {
      if (!canDraw) {
        frame = null;
        return;
      }
      // A frame's timestamp can precede `now`: a negative k would wrap the
      // unsigned buckets.
      const k = Math.max(0, Math.min(1, (time - now) / duration));
      const data = k < 1 ? mixBuckets(glideOut, start, next, k) : next;
      renderTo(currentCanvas, data);
      paintBlend(1);
      shown = data;
      frame = k < 1 ? requestAnimationFrame(tick) : null;
    };
    frame = requestAnimationFrame(tick);
  }

  function transition(next) {
    if (!canDraw || !sizeCanvases()) return;
    if (frame) cancelAnimationFrame(frame);
    frame = null;
    if (next?.photoId !== activeScopes?.photoId) {
      activeScopes = null;
      buffers.delete(currentCanvas);
    }
    if (!activeScopes) {
      activeScopes = next;
      drawExact(next);
      return;
    }
    if (next?.dragging || next?.quality === 'interactive') {
      activeScopes = next;
      glide(next);
      return;
    }
    const previous = previousCanvas.getContext('2d');
    previous.clearRect(0, 0, previousCanvas.width, previousCanvas.height);
    previous.drawImage(canvas, 0, 0);
    const qualityPromotion = next?.coherenceId === activeScopes?.coherenceId
      && next?.qualityRank > activeScopes?.qualityRank;
    activeScopes = next;
    renderTo(currentCanvas, activeScopes);
    shown = activeScopes;
    const started = performance.now();
    // Deliberately long morph. A crossfade, not movement: the reduced motion
    // setting keeps it, shorter.
    const duration = motionMs(qualityPromotion ? '--dur-morph' : '--dur-morph-step');
    const ease = motionEasing('--ease-morph');
    const tick = (now) => {
      if (!canDraw) {
        frame = null;
        return;
      }
      const elapsed = Math.min(1, (now - started) / duration);
      const progress = ease(elapsed);
      paintBlend(progress);
      if (elapsed < 1) frame = requestAnimationFrame(tick);
      else {
        frame = null;
        paintBlend(1);
      }
    };
    frame = requestAnimationFrame(tick);
  }

  $effect(() => {
    const next = scopes;
    const renderKey = [type, histogramMode, gain, width, height, visible, intersecting, pageVisible, skinToneGuide];
    void renderKey;
    if (!canvas) return;
    if (!canDraw) {
      if (frame) cancelAnimationFrame(frame);
      frame = null;
      return;
    }
    if (!next) {
      if (frame) cancelAnimationFrame(frame);
      frame = null;
      activeScopes = null;
      if (currentCanvas) buffers.delete(currentCanvas);
      drawExact(null);
      return;
    }
    transition(next);
  });

  onMount(() => {
    previousCanvas = document.createElement('canvas');
    currentCanvas = document.createElement('canvas');
    scratchCanvas = document.createElement('canvas');
    const resize = new ResizeObserver(([entry]) => {
      width = entry.contentRect.width;
      height = entry.contentRect.height;
    });
    resize.observe(canvas.parentElement);
    const intersection = new IntersectionObserver(([entry]) => {
      intersecting = entry.isIntersecting;
    });
    intersection.observe(canvas);
    const syncVisibility = () => { pageVisible = document.visibilityState === 'visible'; };
    syncVisibility();
    document.addEventListener('visibilitychange', syncVisibility);
    return () => {
      resize.disconnect();
      intersection.disconnect();
      document.removeEventListener('visibilitychange', syncVisibility);
      if (frame) cancelAnimationFrame(frame);
      frame = null;
    };
  });
</script>

<div class="scope-canvas-wrap" class:square={aspect === 'square'} class:histogram={type === 'histogram'}>
  <canvas bind:this={canvas} aria-label={type}></canvas>
</div>

<style>
  .scope-canvas-wrap {
    position: relative;
    width: 100%;
    aspect-ratio: 1.92;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--media-bg);
  }
  .scope-canvas-wrap.square {
    aspect-ratio: 1;
  }
  .scope-canvas-wrap.histogram {
    aspect-ratio: 2.8;
    /* Set by a dragged histogram; with both sizes known the ratio yields. */
    height: var(--histogram-height, auto);
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
