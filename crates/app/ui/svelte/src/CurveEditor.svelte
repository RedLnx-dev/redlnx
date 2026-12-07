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
  import { Tween } from 'svelte/motion';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { createPointCurve } from './lib/point-curve.js';
  import { morphOptions } from './motion-preference.js';

  let { spec, svg, onreadout } = $props();

  const VIEW = 256;
  const HIT = 10;
  const POINT_R = 5;
  const EPS = 1e-4;
  const MAX_POINTS = 16;
  const IDENTITY = [
    { input: 0, output: 0 },
    { input: 1, output: 1 },
  ];

  let hitEl;
  let dragIndex = $state(null);
  let dragPoints = $state(null);
  let dragPointerId = null;
  let hoverIndex = $state(null);

  // `spec.read`/`spec.commit` are the adapter seam: a curve that does not live
  // at a dotted adjustments path (a mask's local curve, whose payload is a
  // string sequence inside the mask tree) supplies its own pair. Everything
  // else below — interaction, morph, rendering — is shared.
  const storePoints = $derived.by(() => {
    const raw = spec.read
      ? spec.read($manualEditStore)
      : readPath($manualEditStore?.adjustments, spec.path);
    if (!Array.isArray(raw) || raw.length < 2 || isDiagonal(raw)) {
      return IDENTITY.map((p) => ({ ...p }));
    }
    return sanitise(raw);
  });
  const points = $derived(dragPoints ?? storePoints);
  const photoPath = $derived($manualEditStore?.photoPath);

  const targetSamples = $derived(curveSamples(points));
  const morph = new Tween(curveSamples(IDENTITY));
  let primed = false;
  let lastPhoto;
  $effect(() => {
    const target = targetSamples;
    const photo = photoPath;
    if (dragIndex != null || dragPoints) {
      morph.set(target, { duration: 0 });
      return;
    }
    const photoChanged = photo !== lastPhoto;
    lastPhoto = photo;
    const instant = !primed || photoChanged;
    primed = true;
    morph.set(target, morphOptions(instant));
  });
  const curvePath = $derived(samplesToPath(morph.current));

  const markers = $derived(
    points.map((p, i) => ({
      x: (p.input * VIEW).toFixed(2),
      y: ((1 - p.output) * VIEW).toFixed(2),
      endpoint: i === 0 || i === points.length - 1,
    })),
  );

  const activeIndex = $derived(dragIndex ?? hoverIndex);
  $effect(() => {
    const point = activeIndex == null ? null : points[activeIndex];
    onreadout?.(
      point
        ? { input: Math.round(point.input * 255), output: Math.round(point.output * 255) }
        : null,
    );
  });

  function svgCoords(e) {
    const r = svg.getBoundingClientRect();
    return {
      x: ((e.clientX - r.left) / r.width) * VIEW,
      y: ((e.clientY - r.top) / r.height) * VIEW,
    };
  }
  function svgToNorm(x, y) {
    return { input: clamp01(x / VIEW), output: clamp01(1 - y / VIEW) };
  }
  function findPointAt(x, y, pts) {
    let best = -1;
    let bestD = 1;
    for (let i = 0; i < pts.length; i++) {
      const onBorder = pts[i].input <= EPS || pts[i].input >= 1 - EPS;
      const dx = (pts[i].input * VIEW - x) / (onBorder ? HIT * 2 : HIT);
      const dy = ((1 - pts[i].output) * VIEW - y) / HIT;
      const d2 = dx * dx + dy * dy;
      if (d2 < bestD) {
        best = i;
        bestD = d2;
      }
    }
    return best;
  }

  function onPointerDown(e) {
    if (e.button !== 0 && e.button !== undefined) return;
    const { x, y } = svgCoords(e);
    const pts = points.map((p) => ({ ...p }));
    const idx = findPointAt(x, y, pts);

    if (e.altKey && idx > 0 && idx < pts.length - 1) {
      pts.splice(idx, 1);
      commit(pts);
      return;
    }
    if (idx >= 0) {
      startDrag(e, idx, pts);
      return;
    }
    if (pts.length >= MAX_POINTS) return;
    const norm = svgToNorm(x, y);
    pts.push(norm);
    pts.sort((a, b) => a.input - b.input);
    startDrag(e, pts.indexOf(norm), pts);
    commit(pts);
  }

  function startDrag(e, index, pts) {
    dragIndex = index;
    dragPoints = pts;
    dragPointerId = e.pointerId;
    hitEl.setPointerCapture?.(e.pointerId);
    manualEdit.beginAdjustmentHistoryGesture(spec.path);
    beginDevelopDrag(e.pointerId, spec.path);
  }
  function onPointerMove(e) {
    if (dragPointerId != null && e.pointerId !== dragPointerId) return;
    if (dragIndex == null) {
      const { x: hx, y: hy } = svgCoords(e);
      const found = findPointAt(hx, hy, points);
      hoverIndex = found >= 0 ? found : null;
      return;
    }
    const pts = (dragPoints ?? points).map((p) => ({ ...p }));
    const { x, y } = svgCoords(e);
    const norm = svgToNorm(x, y);
    const last = pts.length - 1;
    const lo = dragIndex > 0 ? pts[dragIndex - 1].input + EPS : 0;
    const hi = dragIndex < last ? pts[dragIndex + 1].input - EPS : 1;
    let output = norm.output;
    if (last > 0 && dragIndex === 0) output = Math.min(output, pts[1].output);
    else if (last > 0 && dragIndex === last) output = Math.max(output, pts[last - 1].output);
    pts[dragIndex] = { input: Math.max(lo, Math.min(hi, norm.input)), output };
    dragPoints = pts;
    commit(pts);
  }
  function endDrag(e) {
    if (dragIndex == null || (e?.pointerId != null && e.pointerId !== dragPointerId)) return;
    const pointerId = dragPointerId;
    dragIndex = null;
    dragPoints = null;
    dragPointerId = null;
    if (e?.pointerId != null && hitEl.hasPointerCapture?.(e.pointerId)) {
      hitEl.releasePointerCapture(e.pointerId);
    }
    manualEdit.endAdjustmentHistoryGesture(spec.path);
    endDevelopDrag(pointerId);
  }
  function onDblClick() {
    commit(IDENTITY.map((p) => ({ ...p })));
  }
  function onPointerLeave() {
    if (dragIndex == null) hoverIndex = null;
  }
  function curveSurface(node) {
    hitEl = node;
    node.addEventListener('pointerdown', onPointerDown);
    node.addEventListener('pointermove', onPointerMove);
    node.addEventListener('pointerup', endDrag);
    node.addEventListener('pointercancel', endDrag);
    node.addEventListener('lostpointercapture', endDrag);
    node.addEventListener('pointerleave', onPointerLeave);
    node.addEventListener('dblclick', onDblClick);
    window.addEventListener('blur', endDrag);
    return {
      destroy() {
        endDrag();
        window.removeEventListener('blur', endDrag);
        node.removeEventListener('pointerdown', onPointerDown);
        node.removeEventListener('pointermove', onPointerMove);
        node.removeEventListener('pointerup', endDrag);
        node.removeEventListener('pointercancel', endDrag);
        node.removeEventListener('lostpointercapture', endDrag);
        node.removeEventListener('pointerleave', onPointerLeave);
        node.removeEventListener('dblclick', onDblClick);
      },
    };
  }

  function commit(pts) {
    const cleaned = sanitise(pts);
    if (spec.commit) {
      spec.commit(cleaned, isIdentity(cleaned));
      return;
    }
    const entries = [[spec.path, cleaned]];
    if (spec.enablePath && !isIdentity(cleaned)) entries.push([spec.enablePath, true]);
    manualEdit.setAdjustmentsPaths(entries, spec.path);
  }

  function curveSamples(pts) {
    const sample = createPointCurve(pts ?? []);
    return Array.from({ length: VIEW + 1 }, (_, x) => (1 - sample(x / VIEW)) * VIEW);
  }

  function samplesToPath(ys) {
    if (!ys || ys.length === 0) return '';
    let d = `M 0 ${ys[0].toFixed(2)}`;
    for (let x = 1; x < ys.length; x++) d += ` L ${x} ${ys[x].toFixed(2)}`;
    return d;
  }

  function sanitise(pts) {
    const kept = pts
      .map((p) => ({ input: clamp01(p.input), output: clamp01(p.output) }))
      .sort((a, b) => a.input - b.input)
      .reduce((acc, p) => {
        if (acc.length === 0 || p.input - acc[acc.length - 1].input > EPS) acc.push(p);
        return acc;
      }, []);
    const last = kept.length - 1;
    if (last > 0) {
      kept[0].output = Math.min(kept[0].output, kept[1].output);
      kept[last].output = Math.max(kept[last].output, kept[last - 1].output);
    }
    return kept.slice(0, MAX_POINTS);
  }
  function isDiagonal(pts) {
    const inputs = pts.map((p) => Number(p.input));
    const spansFullRange = Math.min(...inputs) <= EPS && Math.max(...inputs) >= 1 - EPS;
    return spansFullRange && pts.every((p) => approx(Number(p.input), Number(p.output)));
  }
  function isIdentity(pts) {
    return (
      pts.length === 2 &&
      approx(pts[0].input, 0) &&
      approx(pts[0].output, 0) &&
      approx(pts[1].input, 1) &&
      approx(pts[1].output, 1)
    );
  }
  function readPath(obj, path) {
    return path.split('.').reduce((a, k) => (a == null ? a : a[k]), obj);
  }
  function clamp01(v) {
    return !Number.isFinite(v) ? 0 : Math.max(0, Math.min(1, v));
  }
  function approx(a, b) {
    return Math.abs(a - b) < 1e-4;
  }
