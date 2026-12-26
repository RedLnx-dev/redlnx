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
  import { onDestroy, untrack } from 'svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { previewContentRect, previewGeometryChanged } from './lib/preview-geometry.js';
  import { createBrushDragSession, createBrushSizing, pointerPressure, steppedSize } from './lib/brush-paint.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { retouchTool, selectRetouch, setRetouchSetting, updateRetouchSetting } from './lib/retouch-tool-state.svelte.js';
  import { keyboardCaptured, registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { alignedSource, clampPoint, hitRetouch, inPlace, moveRetouch, toCanvas, toDisplay, withMode, withSourceMode } from './lib/retouch-source.js';
  import { claimBrushPicker } from './lib/photo-picker.svelte.js';
  import { orientedPhotoSize } from './lib/aspect-ratios.js';
  import { retouchFrame, suggestRetouchSource } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';

  // How much of its softness a removal's edge keeps (`SOFT_EDGE_GAIN` in
  // `ops/retouch.rs`): where the smoothstep of a dab reaches a half.
  const REMOVE_EDGE = 0.5;
  let { image, modeActive = false } = $props();
  let root = $state(null);
  let rect = $state(null);
  let draft = $state.raw(null);
  let cursor = $state(null);
  let drag = null;
  let generation = 0;
  let commitFrame = 0;
  // Held, the brush draws straight (`develop.brushStraight`): a press extends
  // the selected stroke to it, a drag keeps to an axis.
  let straightHeld = false;
  // Held, a drag sizes the brush (`develop.brushResize`) instead of painting.
  let sizeHeld = false;
  const sizing = createBrushSizing();
  const brush = createBrushDragSession({
    onPoint: (stroke) => {
      if (draft) {
        draft = { ...draft, stroke: { points: stroke.points, flow: stroke.flow } };
        if (drag?.inserted || drag?.extending) scheduleCommit();
      }
    },
    straight: () => straightHeld,
  });
  // Stored on the uncropped canvas; drawn, hit and edited on the display.
  const transform = $derived($manualEditStore?.adjustments?.transform);
  const canvasWidth = $derived(orientedPhotoSize($manualEditStore).width);
  const canvasHeight = $derived(orientedPhotoSize($manualEditStore).height);
  let maps = $state.raw(null);
  $effect(() => {
    const [width, height, current] = [canvasWidth, canvasHeight, transform];
    maps = null;
    if (!modeActive || !current) return;
    let live = true;
    retouchFrame(width, height, current).then((next) => { if (live) maps = next; },
      (error) => console.warn('[retouch] display mapping failed', error));
    return () => { live = false; };
  });
  const frame = $derived(maps && rect
    ? { ...maps, canvas: { width: canvasWidth, height: canvasHeight }, display: { width: rect.width, height: rect.height } } : null);
  $effect(() => {
    retouchTool.frame = frame;
    return () => { retouchTool.frame = null; };
  });
  const spots = $derived(frame ? ($manualEditStore?.adjustments?.spots ?? []).map((spot) => toDisplay(spot, frame)) : []);
  const photoPath = $derived($manualEditStore?.photoPath);
  const variantId = $derived($manualEditStore?.activeVariantId);
  const baseline = $derived($manualEditStore?.baselineAdjustments);
  const shown = $derived(draft
    ? (spots.some((spot) => spot.id === draft.id) ? spots.map((spot) => spot.id === draft.id ? draft : spot) : [...spots, draft])
    : spots);

  $effect(() => {
    modeActive;
    photoPath;
    variantId;
    baseline;
    untrack(() => cancel(false));
  });
  onDestroy(() => cancel(false));
  $effect(() => {
    if (modeActive && retouchTool.shape === 'brush') return claimBrushPicker('retouch');
  });
  // Entering Retouch starts a removal brush.
  $effect(() => {
    if (!modeActive) return;
    untrack(() => {
      setRetouchSetting('shape', 'brush');
      setRetouchSetting('mode', 'remove');
      selectRetouch(null);
    });
  });

  // Delete removes the selected correction; the filmstrip leaves a key a
  // tool took (its photos' Delete).
  $effect(() => {
    if (!modeActive) return;
    const onKey = (event) => {
      if (event.key !== 'Delete' && event.key !== 'Backspace') return;
      if (event.target instanceof Element
        && event.target.closest('input, textarea, select, [contenteditable="true"], [role="textbox"]')) return;
      const id = retouchTool.activeId || retouchTool.lastId;
      if (!id || drag || keyboardCaptured(root)) return;
      event.preventDefault();
      const current = manualEdit.getState().adjustments?.spots ?? [];
      manualEdit.setAdjustmentField('spots', current.filter((spot) => spot.id !== id));
      selectRetouch(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  // The pins and handles fade while the pointer rests or is off the photo,
  // so the photo shows what the corrections did; a move, a drag or a
  // selection brings them back.
  const REST_MS = 900;
  let resting = $state(false);
  let restTimer = 0;
  function wake() {
    resting = false;
    clearTimeout(restTimer);
    restTimer = setTimeout(() => { if (!drag) resting = true; }, REST_MS);
  }
  $effect(() => {
    retouchTool.activeId;
    untrack(wake);
    return () => clearTimeout(restTimer);
  });

  $effect(() => registerShortcutHandler('develop.brushStraight', {
    when: () => modeActive && retouchTool.shape === 'brush' && !keyboardCaptured(root),
    press: () => { straightHeld = true; },
    release: () => { straightHeld = false; },
  }));

  $effect(() => registerShortcutHandler('develop.brushResize', {
    when: () => modeActive && retouchTool.shape === 'brush' && !keyboardCaptured(root),
    press: () => { sizeHeld = true; },
    release: () => { sizeHeld = false; },
  }));

  $effect(() => {
    const bindings = [
      ['develop.brushLarger', 'radius', 0.01, 0.001, 0.5],
      ['develop.brushSmaller', 'radius', -0.01, 0.001, 0.5],
      ['develop.brushSofter', 'feather', 0.01, 0, 1],
      ['develop.brushHarder', 'feather', -0.01, 0, 1],
    ].map(([id, field, delta, min, max]) => registerShortcutHandler(id, {
      when: () => modeActive && !keyboardCaptured(root),
      enabled: () => !drag && !retouchTool.pending,
      run: (event) => {
        if (event?.type === 'wheel' && !root?.contains(event.target)) return false;
        const selected = spots.find((spot) => spot.id === retouchTool.activeId);
        const current = (selected ?? retouchTool)[field];
        const value = field === 'radius'
          ? steppedSize(current, Math.sign(delta), event, min, max)
          : Math.max(min, Math.min(max, current + delta));
        setRetouchSetting(field, value);
        if (selected) commit({ ...selected, [field]: value });
      },
    }));
    return () => bindings.forEach((unregister) => unregister());
  });

  $effect(() => {
    if (!modeActive || !root || !image) { rect = null; return; }
    let frame;
    const measure = () => {
      const next = previewContentRect(image, root);
      if (next && previewGeometryChanged(rect, next)) {
        rect = next;
        retouchTool.width = next.width;
        retouchTool.height = next.height;
      }
      frame = requestAnimationFrame(measure);
    };
    measure();
    return () => cancelAnimationFrame(frame);
  });

  function point(event, inside = false) {
    if (!rect || !root) return null;
    const bounds = root.getBoundingClientRect();
    const p = { x: (event.clientX - bounds.left - rect.x) / rect.width,
      y: (event.clientY - bounds.top - rect.y) / rect.height };
    if (inside && (p.x < 0 || p.x > 1 || p.y < 0 || p.y > 1)) return null;
    return clampPoint(p);
  }

  function down(event) {
    if (event.button !== 0 || !modeActive || !rect || !frame || drag || retouchTool.pending) return;
    // A press only takes a handle that was in sight when it came.
    const inSight = !resting;
    wake();
    const p = point(event, true);
    const state = manualEdit.getState();
    if (!p || !state.adjustments) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.altKey) {
      const selected = spots.find((spot) => spot.id === retouchTool.activeId);
      if (inPlace(selected?.mode) || (!selected && inPlace(retouchTool.mode))) return;
      if (selected) commit(moveRetouch(selected, 'source_point', selected.source_point, p));
      else retouchTool.sourceAnchor = p;
      return;
    }
    root.focus({ preventScroll: true });
    root.setPointerCapture?.(event.pointerId);
    if (sizeHeld && retouchTool.shape === 'brush') {
      const { radius } = spots.find((spot) => spot.id === retouchTool.activeId) ?? retouchTool;
      sizing.start(event, radius * Math.min(rect.width, rect.height));
      if (retouchTool.activeId) manualEdit.beginAdjustmentHistoryGesture('spots');
      return;
    }
    const pressed = { ...p, pressure: pointerPressure(event), timestamp: Math.max(0, Math.round(event.timeStamp)) };
    const extended = straightHeld && retouchTool.shape === 'brush'
      ? spots.find((spot) => spot.id === (retouchTool.activeId || retouchTool.lastId) && spot.stroke?.points?.length) : null;
    if (extended) {
      // The same correction, its stroke running on in a straight line.
      drag = { base: extended, start: p, handle: 'center', creating: false, suggest: false, extending: true, brushing: true,
        photoPath: state.photoPath, variantId: state.activeVariantId, baseline: state.baselineAdjustments,
        expectedSpots: state.adjustments.spots, pointerId: event.pointerId };
      draft = extended;
      manualEdit.beginAdjustmentHistoryGesture('spots');
      beginDevelopDrag(event.pointerId, 'spots');
      brush.start({ size: extended.radius, feather: (1 - extended.feather) * 100, flow: extended.stroke.flow },
        pressed, rect, extended.stroke.points);
      return;
    }
    const near = inSight ? hitRetouch(spots, retouchTool.activeId || retouchTool.lastId, p, rect) : null;
    const sourcing = !!near && !!retouchTool.lastId && near.spot.id === retouchTool.lastId && near.handle !== 'center';
    const hit = sourcing || !retouchTool.creating ? near : null;
    const sourceMode = retouchTool.mode === 'clone' ? retouchTool.source_mode : 'independent';
    const source = inPlace(retouchTool.mode) ? p
      : retouchTool.sourceAnchor ?? (sourceMode === 'aligned' ? alignedSource(spots, p) : null);
    const base = hit?.spot ?? withMode(withSourceMode({
      id: crypto.randomUUID(), enabled: true, center: p,
      source_point: source ?? clampPoint({ x: p.x + 0.1, y: p.y }),
      radius: retouchTool.radius,
      feather: retouchTool.feather, opacity: retouchTool.opacity, mode: retouchTool.mode,
    }, sourceMode, rect.width, rect.height), retouchTool.mode);
    selectRetouch(base.id);
    retouchTool.sourceAnchor = null;
    drag = { base, start: p, handle: hit?.handle ?? 'center', sourcing, creating: !hit, suggest: !hit && !source,
      photoPath: state.photoPath, variantId: state.activeVariantId, baseline: state.baselineAdjustments,
      expectedSpots: state.adjustments.spots, pointerId: event.pointerId };
    draft = base;
    if (!hit && retouchTool.shape === 'brush') {
      drag.brushing = true;
      brush.start({ size: base.radius, feather: (1 - base.feather) * 100, flow: retouchTool.flow }, pressed, rect);
    }
    manualEdit.beginAdjustmentHistoryGesture('spots');
    beginDevelopDrag(event.pointerId, 'spots');
    if (drag.brushing) {
      commit(draft, true);
      drag.inserted = true;
      if (drag.suggest) {
        const session = drag;
        session.sourceRequest = suggestRetouchSource(base.center, base.radius, state.adjustments.transform)
          .then((source) => {
            if (drag === session && draft && samePhoto(session) && sameRevision(session)) {
              draft = withSourceMode({ ...draft, source_point: source, source_quad: null }, draft.source_mode, rect.width, rect.height);
              commit(draft);
            }
            return { source };
          }, (error) => ({ error }));
      }
    }
  }

  function samePhoto(session) {
    const state = manualEdit.getState();
    return state.photoPath === session.photoPath && state.activeVariantId === session.variantId
      && state.baselineAdjustments === session.baseline;
  }

  function sameRevision(session) {
    return manualEdit.getState().adjustments?.spots === session.expectedSpots;
  }

  function commit(display, creating = false) {
    if (!frame) return;
    const spot = toCanvas(display, frame);
    const current = manualEdit.getState().adjustments?.spots ?? [];
    manualEdit.setAdjustmentField('spots', creating ? [...current, spot]
      : current.map((entry) => entry.id === spot.id ? spot : entry));
    if (drag) drag.expectedSpots = manualEdit.getState().adjustments?.spots;
  }

  function flushCommit() {
    cancelAnimationFrame(commitFrame);
    commitFrame = 0;
    if (draft && drag && samePhoto(drag) && sameRevision(drag)) commit(draft);
  }

  function scheduleCommit() {
    // Preserve every pen sample, but notify the shared editor only once per frame.
    if (!commitFrame) commitFrame = requestAnimationFrame(flushCommit);
  }

  function move(event) {
    if (sizing.active) {
      const radius = rect && sizing.radius(event);
      if (radius) updateRetouchSetting('radius', Math.max(0.001, Math.min(0.5, radius / Math.min(rect.width, rect.height))));
      return;
    }
    cursor = point(event, true);
    wake();
    if (!drag || retouchTool.pending || event.pointerId !== drag.pointerId) return;
    if (!sameRevision(drag)) { cancel(false); return; }
    const coalesced = event.getCoalescedEvents?.();
    const samples = coalesced?.length ? coalesced : [event];
    const p = point(samples.at(-1));
    if (!p || !samePhoto(drag)) return;
    if (drag.brushing) {
      for (const sample of samples) {
        const position = point(sample, true);
        if (position) brush.sample({ ...position, pressure: pointerPressure(sample), timestamp: Math.max(0, Math.round(sample.timeStamp)) });
      }
      return;
    }
    draft = moveRetouch(drag.base, drag.handle, drag.start, p);
    if (!drag.creating) scheduleCommit();
  }

  async function up(event) {
    if (sizing.radius(event) !== null) {
      stopSizing();
      return;
    }
    if (!drag || !draft || event.pointerId !== drag.pointerId || retouchTool.pending) return;
    event.preventDefault();
    event.stopPropagation();
    if (drag.brushing) brush.finish();
    if (commitFrame) flushCommit();
    const session = drag;
    const token = ++generation;
    let spot = draft;
    if (session.suggest) {
      retouchTool.pending = true;
      try {
        const result = session.sourceRequest ? await session.sourceRequest : {
          source: await suggestRetouchSource(spot.center, spot.radius, manualEdit.getState().adjustments.transform),
        };
        if (result.error) throw result.error;
        const source = result.source;
        if (token !== generation || !samePhoto(session)) return;
        spot = withSourceMode({ ...spot, source_point: source, source_quad: null }, spot.source_mode, rect.width, rect.height);
      } catch (error) {
        if (token !== generation || !samePhoto(session)) return;
        retouchTool.sourceError = true;
        console.warn('[retouch] automatic source suggestion failed', error);
      }
    }
    if (token !== generation || !samePhoto(session)) return;
    if (!sameRevision(session)) { finish(); return; }
    commit(spot, session.creating && !session.inserted);
    finish();
    // The tool goes on to the next stroke: this one is edited once it is chosen,
    // but for its source, still within reach.
    if ((session.creating && session.brushing) || session.sourcing) {
      selectRetouch(null);
      retouchTool.lastId = spot.id;
    }
  }

  function stopSizing() {
    if (!sizing.active) return;
    sizing.stop();
    if (retouchTool.activeId) manualEdit.endAdjustmentHistoryGesture('spots');
  }

  function finish() {
    stopSizing();
    cancelAnimationFrame(commitFrame);
    commitFrame = 0;
    brush.cancel();
    if (drag) {
      manualEdit.endAdjustmentHistoryGesture('spots');
      endDevelopDrag(drag.pointerId);
    }
    drag = null;
    draft = null;
    retouchTool.pending = false;
  }

  function cancel(restore = true) {
    generation += 1;
    if (restore && drag && samePhoto(drag) && sameRevision(drag)) {
      if (drag.inserted) {
        const current = manualEdit.getState().adjustments.spots ?? [];
        manualEdit.setAdjustmentField('spots', current.filter((spot) => spot.id !== drag.base.id));
      } else if (!drag.creating) commit(drag.base);
    }
    finish();
    cursor = null;
  }

  function keydown(event) {
    if (event.key === 'Escape') {
      event.preventDefault();
      cancel();
      selectRetouch(null);
      retouchTool.sourceAnchor = null;
    }
  }
</script>

<svelte:window onblur={() => cancel()} onlostpointercapture={(event) => { if (!retouchTool.pending && event.pointerId === drag?.pointerId) cancel(); }} />

<div bind:this={root} class="overlay" class:active={modeActive} role="button" tabindex={modeActive ? 0 : -1}
  aria-label={t('manualEdit.retouch.overlay')} onpointerdown={down} onpointermove={move}
  onpointerup={up} onpointercancel={() => cancel()} onkeydown={keydown} onpointerleave={() => { if (!drag) { cursor = null; resting = true; } }}>
  {#if modeActive && rect}
    <svg class="canvas" aria-hidden="true">
      <svg x={rect.x} y={rect.y} width={rect.width} height={rect.height} overflow="visible">
        <g class="spots" class:resting>
        {#each shown.filter((spot) => spot.enabled) as spot (spot.id)}
          {@const chosen = spot.id === (retouchTool.activeId || draft?.id)}
          {@const active = chosen || (retouchTool.creating && spot.id === retouchTool.lastId)}
          {@const radius = spot.radius * Math.min(rect.width, rect.height)}
          <g class:selected={chosen}>
            {#if active}
              {@const sourced = !inPlace(spot.mode)}
              {#if sourced}
                <line x1={spot.center.x * rect.width} y1={spot.center.y * rect.height}
                  x2={spot.source_point.x * rect.width} y2={spot.source_point.y * rect.height} />
              {/if}
              {#if spot.stroke?.points?.length}
                <!-- The stroke's band and line only while it is drawn: after, the photo shows what it did. -->
                {#if draft?.id === spot.id}
                  <polyline class="stroke-area" stroke-width={radius * 2}
                    points={spot.stroke.points.map((p) => `${p.x * rect.width},${p.y * rect.height}`).join(' ')} />
                  <polyline class="outline" points={spot.stroke.points.map((p) => `${p.x * rect.width},${p.y * rect.height}`).join(' ')} />
                  <polyline class="target" points={spot.stroke.points.map((p) => `${p.x * rect.width},${p.y * rect.height}`).join(' ')} />
                {/if}
                {#if sourced && spot.source_mode !== 'perspective'}
                  <polyline class="source" points={spot.stroke.points.map((p) => `${(p.x + spot.source_point.x - spot.center.x) * rect.width},${(p.y + spot.source_point.y - spot.center.y) * rect.height}`).join(' ')} />
                {/if}
              {:else}
                <circle class="outline" cx={spot.center.x * rect.width} cy={spot.center.y * rect.height} r={radius} />
                <circle class="target" cx={spot.center.x * rect.width} cy={spot.center.y * rect.height} r={radius} />
              {/if}
              {#if sourced && spot.source_mode === 'perspective' && spot.source_quad}
                <polygon class="outline" points={spot.source_quad.map((p) => `${p.x * rect.width},${p.y * rect.height}`).join(' ')} />
                <polygon class="source" points={spot.source_quad.map((p) => `${p.x * rect.width},${p.y * rect.height}`).join(' ')} />
                {#each spot.source_quad as corner}
                  <rect class="handle" x={corner.x * rect.width - 4} y={corner.y * rect.height - 4} width="8" height="8" />
                {/each}
              {:else if sourced}
                <circle class="outline" cx={spot.source_point.x * rect.width} cy={spot.source_point.y * rect.height} r={radius} />
                <circle class="source" cx={spot.source_point.x * rect.width} cy={spot.source_point.y * rect.height} r={radius} />
              {/if}
              {#if sourced}
                <circle class="handle" cx={spot.source_point.x * rect.width} cy={spot.source_point.y * rect.height} r="6" />
                <text class="source-label" x={spot.source_point.x * rect.width} y={spot.source_point.y * rect.height} dy="-12">{t('manualEdit.retouch.sourceHandle')}</text>
              {/if}
            {/if}
            <circle class="pin" cx={spot.center.x * rect.width} cy={spot.center.y * rect.height} r="8" />
            <text x={spot.center.x * rect.width} y={spot.center.y * rect.height} dy="0.35em">{spots.findIndex((s) => s.id === spot.id) + 1 || spots.length + 1}</text>
          </g>
        {/each}
        </g>
        {#if retouchTool.sourceAnchor}
          <circle class="handle" cx={retouchTool.sourceAnchor.x * rect.width} cy={retouchTool.sourceAnchor.y * rect.height} r="5" />
        {/if}
        {#if cursor && (retouchTool.creating || draft?.stroke || retouchTool.shape === 'brush')}
          {@const radius = retouchTool.radius * Math.min(rect.width, rect.height)}
          <circle class="outline" cx={cursor.x * rect.width} cy={cursor.y * rect.height} r={radius} />
          <circle cx={cursor.x * rect.width} cy={cursor.y * rect.height} r={radius} />
          <circle class="source" cx={cursor.x * rect.width} cy={cursor.y * rect.height} r={radius * (1 - retouchTool.feather * (retouchTool.mode === 'remove' ? REMOVE_EDGE : 1))} />
        {/if}
      </svg>
    </svg>
  {/if}
</div>

<style>
  .overlay { position: absolute; inset: 0; pointer-events: none; touch-action: none; outline: none; }
  .overlay.active { pointer-events: auto; cursor: crosshair; }
  .canvas { width: 100%; height: 100%; overflow: hidden; pointer-events: none; }
  .spots { transition: opacity var(--dur-base) var(--ease-out); }
  .spots.resting { opacity: 0; }
  line, circle, polygon, polyline:not(.stroke-area), rect { fill: none; stroke: var(--text-bright); stroke-width: 1; vector-effect: non-scaling-stroke; }
  .stroke-area { fill: none; stroke: var(--text-bright); stroke-linecap: round; stroke-linejoin: round; opacity: 0.12; }
  line { stroke-dasharray: 3 3; }
  .outline { stroke: var(--bg); stroke-width: 3; }
  .source { stroke-dasharray: 5 4; }
  .pin, .handle { fill: var(--bg-elevated); stroke: var(--text-bright); }
  .selected .pin { fill: var(--primary); stroke: var(--primary-contrast); }
  text { fill: var(--text-bright); stroke: none; text-anchor: middle; font: 600 10px var(--mono); }
  .selected text { fill: var(--primary-contrast); }
  .selected .source-label { fill: var(--text-bright); paint-order: stroke; stroke: var(--bg); stroke-width: 3; }
</style>
