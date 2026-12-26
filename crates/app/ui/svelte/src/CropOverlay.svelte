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
  import { onDestroy, untrack } from 'svelte';
  // Crop rectangle writing `transform.crop.{left,top,right,bottom,enabled}` as
  // 0..1 fractions. Owns no image or zoom/pan; technique from svelte-easy-crop
  // (MIT: rAF-throttled drag, getBoundingClientRect mapping, thirds grid). The
  // rect is read every frame, so the preview's zoom/pan is already in it. The
  // box stays axis-aligned; dragging outside it straightens the image.
  import { manualEdit, manualEditStore, selectReadable } from './lib/store-bridge.js';
  import { cropMode, setCropMode } from './lib/crop-mode.svelte.js';
  import { ratioFor } from './lib/aspect-ratios.js';
  import {
    resizeCrop,
    straightenAngle,
  } from './lib/crop-geometry.js';
  import CropGuideFigure from './atoms/CropGuideFigure.svelte';
  import { cropGuide } from './lib/crop-guides.svelte.js';
  import { applyStraighten, cropOnCanvas, cropCanvas, resolveCrop, straightenOf } from './lib/crop-apply.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { setNativeGeometryPreview } from '../../features/manual-edit/native-preview.js';
  import { keyboardCaptured, registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { t } from './lib/i18n.js';

  // `image` = the hosted preview <img> (passed by ManualEditPanel); `pane` = the
  // overlay's positioned ancestor (this component's root fills it).
  let { image, modeActive = true } = $props();

  let rootEl;
  let content = $state(null); // {x,y,w,h} image content rect, pane-relative px
  let drag = $state(null); // {L,T,R,B} live during a gesture (else store-driven)
  let active = null; // current gesture: { mode, startCrop, startFrac }
  let straighten = $state(false);
  const geometryState = selectReadable((state) => ({
    transform: state.adjustments?.transform,
    width: state.width,
    height: state.height,
    captureMetadata: state.captureMetadata,
    photoPath: state.photoPath,
    variantId: state.activeVariantId,
  }), (a, b) => Object.keys(a).every((key) => a[key] === b[key]));

  const hasPhoto = $derived(!!$manualEditStore?.adjustments);
  const visible = $derived(modeActive && cropMode.active && hasPhoto);
  // A quarter turn swaps the photo's sides, and it is in the edit.
  const photo = $derived({ ...$geometryState, adjustments: { transform: $geometryState.transform } });
  let paneWidth = $state(0);
  let paneHeight = $state(0);
  // A viewer being resized keeps its canvas until it stops: each new one is a render.
  const RESIZE_SETTLE_MS = 120;
  let pane = $state.raw(null);
  $effect(() => {
    const size = { width: paneWidth, height: paneHeight };
    if (!size.width || !size.height) return;
    if (!untrack(() => pane)) {
      pane = size;
      return;
    }
    const timer = setTimeout(() => (pane = size), RESIZE_SETTLE_MS);
    return () => clearTimeout(timer);
  });
  // Its padding is the room the frame keeps from the viewer's edges.
  const canvasWindow = $derived(pane
    ? cropCanvas(photo, pane, Number.parseFloat(getComputedStyle(rootEl).paddingTop) || 0)
    : null);
  let gestureContext;
  $effect(() => {
    const context = { visible, photoPath: $manualEditStore.photoPath, variantId: $manualEditStore.activeVariantId };
    if (gestureContext && (context.visible !== gestureContext.visible
      || context.photoPath !== gestureContext.photoPath || context.variantId !== gestureContext.variantId)) {
      untrack(cancelGesture);
      if (context.visible || context.photoPath !== gestureContext.photoPath || context.variantId !== gestureContext.variantId) {
        fittedCrop = null;
      }
    }
    gestureContext = context;
  });
  onDestroy(() => {
    cancelGesture();
    cropMode.rect = null;
  });

  // Enter applies the crop and closes the tool, as Done does. A focused
  // control outside the overlay keeps its own Enter.
  const OWN_ENTER = 'button, a[href], summary, [role="button"], [role="menuitem"], [role="option"], [role="tab"], [role="dialog"], [role="menu"], [role="listbox"]';
  $effect(() => registerShortcutHandler('develop.cropConfirm', {
    when: () => visible && !keyboardCaptured(rootEl),
    run: (event) => {
      const control = event?.target?.closest?.(OWN_ENTER);
      if (control && !rootEl?.contains(control)) return false;
      setCropMode(false);
    },
  }));

  const storeCrop = $derived.by(() => {
    const c = $geometryState.transform?.crop;
    return {
      L: clamp01(c?.left ?? 0),
      T: clamp01(c?.top ?? 0),
      R: clamp01(c?.right ?? 1),
      B: clamp01(c?.bottom ?? 1),
    };
  });
  const requestedCrop = $derived(drag ?? storeCrop);
  let fittedCrop = $state(null);
  const crop = $derived(fittedCrop ?? requestedCrop);
  $effect(() => {
    const state = photo;
    const transform = state.transform;
    const requested = requestedCrop;
    if (!visible || !transform) return;
    let current = true;
    const pending = resolveCrop({ ...transform, crop: {
      ...transform.crop, left: requested.L, top: requested.T, right: requested.R, bottom: requested.B,
    } }, state);
    pending.then((rect) => {
      if (current) fittedCrop = { L: rect.left, T: rect.top, R: rect.right, B: rect.bottom };
    }).catch((error) => console.warn('[crop] geometry resolution failed', error));
    return () => { current = false; };
  });
  $effect(() => {
    if (drag) return;
    cropMode.rect = visible ? { left: crop.L, top: crop.T, right: crop.R, bottom: crop.B } : null;
  });
  const aspectRatio = $derived($manualEditStore?.adjustments?.transform?.crop?.aspect_ratio ?? null);
  const storeRotation = $derived(straightenOf($manualEditStore?.adjustments?.transform));

  // Pixel box (pane-relative) for the current crop fractions over the content rect.
  const box = $derived.by(() => {
    const c = content;
    if (!c) return null;
    const { L, T, R, B } = crop;
    // On device pixels, or the frame and its guides blur over two.
    const dpr = window.devicePixelRatio || 1;
    const snap = (edge, origin) => Math.round((edge + origin) * dpr) / dpr - origin;
    const [x, right] = [L, R].map((at) => snap(c.x + at * c.w, c.ox));
    const [y, bottom] = [T, B].map((at) => snap(c.y + at * c.h, c.oy));
    return { x, y, w: right - x, h: bottom - y };
  });

  // On-screen rect of the photo's frame, which the crop fractions address: the
  // image is letterboxed in its zoomed box and may reach past the frame
  // (`cropWindow`). Recomputed each frame.
  function computeContent() {
    if (!image || !rootEl) return null;
    const natW = image.naturalWidth || 0;
    const natH = image.naturalHeight || 0;
    if (natW <= 0 || natH <= 0) return null;
    const imgR = image.getBoundingClientRect();
    const paneR = rootEl.getBoundingClientRect();
    if (imgR.width <= 0 || imgR.height <= 0) return null;
    const fit = Math.min(imgR.width / natW, imgR.height / natH);
    const [left, top, right, bottom] = manualEdit.getState().cropWindow ?? [0, 0, 1, 1];
    const cW = (natW * fit) / (right - left);
    const cH = (natH * fit) / (bottom - top);
    return {
      x: imgR.left + (imgR.width - natW * fit) / 2 - paneR.left - left * cW,
      y: imgR.top + (imgR.height - natH * fit) / 2 - paneR.top - top * cH,
      w: cW,
      h: cH,
      ox: paneR.left,
      oy: paneR.top,
    };
  }

  let rafId = 0;
  function tick() {
    const c = computeContent();
    if (c && changed(content, c)) content = c;
    if (handoff && (nativePresented() || currentSrc() !== handoff.src)) dropHandoff();
    rafId = requestAnimationFrame(tick);
  }
  $effect(() => {
    const hosted = image;
    if (!hosted) return;
    hosted.style.visibility = handoff ? 'hidden' : '';
    return () => {
      hosted.style.visibility = '';
    };
  });
  $effect(() => () => {
    manualEdit.setCropTool(false);
  });

  const currentSrc = () => image?.currentSrc || image?.src || '';
  const nativePresented = () => document.body?.classList.contains('native-preview-presented');

  let handoff = $state(null);
  let handoffTimer = 0;
  let wasVisible = false;
  function dropHandoff() {
    if (handoffTimer) {
      clearTimeout(handoffTimer);
      handoffTimer = 0;
    }
    handoff = null;
  }
  function openHandoff() {
    const stored = manualEdit.getState().adjustments?.transform?.crop;
    if (!stored?.enabled) return;
    const rect = {
      ...crop,
    };
    if (!(rect.R > rect.L) || !(rect.B > rect.T)) return;
    const canvas = manualEdit.getState().cropWindow;
    if (nativePresented()) {
      dropHandoff();
      return setNativeGeometryPreview({
        crop: cropOnCanvas({ left: rect.L, top: rect.T, right: rect.R, bottom: rect.B }, canvas),
        active: false,
        immediate: true,
      });
    }
    const c = content;
    if (!c || !rootEl) return;
    const cutW = (rect.R - rect.L) * c.w;
    const cutH = (rect.B - rect.T) * c.h;
    if (!(cutW > 0) || !(cutH > 0)) return;
    const pane = rootEl.getBoundingClientRect();
    const fit = Math.min(pane.width / cutW, pane.height / cutH);
    if (!(fit > 0) || !isFinite(fit) || Math.abs(fit - 1) < 0.002) return;
    const [left, top, right, bottom] = canvas ?? [0, 0, 1, 1];
    handoff = {
      src: currentSrc(),
      x: (pane.width - cutW * fit) / 2 + (left - rect.L) * c.w * fit,
      y: (pane.height - cutH * fit) / 2 + (top - rect.T) * c.h * fit,
      w: (right - left) * c.w * fit,
      h: (bottom - top) * c.h * fit,
    };
    handoffTimer = setTimeout(dropHandoff, 3000);
  }
  $effect(() => {
    const now = visible;
    if (wasVisible && !now) {
      untrack(openHandoff);
      manualEdit.setCropTool(false);
    }
    if (!wasVisible && now && nativePresented()) {
      setNativeGeometryPreview({
        rotationDegrees: 0,
        crop: null,
        active: false,
        immediate: true,
      });
    }
    if (now) manualEdit.setCropTool(true, canvasWindow);
    wasVisible = now;
  });
  $effect(() => () => dropHandoff());
  $effect(() => {
    if (!visible && !handoff) return;
    content = computeContent();
    rafId = requestAnimationFrame(tick);
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      rafId = 0;
    };
  });

  // ── Drag (recycled svelte-easy-crop pattern: window-level move/up + rAF commit)
  function pointerToFrac(e) {
    const c = content;
    if (!c || !rootEl) return null;
    const paneR = rootEl.getBoundingClientRect();
    return { fx: (e.clientX - paneR.left - c.x) / c.w, fy: (e.clientY - paneR.top - c.y) / c.h };
  }
  function pointerToPane(e) {
    if (!rootEl) return null;
    const paneR = rootEl.getBoundingClientRect();
    return { x: e.clientX - paneR.left, y: e.clientY - paneR.top };
  }
  function listenForGesture() {
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }
  function stopListening() {
    window.removeEventListener('pointermove', onMove);
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onUp);
  }
  function cancelGesture() {
    if (!active) return;
    const pointerId = active.pointerId;
    active = null;
    drag = null;
    if (straighten) manualEdit.endAdjustmentHistoryGesture('transform.rotation');
    straighten = false;
    stopListening();
    endDevelopDrag(pointerId);
  }

  function onDown(mode, e) {
    if (!content || active || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    active = { mode, pointerId: e.pointerId, startCrop: { ...crop }, startFrac: pointerToFrac(e) };
    drag = { ...crop };
    beginDevelopDrag(e.pointerId, 'transform.crop');
    listenForGesture();
  }
  function onStraightenDown(e) {
    if (!content || !box || active || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const startPointer = pointerToPane(e);
    if (!startPointer) return;
    active = {
      mode: 'straighten',
      pointerId: e.pointerId,
      startAngle: storeRotation,
      startCrop: { ...crop },
      centre: { x: box.x + box.w / 2, y: box.y + box.h / 2 },
      startPointer,
    };
    straighten = true;
    manualEdit.beginAdjustmentHistoryGesture('transform.rotation');
    beginDevelopDrag(e.pointerId, 'transform.rotation');
    listenForGesture();
  }
  function gestureRatio(e) {
    const s = active.startCrop;
    if (e.shiftKey) {
      const h = s.B - s.T;
      return h > 0 ? (s.R - s.L) / h : null;
    }
    const c = content;
    if (!c || !(c.w > 0) || !(c.h > 0)) return null;
    const pixelRatio = ratioFor(aspectRatio, c.w, c.h);
    return pixelRatio === null ? null : (pixelRatio * c.h) / c.w;
  }
  function onMove(e) {
    if (!active || e.pointerId !== active.pointerId) return;
    if (active.mode === 'straighten') {
      const pointer = pointerToPane(e);
      if (!pointer || !straighten) return;
      const angle = straightenAngle({
        startAngle: active.startAngle,
        centre: active.centre,
        startPointer: active.startPointer,
        pointer,
      });
      applyStraighten(round1(angle));
      return;
    }
    const f = pointerToFrac(e);
    if (!f) return;
    const m = active.mode;
    if (m === 'move') {
      const { L, T, R, B } = active.startCrop;
      const w = R - L;
      const h = B - T;
      const nL = clamp(L + (f.fx - active.startFrac.fx), 0, 1 - w);
      const nT = clamp(T + (f.fy - active.startFrac.fy), 0, 1 - h);
      const at = (l, t) => ({ L: l, T: t, R: l + w, B: t + h });
      drag = at(nL, nT);
    } else {
      const resized = resizeCrop({
        crop: active.startCrop,
        handle: m,
        pointerFrac: f,
        ratio: gestureRatio(e),
      });
      drag = resized;
    }
  }
  function onUp(e) {
    if (!active || e.pointerId !== active.pointerId) return;
    stopListening();
    const gesture = active;
    const finalCrop = drag ? { ...drag } : null;
    active = null;
    drag = null;
    if (straighten) manualEdit.endAdjustmentHistoryGesture('transform.rotation');
    else if (finalCrop) commitNow(finalCrop);
    straighten = false;
    // Crop coordinates are neutralized while the tool is open. Always publish
    // release, even when that commit therefore has the same render key.
    endDevelopDrag(gesture.pointerId);
  }
  function endCrop(e) {
    e.preventDefault();
    e.stopPropagation();
    setCropMode(false);
  }

  const cropPayload = (crop, c) => ({
    ...crop,
    left: c.L,
    top: c.T,
    right: c.R,
    bottom: c.B,
    enabled: true,
  });
  function commitNow(c) {
    const current = manualEdit.getState().adjustments?.transform?.crop;
    if (!current) return;
    manualEdit.setAdjustmentsPath('transform.crop', cropPayload(current, c));
  }

  const round1 = (v) => Math.round(v * 10) / 10;
  function clamp01(v) {
    return clamp(Number(v), 0, 1);
  }
  function changed(a, b) {
    if (!a) return true;
    return (
      Math.abs(a.x - b.x) > 0.5 ||
      Math.abs(a.y - b.y) > 0.5 ||
      Math.abs(a.w - b.w) > 0.5 ||
      Math.abs(a.h - b.h) > 0.5
    );
  }

  const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
  const CORNERS = ['nw', 'ne', 'se', 'sw'];
</script>

<svelte:window onblur={cancelGesture} />

<div class="me-crop-root" bind:this={rootEl} bind:clientWidth={paneWidth} bind:clientHeight={paneHeight} class:is-active={visible}>
  {#if handoff}
    <img
      class="me-crop-handoff"
      src={handoff.src}
      alt=""
      aria-hidden="true"
      style="left:{handoff.x}px; top:{handoff.y}px; width:{handoff.w}px; height:{handoff.h}px"
    />
  {/if}
  {#if visible && content}
    <div
      class="me-crop-straighten"
      onpointerdown={onStraightenDown}
      ondblclick={endCrop}
      role="application"
      aria-label={t('manualEdit.geometry.straightenDrag')}
    ></div>
  {/if}
  {#if visible && box}
    <div
      class="me-crop-box"
      class:is-moving={!!drag || straighten}
      style="left:{box.x}px; top:{box.y}px; width:{box.w}px; height:{box.h}px"
      onpointerdown={(e) => onDown('move', e)}
      ondblclick={endCrop}
      role="application"
      aria-label="Crop region"
    >
      <div class="me-crop-guide" style:opacity={cropGuide.opacity}>
        <CropGuideFigure
          guide={straighten ? 'grid' : cropGuide.key}
          aspect={box.h > 0 ? box.w / box.h : 1}
          stretch
        />
      </div>
      {#each CORNERS as c (c)}
        <span
          class="me-crop-rotate-pad p-{c}"
          role="button"
          tabindex="-1"
          aria-label={t('manualEdit.geometry.straightenDrag')}
          onpointerdown={onStraightenDown}
        ></span>
      {/each}
      {#each HANDLES as h (h)}
        <span
          class="me-crop-handle h-{h}"
          role="button"
          tabindex="-1"
          aria-label="Resize crop {h}"
          onpointerdown={(e) => onDown(h, e)}
        ></span>
      {/each}
    </div>
  {/if}
</div>

<style>
  /* Backdrop is click-through (pointer-events:none) so the hosted preview's
     zoom/pan/dblclick still work everywhere except on the crop box + handles. */
  .me-crop-root {
    position: absolute;
    inset: 0;
    padding: calc(var(--me-preview-inset) + var(--space-xl));
    pointer-events: none;
    overflow: hidden;
    --me-rotate-cursor:
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='24' height='24' viewBox='0 0 24 24' fill='none' stroke-linecap='round' stroke-linejoin='round'%3E%3Cg stroke='%23000' stroke-width='4'%3E%3Cpath d='M5 12a7 7 0 1 1 2.6 5.4'/%3E%3Cpath d='M4 18v-5h5'/%3E%3C/g%3E%3Cg stroke='%23fff' stroke-width='1.8'%3E%3Cpath d='M5 12a7 7 0 1 1 2.6 5.4'/%3E%3Cpath d='M4 18v-5h5'/%3E%3C/g%3E%3C/svg%3E")
        12 12,
      crosshair;
  }
  .me-crop-handoff {
    position: absolute;
    pointer-events: none;
  }
  .me-crop-straighten {
    position: absolute;
    inset: 0;
    pointer-events: auto;
    cursor: var(--me-rotate-cursor);
  }
  .me-crop-rotate-pad {
    position: absolute;
    width: var(--space-xl);
    height: var(--space-xl);
    pointer-events: auto;
    cursor: var(--me-rotate-cursor);
  }
  .p-nw {
    left: calc(var(--space-xl) / -2);
    top: calc(var(--space-xl) / -2);
  }
  .p-ne {
    right: calc(var(--space-xl) / -2);
    top: calc(var(--space-xl) / -2);
  }
  .p-se {
    right: calc(var(--space-xl) / -2);
    bottom: calc(var(--space-xl) / -2);
  }
  .p-sw {
    left: calc(var(--space-xl) / -2);
    bottom: calc(var(--space-xl) / -2);
  }
  .me-crop-box {
    position: absolute;
    pointer-events: auto;
    cursor: move;
    border: 1px solid var(--overlay-chip-text-muted);
    box-sizing: border-box;
    /* What the crop leaves out fades into the viewer's background, and comes
       back while the frame moves. */
    --me-crop-veil: 78%;
    box-shadow: 0 0 0 100vmax color-mix(in srgb, var(--me-viewer-bg, var(--viewer-bg-charcoal)) var(--me-crop-veil), transparent);
    transition: box-shadow var(--dur-base) var(--ease-out);
  }
  .me-crop-box.is-moving {
    --me-crop-veil: 45%;
  }
  /* Rule-of-thirds grid (2 v + 2 h lines). */
  .me-crop-guide {
    position: absolute;
    inset: 0;
    color: var(--overlay-chip-text);
    pointer-events: none;
  }
  .me-crop-handle {
    position: absolute;
    width: 12px;
    height: 12px;
    background: var(--overlay-chip-text);
    border: 1px solid var(--overlay-track-border);
    border-radius: var(--radius-sm);
    pointer-events: auto;
  }
  .h-nw {
    left: -6px;
    top: -6px;
    cursor: nwse-resize;
  }
  .h-n {
    left: calc(50% - 6px);
    top: -6px;
    cursor: ns-resize;
  }
  .h-ne {
    right: -6px;
    top: -6px;
    cursor: nesw-resize;
  }
  .h-e {
    right: -6px;
    top: calc(50% - 6px);
    cursor: ew-resize;
  }
  .h-se {
    right: -6px;
    bottom: -6px;
    cursor: nwse-resize;
  }
  .h-s {
    left: calc(50% - 6px);
    bottom: -6px;
    cursor: ns-resize;
  }
  .h-sw {
    left: -6px;
    bottom: -6px;
    cursor: nesw-resize;
  }
  .h-w {
    left: -6px;
    top: calc(50% - 6px);
    cursor: ew-resize;
  }
</style>
