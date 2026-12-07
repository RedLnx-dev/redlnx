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
  import { untrack, onDestroy } from 'svelte';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import {
    finishGeometryCreation,
    maskUiState,
  } from './lib/mask-ui-state.svelte.js';
  import { maskData, maskType } from './lib/masks.js';
  import { findMask, updateMaskList } from './lib/mask-tree.js';
  import {
    createGeometry,
    geometryHandles,
    moveGeometryHandle,
    resizeCursor,
  } from './lib/mask-geometry.js';
  import { previewContentRect, previewGeometryChanged } from './lib/preview-geometry.js';
  import { t } from './lib/i18n.js';

  const HANDLE_SIZE = 16;
  const TURN_SIZE = 20;

  let { image, modeActive = true } = $props();
  let root = $state(null);
  let content = $state(null);
  let draft = $state(null);
  let drag = null;

  const masks = $derived($manualEditStore?.adjustments?.masks ?? []);
  // Derived, not read off the store inside the effect below: the store
  // republishes on every drag commit, and re-running that effect cancels
  // the drag after its first step.
  const photoPath = $derived($manualEditStore?.photoPath);
  const activeMask = $derived(
    findMask(masks, maskUiState.activeId),
  );
  const type = $derived(maskType(activeMask));
  const data = $derived(maskData(activeMask));
  const enabled = $derived(
    (type === 'Radial' || type === 'Linear') &&
      modeActive &&
      !!data.enabled &&
      !!$manualEditStore?.adjustments,
  );
  const creating = $derived(enabled && maskUiState.geometryCreateId === maskUiState.activeId);
  const displayed = $derived(draft ?? data);
  const TURN_GAP = 32;
  const handles = $derived(enabled ? geometryHandles(type, displayed, content, TURN_GAP) : null);

  $effect(() => {
    const id = maskUiState.activeId;
    id;
    photoPath;
    enabled;
    untrack(cancel);
  });

  onDestroy(cancel);

  $effect(() => {
    const show = enabled;
    if (!root || !image || !show) {
      content = null;
      return;
    }
    let frame = 0;
    const tick = () => {
      const next = previewContentRect(image, root);
      if (next && previewGeometryChanged(content, next)) content = next;
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  });

  // Bounded by the overlay, not the photo: a gradient often starts off the
  // frame, and a handle must stay where it can be grabbed again.
  function pointFromEvent(event) {
    if (!content || !root) return null;
    const bounds = root.getBoundingClientRect();
    return {
      x: (clamp(event.clientX - bounds.left, 0, bounds.width) - content.x) / content.width,
      y: (clamp(event.clientY - bounds.top, 0, bounds.height) - content.y) / content.height,
    };
  }

  function begin(event, handle) {
    if (event.button !== 0) return;
    const point = pointFromEvent(event);
    if (!point) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag = { handle, start: point, base: { ...data }, id: maskUiState.activeId, photoPath: manualEdit.getState()?.photoPath, pointerId: event.pointerId };
    beginDevelopDrag(event.pointerId, 'masks');
    draft = handle === 'create'
      ? createGeometry(type, point, point, content, drag.base)
      : { ...drag.base };
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const samples = event.getCoalescedEvents?.() ?? [event];
    const point = pointFromEvent(samples.at(-1) ?? event);
    if (!point) return;
    event.preventDefault();
    draft = drag.handle === 'create'
      ? createGeometry(type, drag.start, point, content, drag.base)
      : moveGeometryHandle(type, drag.handle, point, content, drag.base, drag.start);
    commit(draft);
  }

  function finish(event) {
    if (!drag || !draft || event.pointerId !== drag.pointerId) return;
    event.preventDefault();
    event.stopPropagation();
    commit(draft);
    if (drag.handle === 'create') finishGeometryCreation();
    endDevelopDrag(drag.pointerId);
    drag = null;
    draft = null;
  }

  function cancel() {
    if (drag) endDevelopDrag(drag.pointerId);
    drag = null;
    draft = null;
  }

  function commit(nextData) {
    const state = manualEdit.getState();
    if (!drag || state?.photoPath !== drag.photoPath || maskUiState.activeId !== drag.id) return;
    const currentMasks = state?.adjustments?.masks ?? [];
    const id = maskUiState.activeId;
    manualEdit.setAdjustmentField(
      'masks',
      updateMaskList(currentMasks, id, (current) => ({ ...current, ...geometryFields(type, nextData) })),
    );
  }

  function geometryFields(currentType, value) {
    if (currentType === 'Radial') {
      return {
        center_x: value.center_x,
        center_y: value.center_y,
        radius: value.radius,
        aspect_ratio: value.aspect_ratio,
        angle: value.angle,
      };
    }
    return {
      start_x: value.start_x,
      start_y: value.start_y,
      end_x: value.end_x,
      end_y: value.end_y,
      width: value.width,
      angle: value.angle,
    };
  }

</script>

<svelte:window onblur={cancel} onlostpointercapture={(event) => { if (event.pointerId === drag?.pointerId) cancel(); }} />

<svg
  class="mask-geometry-overlay"
  class:visible={enabled}
  bind:this={root}
  role="group"
  aria-label={t('manualEdit.masks.geometryCanvas')}
>
  {#if content && handles}
    {#if creating}
      <foreignObject class="creation-box" x="0" y="0" width="100%" height="100%">
        <button
          class="creation-surface"
          type="button"
          aria-label={t('manualEdit.masks.geometryCreateHint')}
          onpointerdown={(event) => begin(event, 'create')}
          onpointermove={move}
          onpointerup={finish}
          onpointercancel={cancel}
        ></button>
      </foreignObject>
    {/if}
    {#if type === 'Radial'}
      <!-- One shape per gesture: squares stretch one axis, the filled circle
           grows the whole ellipse, the arrow on its stem turns it, the ring
           in the middle moves it. -->
      <ellipse class="geometry-axis" cx={handles.center.x} cy={handles.center.y} rx={handles.axes.x} ry={handles.axes.y} fill="none"
        transform={`rotate(${handles.degrees} ${handles.center.x} ${handles.center.y})`} />
      <line class="geometry-axis" x1={handles.width.x} y1={handles.width.y} x2={handles.turn.x} y2={handles.turn.y} />
      <foreignObject class="handle-box" x={handles.center.x - HANDLE_SIZE / 2} y={handles.center.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle" type="button" title={t('manualEdit.masks.moveGradient')} aria-label={`${t('manualEdit.masks.centerX')} / ${t('manualEdit.masks.centerY')}`} onpointerdown={(event) => begin(event, 'center')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.width.x - HANDLE_SIZE / 2} y={handles.width.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle axis resize-{resizeCursor(handles.degrees)}" type="button" title={t('manualEdit.masks.width')} aria-label={t('manualEdit.masks.width')} onpointerdown={(event) => begin(event, 'width')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.height.x - HANDLE_SIZE / 2} y={handles.height.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle axis resize-{resizeCursor(handles.degrees + 90)}" type="button" title={t('manualEdit.masks.height')} aria-label={t('manualEdit.masks.height')} onpointerdown={(event) => begin(event, 'height')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.scale.x - HANDLE_SIZE / 2} y={handles.scale.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle scale resize-{resizeCursor(Math.atan2(handles.scale.y - handles.center.y, handles.scale.x - handles.center.x) * 180 / Math.PI)}" type="button" title={t('manualEdit.masks.radius')} aria-label={t('manualEdit.masks.radius')} onpointerdown={(event) => begin(event, 'scale')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.turn.x - TURN_SIZE / 2} y={handles.turn.y - TURN_SIZE / 2} width={TURN_SIZE} height={TURN_SIZE}>
        <button class="geometry-handle turn" type="button" title={t('manualEdit.masks.angle')} aria-label={t('manualEdit.masks.angle')} onpointerdown={(event) => begin(event, 'turn')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M12.5 8A4.5 4.5 0 1 1 8 3.5h2.5M9 1.5l2 2-2 2" /></svg>
        </button>
      </foreignObject>
    {:else}
      <line class="geometry-axis" x1={handles.start.x} y1={handles.start.y} x2={handles.end.x} y2={handles.end.y} />
      <foreignObject class="handle-box" x={handles.center.x - HANDLE_SIZE / 2} y={handles.center.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle" type="button" aria-label={t('manualEdit.masks.moveGradient')} onpointerdown={(event) => begin(event, 'center')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.start.x - HANDLE_SIZE / 2} y={handles.start.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle" type="button" aria-label={`${t('manualEdit.masks.startX')} / ${t('manualEdit.masks.startY')}`} onpointerdown={(event) => begin(event, 'start')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
      <foreignObject class="handle-box" x={handles.end.x - HANDLE_SIZE / 2} y={handles.end.y - HANDLE_SIZE / 2} width={HANDLE_SIZE} height={HANDLE_SIZE}>
        <button class="geometry-handle" type="button" aria-label={`${t('manualEdit.masks.endX')} / ${t('manualEdit.masks.endY')}`} onpointerdown={(event) => begin(event, 'end')} onpointermove={move} onpointerup={finish} onpointercancel={cancel}></button>
      </foreignObject>
    {/if}
  {/if}
</svg>

<style>
  .mask-geometry-overlay {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: hidden;
    pointer-events: none;
    opacity: 0;
  }
  .mask-geometry-overlay.visible {
    opacity: 1;
  }
  .creation-surface {
    width: 100%;
    height: 100%;
    padding: 0;
    background: transparent;
    border: 0;
    border-radius: 0;
    cursor: crosshair;
    touch-action: none;
  }
  .geometry-axis {
    stroke: var(--text-bright);
    stroke-width: 1px;
    stroke-dasharray: var(--space-2xs) var(--space-3xs);
    pointer-events: none;
  }
  .creation-box,
  .handle-box {
    pointer-events: all;
  }
  .handle-box {
    overflow: visible;
  }
  .geometry-handle {
    width: 100%;
    height: 100%;
    padding: 0;
    background: var(--bg-input);
    border: 1px solid var(--primary);
    border-radius: var(--radius-pill);
    cursor: move;
    touch-action: none;
  }
  .geometry-handle.axis { border-radius: var(--radius-sm); }
  .geometry-handle.scale { background: var(--text-bright); border-color: var(--bg-input); }
  .resize-ew { cursor: ew-resize; }
  .resize-ns { cursor: ns-resize; }
  .resize-nwse { cursor: nwse-resize; }
  .resize-nesw { cursor: nesw-resize; }
  .geometry-handle.turn {
    display: grid;
    place-items: center;
    color: var(--text-bright);
    background: var(--primary);
    border-color: var(--primary);
    cursor: grab;
  }
  .geometry-handle.turn:active { cursor: grabbing; }
  .geometry-handle.turn svg {
    width: 70%;
    height: 70%;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
