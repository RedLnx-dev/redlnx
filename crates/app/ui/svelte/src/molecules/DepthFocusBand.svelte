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
  // Depth band as focus + aperture: a picked point is the focus, the aperture
  // sets the zone (a third before, two thirds behind), both ends draggable.
  // Stored as near..far (0..100 of relative depth); the f-numbers are a scale,
  // not optics. While moving, the viewer shows depth (near light, far dark)
  // with the band in colour. `compact`: mask-bar form without labels.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy } from 'svelte';
  import Subsection from '../Subsection.svelte';
  import Slider from '../Slider.svelte';
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import { setPointColorRange } from '../lib/mask-ui-state.svelte.js';
  import { beginViewerPick } from '../lib/viewer-pick-session.js';
  import { beginDevelopDrag, endDevelopDrag } from '../lib/develop-drag.js';
  import { follower } from '../lib/follower.js';
  import { getMaskPreview } from '../../features/manual-edit/api.js';
  import { maskPreviewOf } from '../MaskOverlay.svelte';
  import { t } from '../lib/i18n.js';

  // `lower`/`upper` in 0..100 of depth; `feather` in depth units, the falloff
  // the view shows around the band.
  let {
    lower, upper, feather = 0.04, onchange, labelKey, dragFamily = 'masks', disabled = false, compact = false,
  } = $props();

  // f/1.4 keeps a sliver of the depth sharp, f/22 most of it.
  const WIDEST = 1.4;
  const NARROWEST = 22;
  const SLIVER = 0.03;
  const DEEPEST = 0.6;
  const EXPONENT = Math.log(DEEPEST / SLIVER) / Math.log(NARROWEST / WIDEST);
  const widthAt = (fNumber) => SLIVER * (fNumber / WIDEST) ** EXPONENT;
  const fNumberAt = (width) => clamp(WIDEST * (Math.max(width, 1e-3) / SLIVER) ** (1 / EXPONENT), WIDEST, NARROWEST);

  const near = $derived(clamp(lower / 100, 0, 1));
  const far = $derived(clamp(upper / 100, near, 1));
  const width = $derived(Math.max(far - near, 0.005));
  const focus = $derived(clamp(near + width / 3, 0, 1));

  function band(nextFocus, nextWidth) {
    const from = clamp(nextFocus - nextWidth / 3, 0, 1);
    const to = clamp(nextFocus + (nextWidth * 2) / 3, 0, 1);
    onchange?.(Math.round(from * 1000) / 10, Math.round(to * 1000) / 10);
  }

  const apertureSpec = $derived({
    labelKey: 'manualEdit.depthOfField.aperture',
    min: WIDEST, max: NARROWEST, step: 0.1, float: true, mapping: 'log', defaultValue: 4,
    value: Math.round(fNumberAt(width) * 10) / 10,
    format: (value) => `f/${Number(value) >= 10 ? Math.round(Number(value)) : Number(value).toFixed(1).replace(/\.0$/, '')}`,
    commit: (value) => band(focus, widthAt(Number(value))),
  });

  const depthKey = selectReadable((state) => JSON.stringify([
    state?.photoPath, state?.adjustments?.transform ?? null, state?.adjustments?.lens_corrections ?? null,
  ]));
  let picking = $state(false);
  let dragging = $state(false);
  let lingering = $state(false);
  let depthMap = $state(null);
  let lingerTimer = null;
  let stopPick = null;
  // The frame-wide range view is shared with Point Color: clear only our own.
  let ownsView = false;
  const shown = $derived(!disabled && (picking || dragging || lingering));

  // Depth plane in viewer geometry, once per photo, crop and lens state;
  // retried up to half a minute while the map builds; one request in flight.
  let attempts = 0;
  let retry = null;
  const wantDepth = follower(
    (transform) => getMaskPreview('', 'DepthRange', 100, false, true, transform).then(maskPreviewOf),
    (preview, job, latest) => {
      if (!latest) return;
      if (preview?.weights) {
        depthMap = { width: preview.width, height: preview.height, weights: preview.weights };
        return;
      }
      if (--attempts > 0) {
        retry = setTimeout(() => wantDepth(job.key, manualEdit.getState()?.adjustments?.transform), 750);
      }
    },
  );
  $effect(() => {
    const key = $depthKey;
    depthMap = null;
    attempts = 40;
    wantDepth(key, manualEdit.getState()?.adjustments?.transform);
    return () => { clearTimeout(retry); wantDepth(''); };
  });

  $effect(() => {
    if (!shown || !depthMap) {
      if (ownsView) setPointColorRange(null);
      ownsView = false;
      return;
    }
    const falloff = Math.max(feather, 1e-3);
    const { width: columns, height: rows, weights: depth } = depthMap;
    const weights = new Uint8Array(depth.length);
    const lightness = new Uint8Array(depth.length);
    for (let index = 0; index < depth.length; index += 1) {
      const value = depth[index] / 255;
      const outside = Math.max(0, near - value, value - far);
      weights[index] = Math.round(255 * Math.max(0, 1 - outside / falloff));
      lightness[index] = Math.round(40 + 150 * (1 - value));
    }
    setPointColorRange({ global: true, maskId: null, width: columns, height: rows, weights, lightness });
    ownsView = true;
  });

  function linger() {
    clearTimeout(lingerTimer);
    lingering = true;
    lingerTimer = setTimeout(() => { lingering = false; }, 900);
  }

  function depthAt(point) {
    if (!depthMap) return null;
    const { width: columns, height: rows, weights } = depthMap;
    const cx = Math.round(point.x * (columns - 1));
    const cy = Math.round(point.y * (rows - 1));
    const around = [];
    for (let y = Math.max(0, cy - 2); y <= Math.min(rows - 1, cy + 2); y += 1) {
      for (let x = Math.max(0, cx - 2); x <= Math.min(columns - 1, cx + 2); x += 1) around.push(weights[y * columns + x]);
    }
    around.sort((a, b) => a - b);
    return around[around.length >> 1] / 255;
  }

  function togglePick() {
    if (picking) { stopPick?.(); return; }
    picking = true;
    stopPick = beginViewerPick({
      mode: 'focus',
      onCommit: (point) => {
        picking = false;
        const depth = depthAt(point);
        if (depth == null) return;
        band(depth, width);
        linger();
      },
      onCancel: () => { picking = false; },
    });
  }

  // The scale: a press on it focuses there; the focus mark and the two ends
  // drag. History and the render's drag tier follow the gesture.
  let drag = null;
  let scale = $state(null);
  function at(event) {
    const box = scale.getBoundingClientRect();
    return clamp((event.clientX - box.left) / box.width, 0, 1);
  }
  function place(target, value) {
    if (target === 'near') onchange?.(Math.round(Math.min(value, far - 0.005) * 1000) / 10, upper);
    else if (target === 'far') onchange?.(lower, Math.round(Math.max(value, near + 0.005) * 1000) / 10);
    else band(value, width);
  }
  function begin(event, target = 'focus') {
    if (disabled || drag || event.button !== 0) return;
    event.stopPropagation();
    event.preventDefault();
    scale.setPointerCapture?.(event.pointerId);
    drag = { target, pointerId: event.pointerId };
    dragging = true;
    manualEdit.beginAdjustmentHistoryGesture(dragFamily);
    beginDevelopDrag(event.pointerId, dragFamily);
    if (target === 'focus') place('focus', at(event));
  }
  function move(event) {
    if (drag?.pointerId === event.pointerId) place(drag.target, at(event));
  }
  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    dragging = false;
    manualEdit.endAdjustmentHistoryGesture(dragFamily);
    endDevelopDrag(pointerId);
    linger();
  }
  function key(event, target) {
    const direction = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
    if (!direction) return;
    event.preventDefault();
    const step = (event.shiftKey ? 0.05 : 0.01) * direction;
    place(target, (target === 'near' ? near : target === 'far' ? far : focus) + step);
  }

  $effect(() => {
    if (disabled && picking) stopPick?.();
  });

  onDestroy(() => {
    stopPick?.();
    clearTimeout(lingerTimer);
    end();
    if (ownsView) setPointColorRange(null);
  });
