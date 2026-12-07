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
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { previewContentRect, previewGeometryChanged } from '../lib/preview-geometry.js';
  import { fallbackBaseline } from '../../features/manual-edit/compare-fallback.js';
  import { t } from '../lib/i18n.js';

  const KEY_STEP = 0.02;

  let { image } = $props();
  let box = $state(null);
  let photo = $state(null);
  let transform = $state('');

  // The view the overlay labels: the before alone, a split, the edit's pane of
  // a side-by-side view, or the active photo of the reference view.
  const view = $derived(
    $manualEditStore.showReference && $manualEditStore.referencePhoto
      ? 'reference'
      : $manualEditStore.showBaseline
        ? $manualEditStore.compareMode
        : null,
  );
  const splitting = $derived(view === 'split' || view === 'split-tb');
  const vertical = $derived(view === 'split-tb');
  const split = $derived($manualEditStore.splitPosition ?? 0.5);

  // The presenter splits the pane's content box (its native viewport), so the
  // overlay is placed on the same box, in the pane's padding-box coordinates.
  function measure(pane) {
    const rect = pane.getBoundingClientRect();
    const style = getComputedStyle(pane);
    const px = (name) => Number.parseFloat(style.getPropertyValue(name)) || 0;
    const left = px('padding-left');
    const top = px('padding-top');
    const border = px('border-left-width');
    const borderTop = px('border-top-width');
    return {
      x: left,
      y: top,
      screenX: rect.left + border + left,
      screenY: rect.top + borderTop + top,
      width: Math.max(1, rect.width - border - px('border-right-width') - left - px('padding-right')),
      height: Math.max(1, rect.height - borderTop - px('border-bottom-width') - top - px('padding-bottom')),
    };
  }

  // The photo's on-screen rectangle within the viewer box, followed per frame
  // like the other preview overlays so zoom and pan carry the labels along.
  function photoRect(pane, viewer) {
    const content = previewContentRect(image, pane);
    if (!content) return viewer;
    const x = Math.max(viewer.x, content.x);
    const y = Math.max(viewer.y, content.y);
    const right = Math.min(viewer.x + viewer.width, content.x + content.width);
    const bottom = Math.min(viewer.y + viewer.height, content.y + content.height);
    return { x, y, width: Math.max(1, right - x), height: Math.max(1, bottom - y) };
  }

  $effect(() => {
    const pane = image?.parentElement;
    if (!view || !pane) return;
    let frame = 0;
    const tick = () => {
      const viewer = measure(pane);
      const next = photoRect(pane, viewer);
      if (previewGeometryChanged(box, viewer)) box = viewer;
      if (previewGeometryChanged(photo, next)) photo = next;
      transform = image.style.transform || '';
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  });

  function moveTo(event) {
    const pane = image?.parentElement;
    if (!pane) return;
    box = measure(pane);
    manualEdit.setSplitPosition(
      vertical
        ? (event.clientY - box.screenY) / box.height
        : (event.clientX - box.screenX) / box.width,
    );
  }

  function onDown(event) {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    moveTo(event);
  }

  function onMove(event) {
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) moveTo(event);
  }

  function onKey(event) {
    const steps = vertical
      ? { ArrowUp: -KEY_STEP, ArrowDown: KEY_STEP }
      : { ArrowLeft: -KEY_STEP, ArrowRight: KEY_STEP };
    const step = steps[event.key];
    if (!step) return;
    event.preventDefault();
    manualEdit.setSplitPosition(split + step);
  }

  const beforeLabel = $derived(
    view === 'full' || splitting ? t('manualEdit.chrome.compareFull') : null,
  );
  const afterLabel = $derived(view && view !== 'full' && view !== 'reference' ? t('manualEdit.chrome.compareAfter') : null);
</script>

{#if view && box && photo}
  {#if splitting && $fallbackBaseline}
    <!-- The compressed route: the before frame under the split, at the edit's
         zoom and pan. The native presenter composes this itself. -->
    <div
      class="me-compare-fallback"
      class:vertical
      style:--split-at="{(vertical ? box.y + split * box.height : box.x + split * box.width)}px"
    >
      <img src={$fallbackBaseline} alt="" style:transform={transform} />
    </div>
  {/if}
  <div
    class="me-compare"
    class:vertical
    style:--box-x="{photo.x}px"
    style:--box-y="{photo.y}px"
    style:--box-w="{photo.width}px"
    style:--box-h="{photo.height}px"
    style:--split-x="{box.x + split * box.width - photo.x}px"
    style:--split-y="{box.y + split * box.height - photo.y}px"
  >
    {#if beforeLabel}
      <span class="me-compare-label before">{beforeLabel}</span>
    {/if}
    {#if afterLabel}
      <span class="me-compare-label after" class:alone={!splitting}>{afterLabel}</span>
    {/if}
    {#if splitting}
      <div
        class="me-compare-split"
        role="slider"
        tabindex="0"
        aria-label={t('manualEdit.chrome.compareSplitHandle')}
        aria-orientation={vertical ? 'vertical' : 'horizontal'}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow={Math.round(split * 100)}
        onpointerdown={onDown}
        onpointermove={onMove}
        onkeydown={onKey}
      ></div>
    {/if}
  </div>
{/if}

<style>
  .me-compare {
    position: absolute;
    top: var(--box-y);
    left: var(--box-x);
    width: var(--box-w);
    height: var(--box-h);
    pointer-events: none;
  }

  .me-compare-label {
    position: absolute;
    top: var(--space-xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .me-compare-label.before {
    left: var(--space-xs);
  }

  .me-compare-label.after {
    right: var(--space-xs);
  }

  .me-compare-label.after.alone {
    right: auto;
    left: var(--space-xs);
  }

  .vertical .me-compare-label.after {
    top: auto;
    right: auto;
    bottom: var(--space-xs);
    left: var(--space-xs);
  }

  .me-compare-split {
    position: absolute;
    top: 0;
    left: var(--split-x);
    width: var(--space-md);
    height: 100%;
    transform: translateX(-50%);
    cursor: ew-resize;
    pointer-events: auto;
    touch-action: none;
  }

  .vertical .me-compare-split {
    top: var(--split-y);
    left: 0;
    width: 100%;
    height: var(--space-md);
    transform: translateY(-50%);
    cursor: ns-resize;
  }

  .me-compare-split::before {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 1px;
    background: var(--text-bright);
    box-shadow: 0 0 0 1px var(--overlay-chip-border);
    content: '';
  }

  .vertical .me-compare-split::before {
    top: 50%;
    right: 0;
    bottom: auto;
    left: 0;
    width: auto;
    height: 1px;
  }

  .me-compare-split:focus-visible {
    outline: none;
  }

  .me-compare-split:focus-visible::before {
    background: var(--primary);
  }

  .me-compare-fallback {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    clip-path: inset(0 calc(100% - var(--split-at)) 0 0);
  }

  .me-compare-fallback.vertical {
    clip-path: inset(0 0 calc(100% - var(--split-at)) 0);
  }

  .me-compare-fallback img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    transform-origin: 50% 50%;
  }
</style>
