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
  import { untrack } from 'svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import {
    brushDabs,
    brushFlowAlpha,
    createBrushDragSession,
    createBrushSizing,
    createDabWalker,
    steppedSize,
    pointerPressure,
  } from './lib/brush-paint.js';
  import {
    consumeBrushUndo,
    maskUiState,
    OVERLAY_OPACITY,
    recordBrushStroke,
    resetBrushSession,
    setBrushUploadError,
    setBrushSetting,
  } from './lib/mask-ui-state.svelte.js';
  import { keyboardCaptured, registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { maskData, maskId, maskType } from './lib/masks.js';
  import { findMask, updateMaskPath } from './lib/mask-tree.js';
  import {
    previewContentRect,
    previewDimensions,
    previewGeometryChanged,
  } from './lib/preview-geometry.js';
  import { claimBrushPicker } from './lib/photo-picker.svelte.js';
  import { uploadBrushRaster } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';

  const MAX_BRUSH_RASTER_DIM = 1024;
  let { image, modeActive = true } = $props();
  let root = $state(null);
  let canvas = $state(null);
  let source = null;
  let sourceContext = null;
  let cursor = null;
  let dirty = true;
  let handledUndoRequest = 0;
  let uploadQueue = Promise.resolve();
  // The live stroke's dabs are stamped as its points arrive, over the
  // committed strokes already on the source.
  let walkDabs = null;
  let strokeOwner = null;
  let eraseHeld = $state(false);
  // Ctrl or Alt held swaps the bar's mode while painting.
  const erasing = $derived(eraseHeld !== maskUiState.brushErase);

  const masks = $derived($manualEditStore?.adjustments?.masks ?? []);
  const activeMask = $derived(
    findMask(masks, maskUiState.activeId),
  );
  const activeData = $derived(maskData(activeMask));
  const photoPath = $derived($manualEditStore?.photoPath);
  const isBrush = $derived(
    maskType(activeMask) === 'Brush' && modeActive && !!$manualEditStore?.adjustments,
  );
  const visible = $derived(isBrush && maskUiState.overlay);
  const interactive = $derived(isBrush);
  const active = $derived(visible || interactive);

  // Held, the brush draws straight (`develop.brushStraight`): a press joins
  // the last stroke's end, a drag keeps to an axis.
  let straightHeld = false;
  // Held, a drag sizes the brush (`develop.brushResize`) instead of painting.
  let sizeHeld = false;
  const sizing = createBrushSizing();
  const drag = createBrushDragSession({
    onPoint: (stroke, _previous, point) => {
      if (!sourceContext) return;
      // A new stroke walks every point it starts with.
      const points = walkDabs ? [point] : stroke.points;
      walkDabs ??= createDabWalker(stroke, source.width, source.height);
      for (const each of points) for (const dab of walkDabs(each)) stampDab(stroke, dab);
      dirty = true;
    },
    onCommit: commitStroke,
    straight: () => straightHeld,
  });

  $effect(() => {
    if (interactive) return claimBrushPicker('mask');
  });

  $effect(() => registerShortcutHandler('develop.brushStraight', {
    when: () => interactive && !keyboardCaptured(root),
    press: () => { straightHeld = true; },
    release: () => { straightHeld = false; },
  }));

  $effect(() => registerShortcutHandler('develop.brushResize', {
    when: () => interactive && !keyboardCaptured(root),
    press: () => { sizeHeld = true; },
    release: () => { sizeHeld = false; },
  }));

  $effect(() => {
    photoPath;
    maskUiState.activeId;
    interactive;
    untrack(() => {
      if (walkDabs) renderStrokes(activeData?.strokes ?? []);
      drag.cancel();
      sizing.stop();
      strokeOwner = null;
      walkDabs = null;
      cursor = null;
      dirty = true;
    });
  });

  $effect(() => {
    photoPath;
    untrack(() => {
      resetBrushSession();
      handledUndoRequest = maskUiState.brushUndoRequest;
    });
  });

  $effect(() => {
    const bindings = [
      ['develop.brushLarger', 'size', 1, 1, 50],
      ['develop.brushSmaller', 'size', -1, 1, 50],
      ['develop.brushSofter', 'feather', 1, 0, 100],
      ['develop.brushHarder', 'feather', -1, 0, 100],
    ].map(([id, field, delta, min, max]) => registerShortcutHandler(id, {
      when: () => interactive && !keyboardCaptured(root),
      enabled: () => !drag.active,
      run: (event) => {
        if (event?.type === 'wheel' && !root?.contains(event.target)) return false;
        const value = field === 'size' ? maskUiState.brushSize : maskUiState.brushFeather;
        setBrushSetting(field, field === 'size'
          ? Math.round(steppedSize(value, Math.sign(delta), event, min, max) * 10) / 10
          : Math.max(min, Math.min(max, value + delta)));
        dirty = true;
      },
    }));
    return () => bindings.forEach((unregister) => unregister());
  });

  $effect(() => {
    const enabled = active;
    const signature = JSON.stringify(activeData?.strokes ?? []);
    const width = image?.naturalWidth || 0;
    const height = image?.naturalHeight || 0;
    signature;
    if (!enabled || !width || !height) {
      clearDisplay();
      return;
    }
    ensureSource(width, height);
    renderStrokes(activeData.strokes ?? []);
    dirty = true;
  });

  $effect(() => {
    if (!interactive) {
      eraseHeld = false;
      return;
    }
    const sync = (event) => syncErase(event);
    window.addEventListener('keydown', sync);
    window.addEventListener('keyup', sync);
    return () => {
      window.removeEventListener('keydown', sync);
      window.removeEventListener('keyup', sync);
    };
  });

  $effect(() => {
    const request = maskUiState.brushUndoRequest;
    if (request === handledUndoRequest) return;
    handledUndoRequest = request;
    undoStroke();
  });

  $effect(() => {
    const enabled = active;
    visible;
    interactive;
    if (!canvas || !root || !image || !enabled) {
      clearDisplay();
      return;
    }
    dirty = true;
    let frame = 0;
    let previous = null;
    const tick = () => {
      const content = previewContentRect(image, root);
      if (content && (dirty || previewGeometryChanged(previous, content))) {
        draw(content);
        previous = content;
        dirty = false;
      }
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  });

  function ensureSource(width, height) {
    const dimensions = previewDimensions(width, height, MAX_BRUSH_RASTER_DIM);
    if (!source) {
      source = document.createElement('canvas');
      sourceContext = source.getContext('2d', { willReadFrequently: true });
    }
    if (source.width !== dimensions.width || source.height !== dimensions.height) {
      source.width = dimensions.width;
      source.height = dimensions.height;
    }
  }

  function renderStrokes(strokes) {
    if (!sourceContext) return;
    sourceContext.clearRect(0, 0, source.width, source.height);
    for (const stroke of strokes) {
      for (const point of brushDabs(stroke, source.width, source.height)) stampDab(stroke, point);
    }
  }

  function stampDab(stroke, point) {
    const radius = Math.max(1, stroke.size * Math.min(source.width, source.height));
    const x = point.x * source.width;
    const y = point.y * source.height;
    const core = Math.max(0, Math.min(1, stroke.feather / 100));
    const strength = brushFlowAlpha(stroke.flow, point.pressure);
    sourceContext.save();
    sourceContext.globalCompositeOperation = stroke.eraser ? 'destination-out' : 'source-over';
    sourceContext.globalAlpha = strength;
    if (core >= 0.999) {
      sourceContext.fillStyle = 'white';
    } else {
      const gradient = sourceContext.createRadialGradient(x, y, radius * core, x, y, radius);
      gradient.addColorStop(0, 'rgba(255,255,255,1)');
      gradient.addColorStop(1, 'rgba(255,255,255,0)');
      sourceContext.fillStyle = gradient;
    }
    sourceContext.beginPath();
    sourceContext.arc(x, y, radius, 0, Math.PI * 2);
    sourceContext.fill();
    sourceContext.restore();
  }

  // A stroke may start off the photo, as edge strokes usually do. Points are
  // held within one brush radius of the frame: a dab centred there no longer
  // reaches the photo, so a stroke that wanders off paints nothing extra.
  function pointFromEvent(event) {
    const content = previewContentRect(image, root);
    if (!content) return null;
    const rootRect = root.getBoundingClientRect();
    const reach = (maskUiState.brushSize / 100) * Math.min(content.width, content.height);
    const x = Math.max(-reach, Math.min(content.width + reach, event.clientX - rootRect.left - content.x)) / content.width;
    const y = Math.max(-reach, Math.min(content.height + reach, event.clientY - rootRect.top - content.y)) / content.height;
    return {
      x,
      y,
      pressure: pointerPressure(event),
      timestamp: Math.max(0, Math.round(event.timeStamp)),
    };
  }

  function syncErase(event) {
    const held = !!(event.ctrlKey || event.altKey);
    if (held === eraseHeld) return;
    eraseHeld = held;
    dirty = true;
  }

  function strokeSpec() {
    return {
      size: maskUiState.brushSize / 100,
      feather: 100 - maskUiState.brushFeather,
      flow: maskUiState.brushFlow,
      eraser: erasing,
    };
  }

  function pointerDown(event) {
    if (event.button !== 0) return;
    const point = pointFromEvent(event);
    if (!point) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    if (sizeHeld) {
      const content = previewContentRect(image, root);
      sizing.start(event, (maskUiState.brushSize / 100) * Math.min(content.width, content.height));
      return;
    }
    setBrushUploadError(false);
    syncErase(event);
    strokeOwner = { photoPath, id: maskUiState.activeId };
    walkDabs = null;
    const end = straightHeld ? activeData.strokes?.at(-1)?.points?.at(-1) : null;
    drag.start(strokeSpec(), point, previewContentRect(image, root), end ? [end] : []);
    updateCursor(event);
  }

  function pointerMove(event) {
    if (sizing.active) {
      const content = previewContentRect(image, root);
      const radius = content && sizing.radius(event);
      if (radius) {
        const size = (radius / Math.min(content.width, content.height)) * 100;
        setBrushSetting('size', Math.round(Math.max(1, Math.min(50, size)) * 10) / 10);
        dirty = true;
      }
      return;
    }
    updateCursor(event);
    if (!drag.active) return;
    event.preventDefault();
    const events = event.getCoalescedEvents?.() ?? [event];
    for (const sample of events) {
      const point = pointFromEvent(sample);
      if (point) drag.sample(point);
    }
  }

  function pointerUp(event) {
    if (sizing.radius(event) !== null) sizing.stop();
    if (!drag.active) return;
    event.preventDefault();
    event.stopPropagation();
    void drag.finish();
    updateCursor(event);
  }

  function pointerCancel() {
    sizing.stop();
    if (!drag.active) return;
    walkDabs = null;
    renderStrokes(activeData.strokes ?? []);
    drag.cancel();
    strokeOwner = null;
    dirty = true;
  }

  function updateCursor(event) {
    if (!root) return;
    syncErase(event);
    const content = previewContentRect(image, root);
    const rootRect = root.getBoundingClientRect();
    if (!content) {
      cursor = null;
      dirty = true;
      return;
    }
    cursor = { x: event.clientX - rootRect.left, y: event.clientY - rootRect.top };
    dirty = true;
  }

  function commitStroke(stroke) {
    const state = manualEdit.getState();
    const owner = strokeOwner;
    strokeOwner = null;
    walkDabs = null;
    if (!owner || state?.photoPath !== owner.photoPath || maskUiState.activeId !== owner.id) return;
    const currentMasks = state?.adjustments?.masks ?? [];
    const current = findMask(currentMasks, owner.id);
    if (maskType(current) !== 'Brush') return;
    const id = maskId(current);
    const strokes = [...(maskData(current).strokes ?? []), stroke];
    manualEdit.setAdjustmentField('masks', updateMaskPath(currentMasks, id, 'strokes', strokes));
    recordBrushStroke(id);
    renderStrokes(strokes);
    dirty = true;
    enqueueUpload(id);
  }

  function undoStroke() {
    const state = manualEdit.getState();
    const currentMasks = state?.adjustments?.masks ?? [];
    const current = findMask(currentMasks, maskUiState.activeId);
    if (maskType(current) !== 'Brush') return;
    const id = maskId(current);
    const strokes = maskData(current).strokes ?? [];
    if (!strokes.length || !consumeBrushUndo(id)) return;
    const next = strokes.slice(0, -1);
    manualEdit.setAdjustmentField('masks', updateMaskPath(currentMasks, id, 'strokes', next));
    renderStrokes(next);
    walkDabs = null;
    dirty = true;
    enqueueUpload(id);
  }

  function enqueueUpload(id) {
    if (!sourceContext) return;
    const uploadPhoto = photoPath;
    const stillCurrent = () => {
      const state = manualEdit.getState();
      return state?.photoPath === uploadPhoto && maskType(findMask(state?.adjustments?.masks ?? [], id)) === 'Brush';
    };
    const pixels = sourceContext.getImageData(0, 0, source.width, source.height).data;
    const weights = new Uint8Array(source.width * source.height);
    for (let index = 0; index < weights.length; index += 1) weights[index] = pixels[index * 4 + 3];
    const width = source.width;
    const height = source.height;
    uploadQueue = uploadQueue
      .then(() => stillCurrent() ? uploadBrushRaster(id, width, height, weights, uploadPhoto) : null)
      .then(() => { if (stillCurrent()) setBrushUploadError(false); })
      .catch(() => { if (stillCurrent()) setBrushUploadError(true); });
  }

  function draw(content) {
    const ratio = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(root.clientWidth * ratio));
    const height = Math.max(1, Math.round(root.clientHeight * ratio));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const context = canvas.getContext('2d');
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, root.clientWidth, root.clientHeight);
    if (source && visible) {
      context.globalAlpha = OVERLAY_OPACITY * Math.max(0, Math.min(1, Number(activeData.density ?? 100) / 100));
      context.drawImage(source, content.x, content.y, content.width, content.height);
      context.globalAlpha = 1;
      context.globalCompositeOperation = 'source-in';
      context.fillStyle = getComputedStyle(root).getPropertyValue('--primary').trim();
      context.fillRect(content.x, content.y, content.width, content.height);
      context.globalCompositeOperation = 'source-over';
    }
    if (cursor && interactive) {
      const radius = Math.max(1, (maskUiState.brushSize / 100) * Math.min(content.width, content.height));
      context.strokeStyle = getComputedStyle(root)
        .getPropertyValue(erasing ? '--error' : '--text-bright')
        .trim();
      context.lineWidth = 1;
      if (erasing) {
        const dash = Math.max(3, radius * 0.2);
        context.setLineDash([dash, dash * 0.75]);
      }
      context.beginPath();
      context.arc(cursor.x, cursor.y, radius, 0, Math.PI * 2);
      context.stroke();
      context.setLineDash([]);
      if (erasing) {
        const arm = Math.max(2, radius * 0.45);
        context.beginPath();
        context.moveTo(cursor.x - arm, cursor.y);
        context.lineTo(cursor.x + arm, cursor.y);
        context.lineWidth = 1.5;
        context.stroke();
      }
    }
  }

  function clearDisplay() {
    if (!canvas) return;
    canvas.getContext('2d').clearRect(0, 0, canvas.width, canvas.height);
  }
</script>

<div
  class="brush-overlay"
  class:active={interactive}
  bind:this={root}
  role="application"
  aria-label={t('manualEdit.masks.brushCanvas')}
  onpointerdown={pointerDown}
  onpointerenter={updateCursor}
  onpointermove={pointerMove}
  onpointerup={pointerUp}
  onpointercancel={pointerCancel}
  onpointerleave={() => {
    if (!drag.active) {
      cursor = null;
      dirty = true;
    }
  }}
>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .brush-overlay {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  .brush-overlay.active {
    pointer-events: auto;
    touch-action: none;
    cursor: none;
  }
  .brush-overlay canvas {
    display: block;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
</style>