</script>

<path class="me-curve-line" d={curvePath} style="--me-curve-color:{spec.channelColor}" fill="none" />
<g class="me-curve-points">
  {#each markers as m, i (i)}
    <circle
      cx={m.x}
      cy={m.y}
      r={POINT_R}
      class="me-curve-point"
      class:is-endpoint={m.endpoint}
      class:is-hot={dragIndex === i || (dragIndex == null && hoverIndex === i)}
    />
  {/each}
</g>
<rect
  class="me-curve-hit"
  class:is-over-point={dragIndex == null && hoverIndex != null}
  class:is-dragging={dragIndex != null}
  x="0"
  y="0"
  width={VIEW}
  height={VIEW}
  use:curveSurface
/>

<style>
  .me-curve-hit {
    fill: transparent;
    cursor: crosshair;
  }
  .me-curve-hit.is-over-point {
    cursor: grab;
  }
  .me-curve-hit.is-dragging {
    cursor: grabbing;
  }
  .me-curve-line {
    stroke: var(--me-curve-color, var(--primary));
    stroke-width: 1.5;
  }
  .me-curve-point {
    fill: var(--bg-input);
    stroke: var(--text);
    stroke-width: 1.5;
  }
  .me-curve-point.is-endpoint {
    fill: var(--text-muted);
  }
  .me-curve-point.is-hot {
    stroke: var(--primary);
    stroke-width: 2;
  }
</style>
