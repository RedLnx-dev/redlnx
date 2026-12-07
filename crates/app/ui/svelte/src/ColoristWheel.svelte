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
  import { createWheelRenderer } from './motion/wheel-gl.js';
  import { mountSurface, observeTheme } from './motion/surface-kit.js';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { coloristWheelColours, coloristWheelVertices } from '../../features/manual-edit/api.js';
  import { onSettledFrame } from '../../features/manual-edit/renderSession.js';
  import {
    VECTORSCOPE_EXTENT,
    chromaTarget,
    cssRgb,
    drawVectorscopeGraticule,
    vectorscopeColours,
  } from '../../features/manual-edit/scopes.js';

  // The Colorist's six colours on the vectorscope (wheel-gl.js): each one's slice of hues as wide
  // as its Range, over the photo's colours at the Colorist's input. `focus` (0..5 in `colours`
  // order, else -1) lifts one slice and the photo's colours inside it. The colours are read again
  // when a settled frame follows an edit outside the Colorist; a Colorist edit only redraws, and
  // asks the operator where its six vertices go: a marker each, joined to where it starts.
  let { colours, focus = -1, frameless = false } = $props();

  const TARGETS = ['R', 'Y', 'G', 'C', 'B', 'M'];
  const DEFAULT_RANGE = 60;
  const MAX_DPR = 2;
  // The farthest unmoved vertex sits at this share of the outer ring: room for Saturation to
  // push a colour out to twice its distance.
  const VERTEX_REACH = 0.55;
  // The Colorist's own fields, drawn as they move, and the mode, which moves no pixel.
  const OWN_FIELDS = new Set(['colorist', 'colour_mode']);

  let box = $state(null);
  let canvas = $state(null);
  let overlay = $state(null);
  let width = $state(0);
  let height = $state(0);
  let ready = $state(false);
  let intersecting = $state(false);
  let settled = $state(null);
  let photo = $state.raw(null);
  let themeRevision = $state(0);
  let renderer = null;
  let style = null;
  const skinToneGuide = true;

  const photoPath = selectReadable((state) => state?.photoPath ?? null);
  const view = selectReadable(
    (state) => ({
      exposure: state?.adjustments?.exposure ?? 0,
      ranges: colours.map((key) => state?.adjustments?.colorist?.[key]?.range ?? DEFAULT_RANGE),
    }),
    (a, b) => a.exposure === b.exposure && a.ranges.every((range, i) => range === b.ranges[i]),
  );

  // What the shown colours were cut from.
  let source = null;
  let serial = 0;

  const upstreamMoved = (a, b) =>
    Object.keys({ ...a, ...b }).some((key) => !OWN_FIELDS.has(key) && a[key] !== b[key]);

  function refresh() {
    const state = manualEdit.getState();
    if (!intersecting || !state.adjustments || settled?.photoId !== state.photoPath) return;
    if (source?.photoPath === state.photoPath && !upstreamMoved(source.adjustments, state.adjustments)) return;
    const request = ++serial;
    source = { photoPath: state.photoPath, adjustments: state.adjustments };
    coloristWheelColours(state).then(
      (next) => {
        if (request === serial) photo = next;
      },
      () => {
        if (request === serial) source = null;
      },
    );
  }

  $effect(() => {
    void [settled, intersecting];
    untrack(refresh);
  });

  $effect(() => {
    void $photoPath;
    untrack(() => {
      serial += 1;
      source = null;
      photo = null;
    });
  });

  const colorist = selectReadable((state) => state?.adjustments?.colorist ?? null);
  let vertices = $state.raw(null);
  let vertexSerial = 0;

  $effect(() => {
    const settings = $colorist;
    const request = ++vertexSerial;
    coloristWheelVertices(settings).then(
      (next) => {
        if (request === vertexSerial) vertices = next;
      },
      () => {},
    );
  });

  const apply3 = (m, v) => [0, 3, 6].map((row) => m[row] * v[0] + m[row + 1] * v[1] + m[row + 2] * v[2]);

  function inverse3([a, b, c, d, e, f, g, h, i]) {
    const det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    return [
      e * i - f * h, c * h - b * i, b * f - c * e,
      f * g - d * i, a * i - c * g, c * d - a * f,
      d * h - e * g, b * g - a * h, a * e - b * d,
    ].map((value) => value / det);
  }

  // Each vertex shows Hue/Saturation as a vector from an origin anchor ring to the moved
  // marker, and Density as a dedicated luminance arc around the marker plus fill shading so
  // density moves stay obvious even at zero hue/saturation shift.
  function drawVertices(context, { cx, cy, radius, side }) {
    if (!vertices || !photo) return;
    const fromAp1 = inverse3(photo.toAp1);
    const rec709 = (ap1) => apply3(photo.to709, apply3(fromAp1, ap1));
    const cardinal = vertices.cardinal.map(rec709);
    const moved = vertices.moved.map(rec709);
    const chroma = (rgb) => Math.hypot(chromaTarget(rgb).x, chromaTarget(rgb).y);
    const scale = (VERTEX_REACH * radius) / Math.max(...cardinal.map(chroma));
    const at = (rgb) => {
      const { x, y } = chromaTarget(rgb);
      return [cx + x * scale, cy - y * scale];
    };
    const settings = $colorist;
    const lineW = Math.max(1, side * 0.0045);
    const neutralRgb = style.signalColour;
    context.save();
    TARGETS.forEach((label, k) => {
      const colour = style.targetColours[label] || style.gridColour;
      const band = settings?.[colours[k]] ?? null;
      const density = Math.max(-100, Math.min(100, Number(band?.density) || 0)) / 100;
      const [x0, y0] = at(cardinal[k]);
      const [x1, y1] = at(moved[k]);
      const dist = Math.hypot(x1 - x0, y1 - y0);
      const isFocused = focus === k;
      const isEdited = dist > 1 || Math.abs(density) >= 0.01;
      const alpha = focus < 0 ? (isEdited ? 0.95 : 0.72) : isFocused ? 1 : 0.22;

      context.globalAlpha = alpha;
      context.strokeStyle = colour;
      context.lineWidth = lineW;

      // Origin anchor + displacement vector (Hue rotates around centre, Saturation moves radially).
      if (dist > 1) {
        const anchorR = side * (isFocused ? 0.012 : 0.009);
        context.beginPath();
        context.arc(x0, y0, anchorR, 0, Math.PI * 2);
        context.stroke();

        context.beginPath();
        context.moveTo(x0, y0);
        context.lineTo(x1, y1);
        context.stroke();
      }

      const nodeR = side * (isFocused ? 0.028 : isEdited ? 0.02 : 0.015);
      // Density darkens (> 0) or lifts (< 0) the fill decisively so the tone change reads at a glance.
      const baseRgb = cssRgb(colour, neutralRgb);
      const fill = baseRgb.map((c) =>
        density >= 0
          ? c * (1 - 0.78 * density)
          : c + (255 - c) * (0.78 * -density),
      );
      context.fillStyle = `rgb(${fill.map(Math.round).join(' ')})`;
      context.beginPath();
      context.arc(x1, y1, nodeR, 0, Math.PI * 2);
      context.fill();
      context.lineWidth = Math.max(1.2, side * (isFocused ? 0.006 : 0.0045));
      context.strokeStyle = isFocused ? `rgb(${neutralRgb.join(' ')})` : colour;
      context.stroke();

      // Dedicated density gauge arc around the node: clockwise deep ring for +density,
      // counter-clockwise bright arc for -density.
      if (Math.abs(density) >= 0.01) {
        const arcR = nodeR + side * 0.011;
        const start = -Math.PI / 2;
        const sweep = density * Math.PI * 1.85;
        context.beginPath();
        context.lineWidth = Math.max(1.5, side * 0.007);
        context.strokeStyle = density > 0 ? colour : `rgb(${neutralRgb.join(' ')})`;
        context.arc(x1, y1, arcR, start, start + sweep, density < 0);
        context.stroke();
      } else if (isFocused) {
        context.beginPath();
        context.lineWidth = Math.max(1, side * 0.0035);
        context.strokeStyle = colour;
        context.globalAlpha = 0.55;
        context.arc(x1, y1, nodeR + side * 0.012, 0, Math.PI * 2);
        context.stroke();
      }
    });
    context.restore();
  }

  function paint() {
    if (!overlay || !width || !height) return;
    const dpr = Math.min(window.devicePixelRatio || 1, MAX_DPR);
    const w = Math.round(width * dpr);
    const h = Math.round(height * dpr);
    style ??= vectorscopeColours();
    if (overlay.width !== w || overlay.height !== h) {
      overlay.width = w;
      overlay.height = h;
    }
    const context = overlay.getContext('2d');
    context.clearRect(0, 0, w, h);
    const frame = drawVectorscopeGraticule(context, {
      width: w,
      height: h,
      ...style,
      showSkinToneGuide: skinToneGuide,
    });
    const { radius } = frame;
    drawVertices(context, frame);
    const unit = (rgb) => rgb.map((channel) => channel / 255);
    renderer?.draw({
      width: w,
      height: h,
      dpr,
      radius,
      extent: VECTORSCOPE_EXTENT,
      focus,
      ranges: $view.ranges,
      gain: 2 ** $view.exposure,
      swatches: TARGETS.map((label) => unit(cssRgb(style.targetColours[label], style.signalColour))),
      neutral: unit(style.signalColour),
    });
  }

  $effect(() => {
    void [photo, ready];
    untrack(() => renderer?.setColours(photo));
  });

  $effect(() => {
    void [photo, vertices, $colorist, ready, focus, $view, width, height, themeRevision];
    untrack(paint);
  });

  onMount(() => {
    const unmount = mountSurface(canvas, createWheelRenderer, {
      changed: (next) => {
        renderer = next;
        renderer?.setColours(photo);
        ready = Boolean(next);
      },
      resized: (w, h) => {
        width = w;
        height = h;
      },
    });
    const intersection = new IntersectionObserver(([entry]) => {
      intersecting = entry.isIntersecting;
    });
    intersection.observe(box);
    const offSettled = onSettledFrame((frame) => {
      settled = frame;
    });
    const untheme = observeTheme(() => {
      style = null;
      themeRevision += 1;
    });
    return () => {
      untheme();
      offSettled();
      intersection.disconnect();
      unmount();
      renderer = null;
    };
  });
</script>

<div class="colorist-wheel" class:frameless bind:this={box}>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
  <canvas bind:this={overlay} aria-hidden="true"></canvas>
</div>

<style>
  .colorist-wheel {
    position: relative;
    width: 100%;
    aspect-ratio: 1;
    margin: 0 auto;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--media-bg);
  }
  .colorist-wheel.frameless {
    border: 0;
    border-radius: 0;
    background: transparent;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
</style>
