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
  import { manualEditStore } from '../lib/store-bridge.js';
  import {
    addGuidedLine,
    clearGuidedLines,
    geometryUiState,
    setGuidedDraft,
  } from '../lib/geometry-ui-state.svelte.js';
  import { previewContentRect, previewGeometryChanged } from '../lib/preview-geometry.js';
  import { t } from '../lib/i18n.js';

  let { image, modeActive = true } = $props();
  let root = $state(null);
  let content = $state(null);
  let drag = null;
  let lastPhotoPath = $manualEditStore.photoPath;

  const visible = $derived(
    modeActive && geometryUiState.mode === 'Guided' && !!$manualEditStore?.adjustments,
  );
  const displayedLines = $derived(
    geometryUiState.guidedDraft
      ? [...geometryUiState.guidedLines, geometryUiState.guidedDraft]
      : geometryUiState.guidedLines,
  );

  $effect(() => {
    const photoPath = $manualEditStore.photoPath;
    if (photoPath !== lastPhotoPath) clearGuidedLines();
    lastPhotoPath = photoPath;
  });

  $effect(() => {
    const show = visible;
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

  function pointFromEvent(event) {
    if (!content || !root) return null;
    const bounds = root.getBoundingClientRect();
    return {
      x: clamp((event.clientX - bounds.left - content.x) / content.width, 0, 1),
      y: clamp((event.clientY - bounds.top - content.y) / content.height, 0, 1),
    };
  }

  function classify(start, end) {
    if (!content) return null;
    const dx = (end.x - start.x) * content.width;
    const dy = (end.y - start.y) * content.height;
    if (dx * dx + dy * dy < 16) return null;
    let angle = Math.atan2(dy, dx) * 180 / Math.PI;
    if (angle >= 90) angle -= 180;
    else if (angle < -90) angle += 180;
    if (Math.abs(angle) >= 65) return 'Vertical';
    if (Math.abs(angle) <= 20) return 'Horizontal';
    return null;
  }

  function lineFrom(start, end) {
    return {
      x1: start.x,
      y1: start.y,
      x2: end.x,
      y2: end.y,
      line_type: classify(start, end),
    };
  }

  function begin(event) {
    const point = pointFromEvent(event);
    if (!point) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag = { start: point };
    setGuidedDraft(lineFrom(point, point));
  }

  function move(event) {
    if (!drag) return;
    const samples = event.getCoalescedEvents?.() ?? [event];
    const point = pointFromEvent(samples.at(-1));
    if (!point) return;
    event.preventDefault();
    setGuidedDraft(lineFrom(drag.start, point));
  }

  function finish(event) {
    if (!drag) return;
    const point = pointFromEvent(event);
    const line = point ? lineFrom(drag.start, point) : geometryUiState.guidedDraft;
    if (line?.line_type) addGuidedLine(line);
    drag = null;
    setGuidedDraft(null);
  }

  function cancel() {
    drag = null;
    setGuidedDraft(null);
  }

  function keydown(event) {
    if (!visible || event.key !== 'Escape') return;
    event.preventDefault();
    cancel();
  }

  function screenLine(line) {
    if (!content) return null;
    return {
      x1: content.x + line.x1 * content.width,
      y1: content.y + line.y1 * content.height,
      x2: content.x + line.x2 * content.width,
      y2: content.y + line.y2 * content.height,
    };
  }

</script>

<svelte:window onkeydown={keydown} />

<div
  class="guided-upright-overlay"
  class:visible
  bind:this={root}
  role="application"
  aria-label={t('manualEdit.geometry.guidedCanvas')}
  onpointerdown={begin}
  onpointermove={move}
  onpointerup={finish}
  onpointercancel={cancel}
>
  <svg aria-hidden="true">
    {#each displayedLines as line, index (`${index}-${line.x1}-${line.y1}-${line.x2}-${line.y2}`)}
      {@const screen = screenLine(line)}
      {#if screen}
        <line
          class:vertical={line.line_type === 'Vertical'}
          class:horizontal={line.line_type === 'Horizontal'}
          class:invalid={!line.line_type}
          x1={screen.x1}
          y1={screen.y1}
          x2={screen.x2}
          y2={screen.y2}
        />
      {/if}
    {/each}
  </svg>
</div>

<style>
  .guided-upright-overlay {
    position: absolute;
    inset: 0;
    z-index: 4;
    overflow: hidden;
    pointer-events: none;
    cursor: crosshair;
    touch-action: none;
  }
  .guided-upright-overlay.visible {
    pointer-events: auto;
  }
  svg {
    display: block;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  line {
    stroke-width: 2;
    stroke-linecap: round;
    vector-effect: non-scaling-stroke;
  }
  line.vertical {
    stroke: var(--success);
  }
  line.horizontal {
    stroke: var(--primary);
  }
  line.invalid {
    stroke: var(--text-muted);
    stroke-dasharray: 4 4;
  }
</style>