</script>

{#snippet pickButton()}
  <button
    type="button"
    class="depth-pick"
    class:active={picking}
    aria-pressed={picking}
    disabled={!depthMap || disabled}
    title={t('manualEdit.lensBlur.pickFocus')}
    aria-label={t('manualEdit.lensBlur.pickFocus')}
    onclick={togglePick}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5" />
      <circle cx="8" cy="8" r="1.1" />
    </svg>
  </button>
{/snippet}

{#if !compact}
  <Subsection {labelKey}>
    {#snippet trailing()}{@render pickButton()}{/snippet}
  </Subsection>
{/if}
<div class="depth-of-field" class:compact class:disabled>
  {#if compact}{@render pickButton()}{/if}
  <div class="scale-wrap">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="scale"
      class:is-dragging={dragging}
      bind:this={scale}
      style:--near="{near * 100}%"
      style:--far="{far * 100}%"
      onpointerdown={(event) => begin(event)}
      onpointermove={move}
      onpointerup={end}
      onpointercancel={end}
      onlostpointercapture={end}
    >
      <span class="scale-track" aria-hidden="true"></span>
      <span class="scale-zone" aria-hidden="true"></span>
      <span class="scale-focus" style:left="{focus * 100}%" role="slider" tabindex={disabled ? -1 : 0}
        aria-label={t('manualEdit.depthOfField.focus')} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(focus * 100)}
        onpointerdown={(event) => begin(event, 'focus')} onkeydown={(event) => key(event, 'focus')}></span>
      <span class="scale-end" style:left="{near * 100}%" role="slider" tabindex={disabled ? -1 : 0}
        aria-label={t('manualEdit.masks.depthNear')} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(near * 100)}
        onpointerdown={(event) => begin(event, 'near')} onkeydown={(event) => key(event, 'near')}></span>
      <span class="scale-end" style:left="{far * 100}%" role="slider" tabindex={disabled ? -1 : 0}
        aria-label={t('manualEdit.masks.depthFar')} aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(far * 100)}
        onpointerdown={(event) => begin(event, 'far')} onkeydown={(event) => key(event, 'far')}></span>
    </div>
    {#if !compact}
      <div class="scale-names" aria-hidden="true"><span>{t('manualEdit.masks.depthNear')}</span><span>{t('manualEdit.masks.depthFar')}</span></div>
    {/if}
  </div>
  <div class="aperture"><Slider spec={apertureSpec} variant="develop" scrub={compact} /></div>
</div>

<style>
  .depth-of-field { display: grid; gap: var(--space-2xs); }
  .depth-of-field.compact { display: flex; align-items: center; gap: var(--space-xs); }
  .depth-of-field.disabled { opacity: 0.45; }
  .scale-wrap { display: grid; gap: var(--space-3xs); min-width: 0; }
  .compact .scale-wrap { width: calc(var(--space-xl) * 7.5); }
  /* Near light, far dark, as the depth view shows it; the sharp zone in full,
     the rest dimmed. The focus is a mark through the scale, the zone's ends
     are knobs beneath it. */
  .scale {
    position: relative;
    height: var(--space-md);
    margin-bottom: var(--space-xs);
    cursor: pointer;
    touch-action: none;
    user-select: none;
  }
  .scale-track,
  .scale-zone {
    position: absolute;
    inset: var(--space-3xs) 0;
    background: linear-gradient(90deg, var(--text-bright), var(--bg-subtle));
    border-radius: var(--radius-sm);
  }
  .scale-track { filter: brightness(0.4); }
  .scale-zone { clip-path: inset(0 calc(100% - var(--far)) 0 var(--near)); }
  .scale-focus {
    position: absolute;
    top: 0;
    bottom: 0;
    width: var(--space-sm);
    transform: translateX(-50%);
    cursor: ew-resize;
  }
  .scale-focus::after {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 2px;
    background: var(--primary);
    transform: translateX(-50%);
    content: '';
  }
  .scale-end {
    position: absolute;
    top: 100%;
    width: var(--space-sm);
    height: var(--space-sm);
    transform: translateX(-50%);
    cursor: ew-resize;
  }
  .scale-end::after {
    position: absolute;
    inset: var(--space-3xs);
    background: var(--text-muted);
    border-radius: 50%;
    content: '';
    transition: inset var(--dur-press) var(--ease-out), background-color var(--dur-fast) var(--ease-hover);
  }
  .scale:hover .scale-end::after,
  .scale:focus-within .scale-end::after,
  .scale.is-dragging .scale-end::after {
    inset: 0;
    background: var(--text-bright);
  }
  .scale-focus:focus-visible,
  .scale-end:focus-visible { outline: none; }
  .scale-end:focus-visible::after { background: var(--primary); }
  .scale-names { display: flex; justify-content: space-between; color: var(--text-muted); font: var(--fs-3xs) / 1 var(--mono); text-transform: uppercase; }
  .compact .aperture :global(.me-slider) { grid-template-columns: auto 5ch; column-gap: var(--space-2xs); }
  .compact .aperture :global(.me-slider-track), .compact .aperture :global(.me-slider-range) { display: none; }
  .compact .aperture :global(.me-slider-label-text) { font: 600 var(--fs-2xs) / 1 var(--mono); text-transform: uppercase; letter-spacing: var(--track-snug); color: var(--text-muted); }
  .depth-pick {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    color: var(--text-bright);
    background: transparent;
    border: 0;
    border-radius: 50%;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .depth-pick:hover, .depth-pick:focus-visible, .depth-pick.active { color: var(--primary); }
  .depth-pick:focus-visible { outline: none; }
  .depth-pick:disabled { color: var(--text-muted); cursor: progress; opacity: 0.55; }
  .depth-pick svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .depth-pick circle { fill: currentColor; stroke: none; }
  :global(.manual-edit-preview-image.viewer-picking-focus) { cursor: crosshair; }
</style>
